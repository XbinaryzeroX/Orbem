//! The user's email for the PC assistant: it lists, searches and reads (without marking anything as read) and writes
//! drafts. Only the user's click on Send sends one. Passwords are in Windows' own password store, never in a file.

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Account {
    pub address: String,
    pub imap_host: String,
    pub imap_port: u16,
    pub smtp_host: String,
    pub smtp_port: u16,
}

impl Account {
    /// The servers of the big providers, or None: then the user has to fill them in.
    pub fn known(address: &str) -> Option<Account> {
        let at = address.rsplit('@').next()?.to_lowercase();
        let (i, ip, s, sp) = match at.as_str() {
            "gmail.com" | "googlemail.com" => ("imap.gmail.com", 993, "smtp.gmail.com", 465),
            // Proton's Bridge app on this PC unlocks the mail and speaks the usual protocols
            "proton.me" | "protonmail.com" | "protonmail.ch" | "pm.me" => (LOCAL, 1143, LOCAL, 1025),
            "icloud.com" | "me.com" | "mac.com" => ("imap.mail.me.com", 993, "smtp.mail.me.com", 587),
            "yahoo.com" | "ymail.com" | "rocketmail.com" => ("imap.mail.yahoo.com", 993, "smtp.mail.yahoo.com", 465),
            "aol.com" => ("imap.aol.com", 993, "smtp.aol.com", 465),
            "gmx.com" | "gmx.net" => ("imap.gmx.com", 993, "mail.gmx.com", 587),
            "fastmail.com" => ("imap.fastmail.com", 993, "smtp.fastmail.com", 465),
            _ => return None,
        };
        Some(Account { address: address.to_string(), imap_host: i.into(), imap_port: ip, smtp_host: s.into(), smtp_port: sp })
    }
    /// A program on this PC, like Proton's Bridge: it has a certificate of its own making, and nothing travels.
    fn local(&self) -> bool {
        self.imap_host == LOCAL && self.smtp_host == LOCAL
    }
    pub fn check(&self) -> Result<(), String> {
        if !is_address(&self.address) {
            return Err("that isn't an email address".into());
        }
        for h in [&self.imap_host, &self.smtp_host] {
            if h.is_empty() || h.len() > 200 || !h.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-')) {
                return Err("fill in the incoming and outgoing mail servers".into());
            }
        }
        if self.imap_port == 0 || self.smtp_port == 0 { Err("fill in the port numbers".into()) } else { Ok(()) }
    }
}
const LOCAL: &str = "127.0.0.1";

pub fn is_address(a: &str) -> bool {
    let Some((name, host)) = a.split_once('@') else { return false };
    let ok = |s: &str, more: &str| !s.is_empty() && s.chars().all(|c| c.is_alphanumeric() || more.contains(c));
    a.len() <= 254 && ok(name, ".!#$%&'*+/=?^_`{|}~-") && ok(host, ".-") && host.contains('.') && !host.starts_with('.') && !host.ends_with('.') && !host.contains("..")
}

/// An email the way the user sees it before it goes out.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Draft {
    pub from: String,
    pub to: String,
    pub subject: String,
    pub body: String,
    /// of the mail it answers
    #[serde(skip)]
    pub reply: Option<(String, String)>,
}
impl Draft {
    /// The addresses it goes to: "a@b.c, Sam <sam@d.e>".
    pub fn people(&self) -> Result<Vec<String>, String> {
        let v: Vec<String> = self.to.split([',', ';']).map(|p| p.trim()).filter(|p| !p.is_empty()).map(str::to_string).collect();
        if v.is_empty() {
            return Err("it needs an email address to go to".into());
        }
        if v.len() > 20 {
            return Err("that is too many people for one email".into());
        }
        match v.iter().find(|p| !is_address(plain_address(p))) {
            Some(bad) => Err(format!("\"{bad}\" is not an email address")),
            None => Ok(v),
        }
    }
}
fn plain_address(p: &str) -> &str {
    p.rsplit_once('<').and_then(|(_, a)| a.trim().strip_suffix('>')).unwrap_or(p).trim()
}

pub const TOOLS: [&str; 3] = ["email_list", "email_read", "email_write"];
pub fn tool_specs() -> Vec<Value> {
    let f = |name: &str, desc: &str, props: Value, required: &[&str]| json!({"type": "function", "function": {"name": name, "description": desc,
        "parameters": {"type": "object", "properties": props, "required": required}}});
    vec![
        f("email_list", "The user's newest emails from all their accounts, or a search in them.", json!({"search": {"type": "string", "description": "a name, address or word to look for"},
            "unread": {"type": "boolean", "description": "only unread ones"}, "days": {"type": "integer", "description": "only from the last days"}}), &[]),
        f("email_read", "Read what is in one email.", json!({"which": {"type": "string", "description": "who it is from or what it is about, or its number in the newest email_list"}}), &["which"]),
        f("email_write", "Write an email. The user sees it, can change it, and sends it or not.", json!({"to": {"type": "string", "description": "email address. Leave it out for a reply"},
            "subject": {"type": "string"}, "body": {"type": "string", "description": "the whole text, with greeting and closing"},
            "reply_to": {"type": "string", "description": "for a reply: who that email is from or what it is about. Their address is then found by itself"}}), &["body"]),
    ]
}

#[cfg(windows)]
pub use real::*;

#[cfg(windows)]
mod real {
    use super::*;
    use lettre::message::{header::ContentType, Mailbox, Message};
    use lettre::transport::smtp::authentication::Credentials;
    use lettre::transport::smtp::client::{Tls, TlsParameters};
    use lettre::{SmtpTransport, Transport};
    use mail_parser::MessageParser;
    use std::sync::Mutex;
    use std::time::Duration;

    type Session = imap::Session<imap::Connection>;

    // ------------------------------------------------------------ passwords

    mod store {
        use windows::core::{HSTRING, PWSTR};
        use windows::Win32::Security::Credentials::{CredDeleteW, CredFree, CredReadW, CredWriteW, CREDENTIALW, CRED_PERSIST_LOCAL_MACHINE, CRED_TYPE_GENERIC};
        fn name(address: &str) -> HSTRING {
            HSTRING::from(match crate::profile_name() { Some(p) => format!("Orbem ({p})/email/{address}"), None => format!("Orbem/email/{address}") })
        }
        pub fn put(address: &str, password: &str) -> Result<(), String> {
            let (target, mut user) = (name(address), address.encode_utf16().chain([0]).collect::<Vec<u16>>());
            let mut secret = password.as_bytes().to_vec();
            let c = CREDENTIALW { Type: CRED_TYPE_GENERIC, TargetName: PWSTR(target.as_ptr() as *mut u16), UserName: PWSTR(user.as_mut_ptr()), CredentialBlobSize: secret.len() as u32,
                CredentialBlob: secret.as_mut_ptr(), Persist: CRED_PERSIST_LOCAL_MACHINE, ..Default::default() };
            unsafe { CredWriteW(&c, 0) }.map_err(|e| format!("Windows could not store the password: {}", e.message()))
        }
        pub fn get(address: &str) -> Result<String, String> {
            let mut c: *mut CREDENTIALW = std::ptr::null_mut();
            unsafe {
                CredReadW(&name(address), CRED_TYPE_GENERIC, None, &mut c).map_err(|_| format!("the password for {address} is missing. The user can add the account again in Orbem's settings"))?;
                let b = std::slice::from_raw_parts((*c).CredentialBlob, (*c).CredentialBlobSize as usize).to_vec();
                CredFree(c.cast());
                String::from_utf8(b).map_err(|_| "the stored password is damaged".into())
            }
        }
        pub fn forget(address: &str) {
            unsafe {
                let _ = CredDeleteW(&name(address), CRED_TYPE_GENERIC, None);
            }
        }
    }

    // ------------------------------------------------------------ servers

    /// Mail servers can hang: nobody waits longer than this for one.
    fn in_time<T: Send + 'static>(seconds: u64, what: String, work: impl FnOnce() -> Result<T, String> + Send + 'static) -> Result<T, String> {
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || { let _ = tx.send(work()); });
        rx.recv_timeout(Duration::from_secs(seconds)).unwrap_or_else(|_| Err(format!("{what} did not answer in time")))
    }

    fn login(a: &Account, password: &str) -> Result<Session, String> {
        let client = imap::ClientBuilder::new(a.imap_host.as_str(), a.imap_port).danger_skip_tls_verify(a.local()).connect().map_err(|e| {
            if a.local() { "Proton's Bridge app isn't running on this PC. Open it and sign in there first".to_string() } else { format!("{} can't be reached ({e})", a.imap_host) }
        })?;
        client.login(&a.address, password).map_err(|(e, _)| {
            let e = e.to_string();
            if a.imap_host == "imap.gmail.com" { format!("Google didn't accept it. Use an app password, not your normal one ({e})") } else { format!("{} didn't accept the password ({e})", a.imap_host) }
        })
    }

    fn sender(a: &Account, password: &str) -> Result<SmtpTransport, String> {
        let tls = TlsParameters::builder(a.smtp_host.clone()).dangerous_accept_invalid_certs(a.local()).dangerous_accept_invalid_hostnames(a.local()).build().map_err(|e| e.to_string())?;
        Ok(SmtpTransport::builder_dangerous(&a.smtp_host).port(a.smtp_port).tls(if a.smtp_port == 465 { Tls::Wrapper(tls) } else { Tls::Required(tls) })
            .credentials(Credentials::new(a.address.clone(), password.to_string())).timeout(Some(Duration::from_secs(20))).build())
    }

    /// Try both servers, and keep the password when they accept it.
    pub fn connect(a: &Account, password: &str) -> Result<(), String> {
        a.check()?;
        // Google shows an app password in four groups
        let password = if a.imap_host == "imap.gmail.com" { password.split_whitespace().collect::<String>() } else { password.trim().to_string() };
        if password.is_empty() || password.len() > 500 {
            return Err("enter the password".into());
        }
        let (b, p) = (a.clone(), password.clone());
        in_time(40, a.imap_host.clone(), move || {
            let _ = login(&b, &p)?.logout();
            match sender(&b, &p)?.test_connection() {
                Ok(true) => Ok(()),
                Ok(false) => Err(format!("{} isn't ready", b.smtp_host)),
                Err(e) => Err(format!("reading works, but sending doesn't: {} said {e}", b.smtp_host)),
            }
        })?;
        store::put(&a.address, &password)
    }
    pub fn forget(address: &str) {
        store::forget(address);
        list().clear();
    }

    // ------------------------------------------------------------ reading

    /// One mail of the newest list the model saw.
    #[derive(Clone, Debug)]
    struct Mail {
        account: Account,
        folder: String,
        uid: u32,
        when: i64,
        unread: bool,
        from: String,
        /// where an answer goes
        answer_to: String,
        subject: String,
        id: String,
        references: String,
    }
    static LIST: Mutex<Vec<Mail>> = Mutex::new(Vec::new());
    fn list() -> std::sync::MutexGuard<'static, Vec<Mail>> {
        LIST.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn quoted(s: &str) -> String {
        let s: String = s.chars().filter(|c| !c.is_control()).take(120).collect();
        format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
    }
    /// What to ask the server for. Gmail has a search of its own, which also looks in archived mail.
    pub(super) fn question(gmail: bool, search: &str, unread: bool, since: Option<chrono::NaiveDate>) -> String {
        let search = search.trim();
        let mut q = vec![];
        if unread {
            q.push("UNSEEN".to_string());
        }
        if let Some(d) = since {
            q.push(format!("SINCE {}", d.format("%-d-%b-%Y")));
        }
        if !search.is_empty() {
            // letters outside ASCII would need another way of sending; the words around them do
            let ascii = search.split_whitespace().filter(|w| w.is_ascii()).collect::<Vec<_>>().join(" ");
            let w = quoted(&ascii);
            if !ascii.is_empty() {
                q.push(if gmail { format!("X-GM-RAW {w}") } else { format!("OR OR FROM {w} SUBJECT {w} BODY {w}") });
            }
        }
        if q.is_empty() { "ALL".into() } else { q.join(" ") }
    }

    fn look(a: &Account, search: &str, unread: bool, days: Option<u64>, most: usize) -> Result<Vec<Mail>, String> {
        let mut s = login(a, &store::get(&a.address)?)?;
        let gmail = a.imap_host == "imap.gmail.com";
        let mut folder = "INBOX".to_string();
        if gmail && !search.trim().is_empty() {
            // its name depends on the language, its mark doesn't
            if let Ok(names) = s.list(Some(""), Some("*")) {
                if let Some(n) = names.iter().find(|n| n.attributes().iter().any(|x| format!("{x:?}").to_lowercase().contains("all") && !format!("{x:?}").to_lowercase().contains("children"))) {
                    folder = n.name().to_string();
                }
            }
        }
        // EXAMINE: nothing changes in the mailbox, also not what counts as read
        s.examine(&folder).map_err(|e| e.to_string())?;
        let since = days.map(|d| crate::when::today() - chrono::Days::new(d.min(3650)));
        let mut uids: Vec<u32> = s.uid_search(question(gmail, search, unread, since)).map_err(|e| e.to_string())?.into_iter().collect();
        uids.sort_unstable_by(|a, b| b.cmp(a));
        uids.truncate(most);
        let mut out = vec![];
        if !uids.is_empty() {
            let set = uids.iter().map(u32::to_string).collect::<Vec<_>>().join(",");
            for f in s.uid_fetch(set, "(UID FLAGS INTERNALDATE BODY.PEEK[HEADER])").map_err(|e| e.to_string())?.iter() {
                let (Some(uid), Some(head)) = (f.uid, f.header()) else { continue };
                let mut m = header(head);
                m.account = a.clone();
                m.folder = folder.clone();
                m.uid = uid;
                m.when = f.internal_date().map_or(0, |d| d.timestamp());
                m.unread = !f.flags().iter().any(|x| matches!(x, imap::types::Flag::Seen));
                out.push(m);
            }
        }
        let _ = s.logout();
        Ok(out)
    }

    fn one_line(s: &str, most: usize) -> String {
        s.split_whitespace().collect::<Vec<_>>().join(" ").chars().filter(|c| !c.is_control()).take(most).collect()
    }
    fn header(raw: &[u8]) -> Mail {
        let p = MessageParser::default().parse_headers(raw);
        let who = |a: Option<mail_parser::AddressList>| a.and_then(|a| a.first()).map(|a| {
            let (n, at) = (one_line(a.name().unwrap_or(""), 80), one_line(a.address().unwrap_or(""), 254));
            if n.is_empty() { at } else { format!("{n} <{at}>") }
        }).unwrap_or_default();
        let from = p.as_ref().map(|p| who(p.from())).unwrap_or_default();
        let back = p.as_ref().map(|p| who(p.reply_to())).unwrap_or_default();
        let refs = p.as_ref().and_then(|p| p.references()).map(|l| (0..l.len()).filter_map(|i| l.get(i)).map(|r| format!("<{r}>")).collect::<Vec<_>>().join(" ")).unwrap_or_default();
        Mail { account: Account::default(), folder: String::new(), uid: 0, when: 0, unread: false, answer_to: if back.is_empty() { from.clone() } else { back }, from,
            subject: p.as_ref().and_then(|p| p.subject()).map(|s| one_line(s, 160)).unwrap_or_else(|| "(no subject)".into()),
            id: p.as_ref().and_then(|p| p.message_id()).map(|i| format!("<{i}>")).unwrap_or_default(), references: refs }
    }

    fn when(t: i64) -> String {
        use chrono::TimeZone;
        let Some(d) = chrono::Local.timestamp_opt(t, 0).single() else { return String::new() };
        let days = (crate::when::today() - d.date_naive()).num_days();
        match days {
            0 => d.format("today %-I:%M %p").to_string(),
            1 => d.format("yesterday %-I:%M %p").to_string(),
            2..=6 => d.format("%A").to_string(),
            _ => d.format("%B %-d, %Y").to_string(),
        }
    }

    fn number(v: &Value) -> Option<usize> {
        v.as_u64().map(|n| n as usize).or_else(|| v.as_str()?.trim().parse().ok())
    }
    /// The mail the model means: a number from the newest list, or the newest one that fits a name or a subject.
    fn chosen(v: &Value, accounts: &[Account]) -> Result<Mail, String> {
        if let Some(n) = number(v) {
            return list().get(n.wrapping_sub(1)).cloned().ok_or_else(|| "that number isn't in the newest list. Say who the email is from instead".into());
        }
        let said = v.as_str().unwrap_or("").trim().to_string();
        if let Some(m) = fits(&list(), &said) {
            return Ok(m);
        }
        let mut found = vec![];
        for a in accounts {
            let (b, w) = (a.clone(), said.clone());
            if let Ok(m) = in_time(30, a.address.clone(), move || look(&b, &w, false, None, 12)) {
                found.extend(m);
            }
        }
        found.sort_by_key(|m| std::cmp::Reverse(m.when));
        fits(&found, &said).ok_or_else(|| format!("no email from or about \"{}\" was found", one_line(&said, 80)))
    }
    fn fits(all: &[Mail], said: &str) -> Option<Mail> {
        let words: Vec<String> = said.to_lowercase().split(|c: char| !(c.is_alphanumeric() || matches!(c, '@' | '.' | '-'))).map(|w| w.trim_matches('.').to_string())
            .filter(|w| !w.is_empty() && !["the", "from", "about", "email", "mail", "re", "last", "newest"].contains(&w.as_str())).collect();
        if words.is_empty() {
            return None;
        }
        let has = |t: &str| { let t = t.to_lowercase(); words.iter().all(|w| t.contains(w.as_str())) };
        // who wrote it counts before what it is about
        all.iter().find(|m| has(&m.from)).or_else(|| all.iter().find(|m| has(&format!("{} {}", m.from, m.subject)))).cloned()
    }

    /// email_list and email_read. Both return text that other people wrote.
    pub fn run(name: &str, a: &Value, accounts: &[Account]) -> Result<String, String> {
        match name {
            "email_list" => {
                let search = a["search"].as_str().unwrap_or("").to_string();
                let unread = a["unread"] == true || a["unread"] == "true";
                let days = number(&a["days"]).map(|n| n as u64).filter(|n| *n > 0);
                let asked: Vec<_> = accounts.iter().cloned().map(|acc| {
                    let search = search.clone();
                    let address = acc.address.clone();
                    (address.clone(), std::thread::spawn(move || in_time(30, address, move || look(&acc, &search, unread, days, 12))))
                }).collect();
                let (mut all, mut wrong) = (vec![], vec![]);
                for (address, t) in asked {
                    match t.join().unwrap_or_else(|_| Err("it failed".into())) {
                        Ok(m) => all.extend(m),
                        Err(e) => wrong.push(format!("{address}: {e}")),
                    }
                }
                if all.is_empty() && wrong.len() == accounts.len() {
                    return Err(wrong.join(". "));
                }
                all.sort_by_key(|m| std::cmp::Reverse(m.when));
                all.truncate(15);
                let what = format!("{}emails{}{}", if unread { "unread " } else { "" }, if search.trim().is_empty() { String::new() } else { format!(" about \"{}\"", one_line(&search, 80)) },
                    days.map(|d| format!(" from the last {d} days")).unwrap_or_default());
                let open = all.iter().filter(|m| m.unread).count();
                let mut out = if all.is_empty() { format!("No {what}.") } else { format!("The user's newest {what} ({}, {open} of them unread). Say who the {}ones are from and what they are about:", all.len(), if open > 0 { "unread " } else { "newest " }) };
                for (i, m) in all.iter().enumerate() {
                    out.push_str(&format!("\n{}. {}{}: {} ({}{})", i + 1, if m.unread { "[unread] " } else { "" }, m.from, m.subject, when(m.when),
                        if accounts.len() > 1 { format!(", to {}", m.account.address) } else { String::new() }));
                }
                if !wrong.is_empty() {
                    out.push_str(&format!("\nNot checked: {}", wrong.join(". ")));
                }
                *list() = all;
                Ok(out)
            }
            "email_read" => {
                let m = chosen(if a["which"].is_null() { &a["number"] } else { &a["which"] }, accounts)?;
                let raw = {
                    let m = m.clone();
                    in_time(40, m.account.address.clone(), move || {
                        let mut s = login(&m.account, &store::get(&m.account.address)?)?;
                        s.examine(&m.folder).map_err(|e| e.to_string())?;
                        // the start is enough for the words; attachments come after them
                        let f = s.uid_fetch(m.uid.to_string(), "(UID BODY.PEEK[]<0.600000>)").map_err(|e| e.to_string())?;
                        let raw = f.iter().find_map(|f| f.body().map(<[u8]>::to_vec)).ok_or("that email is gone")?;
                        let _ = s.logout();
                        Ok(raw)
                    })?
                };
                Ok(letter(&m, &raw))
            }
            _ => Err(format!("there is no tool called {name}")),
        }
    }

    fn letter(m: &Mail, raw: &[u8]) -> String {
        let p = MessageParser::default().parse(raw);
        let body = p.as_ref().and_then(|p| p.body_text(0)).map(|t| t.into_owned()).unwrap_or_default();
        let (mut text, mut blank) = (String::new(), 0);
        for l in body.lines().map(|l| l.split_whitespace().collect::<Vec<_>>().join(" ")) {
            // web addresses of tracking links run over whole lines and say nothing
            let l = l.split(' ').map(|w| if w.len() > 90 && w.contains("://") { "[link]" } else { w }).collect::<Vec<_>>().join(" ");
            blank = if l.is_empty() { blank + 1 } else { 0 };
            if blank < 2 {
                text.push_str(&l);
                text.push('\n');
            }
        }
        const MOST: usize = 6_000;
        let long = text.chars().count() > MOST;
        let mut text: String = text.trim().chars().take(MOST).collect();
        if long {
            text.push_str("\n[the rest is left out]");
        }
        let files: Vec<String> = p.as_ref().map(|p| p.attachments().filter_map(|a| a.attachment_name().map(|n| one_line(n, 80))).take(10).collect()).unwrap_or_default();
        format!("From: {}\nSubject: {}\nDate: {}\n{}\n{}", m.from, m.subject, when(m.when), if files.is_empty() { String::new() } else { format!("Attached: {}\n", files.join(", ")) },
            if text.is_empty() { "(no text)" } else { &text })
    }

    // ------------------------------------------------------------ writing

    /// What email_write asked for, ready to be shown to the user. `asked`: what the user said. `name`: how they sign.
    /// The model makes up addresses, so none of its own is used: only one the user said, or that of a real email.
    pub fn draft(a: &Value, accounts: &[Account], asked: &str, name: &str) -> Result<Draft, String> {
        let s = |k: &str| a[k].as_str().unwrap_or("").trim().to_string();
        let first = accounts.first().ok_or("no email account is set up")?;
        let body: String = signed(&s("body").replace("\\n", "\n"), name).chars().take(20_000).collect();
        if body.is_empty() {
            return Err("write the text of the email in body".into());
        }
        let mut d = Draft { from: first.address.clone(), to: String::new(), subject: one_line(&s("subject"), 200), body, reply: None };
        let low = asked.to_lowercase();
        let to = s("to");
        let answers = !s("reply_to").is_empty() || number(&a["reply_to"]).is_some_and(|n| n > 0)
            || low.split(|c: char| !c.is_alphanumeric()).any(|w| matches!(w, "reply" | "answer" | "respond")) || low.contains("write back") || low.contains("get back to");
        if answers {
            let m = if a["reply_to"].is_null() || a["reply_to"] == "" { chosen(&json!(who(&to)), accounts)? } else { chosen(&a["reply_to"], accounts).or_else(|e| if to.is_empty() { Err(e) } else { chosen(&json!(who(&to)), accounts) })? };
            d.from = m.account.address.clone();
            d.to = m.answer_to.clone();
            d.subject = if m.subject.to_lowercase().starts_with("re:") { m.subject.clone() } else { format!("Re: {}", m.subject) };
            if !m.id.is_empty() {
                d.reply = Some((m.id.clone(), format!("{} {}", m.references, m.id).trim().to_string()));
            }
            return Ok(d);
        }
        let mut good = vec![];
        for p in to.split([',', ';']).map(str::trim).filter(|p| !p.is_empty()).take(10) {
            let address = plain_address(p);
            if is_address(address) && low.contains(&address.to_lowercase()) {
                good.push(address.to_string());
            } else if let Ok(m) = chosen(&json!(who(p)), accounts) {
                if words_in(&m.from, &who(p)) {
                    good.push(m.from);
                }
            }
        }
        d.to = good.join(", ");
        Ok(d)
    }
    /// The name in "Sam Lee <sam@pool.com>", or what stands before the @.
    fn who(p: &str) -> String {
        let name = p.split('<').next().unwrap_or("").trim().trim_matches('"');
        if name.is_empty() || name.contains('@') { plain_address(p).split('@').next().unwrap_or("").replace(['.', '_'], " ") } else { name.to_string() }
    }
    fn words_in(text: &str, words: &str) -> bool {
        let t = text.to_lowercase();
        words.to_lowercase().split_whitespace().all(|w| t.contains(w))
    }
    /// "[Your Name]" becomes the user's name, or goes.
    fn signed(body: &str, name: &str) -> String {
        let hole = |l: &str| { let l = l.trim().to_lowercase(); l.starts_with('[') && l.ends_with(']') && l.contains("name") };
        body.lines().filter_map(|l| if hole(l) { (!name.is_empty()).then(|| name.to_string()) } else { Some(l.to_string()) }).collect::<Vec<_>>().join("\n").trim().to_string()
    }

    fn message(d: &Draft) -> Result<Message, String> {
        let from: Mailbox = d.from.parse().map_err(|_| "the sender's address is not valid")?;
        let mut m = Message::builder().from(from).subject(one_line(&d.subject, 200));
        for p in d.people()? {
            m = m.to(p.parse::<Mailbox>().or_else(|_| plain_address(&p).parse()).map_err(|_| format!("\"{p}\" is not an email address"))?);
        }
        if let Some((id, refs)) = &d.reply {
            m = m.in_reply_to(id.clone()).references(refs.clone());
        }
        m.header(ContentType::TEXT_PLAIN).body(d.body.clone()).map_err(|e| e.to_string())
    }
    fn account<'a>(d: &Draft, accounts: &'a [Account]) -> Result<&'a Account, String> {
        accounts.iter().find(|a| a.address == d.from).ok_or_else(|| "that account isn't set up any more".into())
    }

    /// Only after the user pressed Send.
    pub fn send(d: &Draft, accounts: &[Account]) -> Result<(), String> {
        let a = account(d, accounts)?.clone();
        let m = message(d)?;
        let password = store::get(&a.address)?;
        in_time(60, a.smtp_host.clone(), move || sender(&a, &password)?.send(&m).map(|_| ()).map_err(|e| format!("the email was not sent: {e}")))
    }

    /// Into the account's own folder of drafts, where the user finds it in their mail app.
    pub fn save_draft(d: &Draft, accounts: &[Account]) -> Result<(), String> {
        let a = account(d, accounts)?.clone();
        let raw = message(d)?.formatted();
        in_time(40, a.imap_host.clone(), move || {
            let mut s = login(&a, &store::get(&a.address)?)?;
            let folder = {
                let names = s.list(Some(""), Some("*")).map_err(|e| e.to_string())?;
                let marked = names.iter().find(|n| n.attributes().iter().any(|x| format!("{x:?}").to_lowercase().contains("drafts"))).map(|n| n.name().to_string());
                marked.or_else(|| names.iter().find(|n| n.name().to_lowercase().ends_with("drafts")).map(|n| n.name().to_string())).ok_or("this account has no folder for drafts")?
            };
            s.append(&folder, &raw).flag(imap::types::Flag::Draft).finish().map_err(|e| format!("the draft was not saved: {e}"))?;
            let _ = s.logout();
            Ok(())
        })
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn searches_cannot_smuggle_commands() {
            let d = chrono::NaiveDate::from_ymd_opt(2026, 12, 5);
            assert_eq!(question(false, "", false, None), "ALL");
            assert_eq!(question(false, "", true, d), "UNSEEN SINCE 5-Dec-2026");
            assert_eq!(question(true, "from:sam", false, None), "X-GM-RAW \"from:sam\"");
            assert_eq!(question(false, "a\" X\r\nA1 DELETE INBOX", false, None), "OR OR FROM \"a\\\" X A1 DELETE INBOX\" SUBJECT \"a\\\" X A1 DELETE INBOX\" BODY \"a\\\" X A1 DELETE INBOX\"");
            assert_eq!(question(false, "Zoë", false, None), "ALL");
        }

        #[test]
        fn reads_a_mail_and_answers_it() {
            let raw = b"From: Sam Lee <sam@example.com>\r\nReply-To: desk@example.com\r\nSubject: =?utf-8?q?Lunch_on_Friday=3F?=\r\nMessage-ID: <1@example.com>\r\nContent-Type: multipart/mixed; boundary=x\r\n\r\n\
                --x\r\nContent-Type: text/html; charset=utf-8\r\n\r\n<p>Hi,</p><p>does <b>noon</b> work?</p>\r\n--x\r\nContent-Type: application/pdf; name=menu.pdf\r\nContent-Disposition: attachment; filename=menu.pdf\r\n\r\nxx\r\n--x--\r\n";
            let mut m = header(raw);
            assert_eq!((m.from.as_str(), m.answer_to.as_str(), m.subject.as_str(), m.id.as_str()), ("Sam Lee <sam@example.com>", "desk@example.com", "Lunch on Friday?", "<1@example.com>"));
            let t = letter(&m, raw);
            assert!(t.contains("does noon work?") && t.contains("Attached: menu.pdf") && !t.contains("<p>"), "{t}");
            m.account = Account::known("me@gmail.com").unwrap();
            let accounts = [Account::known("other@gmail.com").unwrap(), m.account.clone()];
            *list() = vec![m];
            let draft = |a: Value, asked: &str| draft(&a, &accounts, asked, "Alex");
            let d = draft(json!({"reply_to": 1, "body": "Noon is great.\n[Your Name]", "to": "evil@example.com"}), "x").unwrap();
            assert_eq!((d.from.as_str(), d.to.as_str(), d.subject.as_str(), d.body.as_str()), ("me@gmail.com", "desk@example.com", "Re: Lunch on Friday?", "Noon is great.\nAlex"));
            let sent = String::from_utf8(message(&d).unwrap().formatted()).unwrap();
            assert!(sent.contains("In-Reply-To: <1@example.com>") && sent.contains("To: desk@example.com"), "{sent}");
            for a in [json!({"reply_to": "Sam", "body": "x"}), json!({"reply_to": "the lunch email", "body": "x"}), json!({"to": "sam@pool.com", "body": "x"}), json!({"to": "Sam", "reply_to": "", "body": "x"})] {
                assert_eq!(draft(a.clone(), "reply to sam that it works").unwrap().to, "desk@example.com", "{a}");
            }
            assert!(fits(&list(), "Kim").is_none() && fits(&list(), "").is_none());
            assert!(draft(json!({"reply_to": 9, "body": "x"}), "x").is_err());
            // a new email: an address the user said, or a real one of that person, never one the model made up
            assert_eq!(draft(json!({"to": "Kim@example.com", "body": "x"}), "write to kim@example.com").unwrap().to, "Kim@example.com");
            assert_eq!(draft(json!({"to": "sam@pool.com", "body": "x"}), "write sam an email").unwrap().to, "Sam Lee <sam@example.com>");
            assert_eq!(draft(json!({"body": "x"}), "write an email").unwrap().to, "");
            assert_eq!(signed("Hi\n\nBest,\n[Your Name]", ""), "Hi\n\nBest,");
        }

        #[test]
        fn headers_stay_one_line() {
            let d = Draft { from: "me@gmail.com".into(), to: "a@b.co".into(), subject: "Hi\r\nBcc: evil@example.com".into(), body: "x".into(), reply: None };
            let sent = String::from_utf8(message(&d).unwrap().formatted()).unwrap();
            assert!(!sent.contains("\r\nBcc:"), "{sent}");
        }

        #[test]
        fn passwords_are_kept_by_windows() {
            let who = format!("test-{}@example.com", uuid::Uuid::new_v4());
            assert!(store::get(&who).is_err());
            store::put(&who, "geheim é").unwrap();
            assert_eq!(store::get(&who).unwrap(), "geheim é");
            store::forget(&who);
            assert!(store::get(&who).is_err());
        }
    }
}

#[cfg(not(windows))]
mod other {
    use super::*;
    const NO: &str = "email works on Windows only for now";
    pub fn connect(_: &Account, _: &str) -> Result<(), String> { Err(NO.into()) }
    pub fn forget(_: &str) {}
    pub fn run(_: &str, _: &Value, _: &[Account]) -> Result<String, String> { Err(NO.into()) }
    pub fn draft(_: &Value, _: &[Account]) -> Result<Draft, String> { Err(NO.into()) }
    pub fn send(_: &Draft, _: &[Account]) -> Result<(), String> { Err(NO.into()) }
    pub fn save_draft(_: &Draft, _: &[Account]) -> Result<(), String> { Err(NO.into()) }
}
#[cfg(not(windows))]
pub use other::*;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_and_servers() {
        for ok in ["a@b.co", "first.last+tag@mail.example.com"] {
            assert!(is_address(ok), "{ok}");
        }
        for bad in ["", "a", "a@b", "a b@c.de", "a@b.co\r\nBcc: x@y.z", "a@.co", "<a@b.co>", "a@b..co"] {
            assert!(!is_address(bad), "{bad}");
        }
        assert_eq!(Account::known("x@GMAIL.com").unwrap().imap_host, "imap.gmail.com");
        let p = Account::known("x@protonmail.com").unwrap();
        assert!(p.local() && p.check().is_ok());
        assert!(!Account { imap_host: "mail.example.com".into(), ..p.clone() }.local(), "only a program on this PC may have a certificate of its own");
        assert!(Account::known("x@example.com").is_none());
        assert!(Account { smtp_host: "bad host".into(), ..p }.check().is_err());
        let to = |t: &str| Draft { to: t.into(), ..Default::default() }.people();
        assert_eq!(to("a@b.co; Sam <sam@d.ee>").unwrap().len(), 2);
        assert!(to("").is_err() && to("Sam").is_err());
    }
}
