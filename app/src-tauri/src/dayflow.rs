//! Dayflow, the user's day planner (another app on this PC), for the PC assistant. Dayflow's helper near the clock
//! always runs and hands out the schedule on this PC only, once the user allowed it in Dayflow's settings. It takes
//! changes as well; the planner puts them in, now or the next time it opens.

use crate::when;
use chrono::NaiveDate;
use serde_json::{json, Value};
use std::path::PathBuf;
use std::time::Duration;

fn folder() -> Option<PathBuf> {
    // a test copy uses a schedule of its own
    let root = std::env::var_os("ORBEM_DAYFLOW").map(PathBuf::from).or_else(|| Some(PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("Dayflow")))?;
    Some(root.join("Reminders")).filter(|d| cfg!(windows) && d.is_dir())
}
pub fn installed() -> bool {
    folder().is_some()
}
/// The user allowed it in Dayflow.
pub fn allowed() -> bool {
    folder().is_some_and(|d| d.join("assistant.json").is_file())
}
const NOT_ALLOWED: &str = "Dayflow doesn't let you in yet. Tell the user to open Dayflow, go to Settings and turn on \"Let Orbem use this schedule\"";

fn call(method: &str, path: &str, query: &[(&str, String)], body: Option<&Value>) -> Result<(u16, Value), String> {
    let file = folder().map(|d| d.join("assistant.json")).ok_or("Dayflow is not installed")?;
    let pair: Value = std::fs::read(&file).ok().and_then(|b| serde_json::from_slice(&b).ok()).ok_or(NOT_ALLOWED)?;
    let (port, key) = (pair["port"].as_u64().filter(|p| (1024..65536).contains(p)).ok_or(NOT_ALLOWED)?, pair["key"].as_str().ok_or(NOT_ALLOWED)?);
    let agent: ureq::Agent = ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(5))).http_status_as_error(false).proxy(None).max_redirects(0).build().into();
    let url = format!("http://127.0.0.1:{port}/assistant/{path}");
    let sent = if method == "GET" {
        let mut r = agent.get(&url).header("X-Dayflow-Assistant", key);
        for (k, v) in query {
            r = r.query(k, v);
        }
        r.call()
    } else {
        agent.post(&url).header("X-Dayflow-Assistant", key).header("Content-Type", "application/json").send(body.map(Value::to_string).unwrap_or_default())
    };
    let mut r = sent.map_err(|_| "Dayflow's helper isn't running. Tell the user to open Dayflow once".to_string())?;
    let status = r.status().as_u16();
    if status == 403 {
        return Err(NOT_ALLOWED.into());
    }
    let text = r.body_mut().read_to_string().unwrap_or_default();
    Ok((status, serde_json::from_str(&text).unwrap_or(Value::Null)))
}

/// One entry on one day.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    id: String,
    pub title: String,
    kind: String,
    day: String,
    start: u32,
    duration: u32,
    pub repeats: bool,
    done: bool,
}
impl Entry {
    /// "tomorrow (Tuesday, December 29) at 3:00 PM"
    pub fn at(&self) -> String {
        let day = NaiveDate::parse_from_str(&self.day, "%Y-%m-%d").map(|d| when::name(d, when::today())).unwrap_or_default();
        format!("{day} at {}", when::clock(self.start))
    }
}
fn entries(v: &Value) -> Vec<Entry> {
    v["items"].as_array().into_iter().flatten().map(|i| {
        let t = |k: &str| i[k].as_str().unwrap_or("").to_string();
        let n = |k: &str| i[k].as_u64().unwrap_or(0) as u32;
        Entry { id: t("id"), title: t("title"), kind: t("kind"), day: t("day"), start: n("start"), duration: n("duration"), repeats: i["repeats"] == true, done: i["done"] == true }
    }).collect()
}
fn agenda(from: NaiveDate, days: u64) -> Result<Vec<Entry>, String> {
    match call("GET", "agenda", &[("from", from.to_string()), ("days", days.to_string())], None)? {
        (200, v) => Ok(entries(&v)),
        (s, _) => Err(format!("Dayflow answered with {s}")),
    }
}

/// The entry with this name: on that day, or else the next one. By its name and never by a number from an older list,
/// because the small model mixes those up.
pub fn find(a: &Value) -> Result<Entry, String> {
    let today = when::today();
    let title = a["title"].as_str().unwrap_or("").trim();
    let day = match a["day"].as_str().map(str::trim).filter(|d| !d.is_empty()) {
        Some(d) => Some(when::day(d, today)?),
        None => None,
    };
    pick(&agenda(day.unwrap_or(today), if day.is_some() { 1 } else { 62 })?, title).map_err(|e| match day {
        Some(d) => format!("{e} on {}. Call schedule to see what is there", when::name(d, today)),
        None => format!("{e}. Call schedule to see what is there"),
    })
}
fn pick(all: &[Entry], title: &str) -> Result<Entry, String> {
    let words = |t: &str| t.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty() && !["the", "my", "a", "an", "appointment", "event", "task", "meeting"].contains(w)).map(str::to_string).collect::<Vec<_>>();
    let want = words(title);
    let plain = title.trim().to_lowercase();
    if plain.is_empty() {
        return Err("say which entry, by its title".into());
    }
    let fits: Vec<&Entry> = match all.iter().filter(|e| e.title.to_lowercase() == plain).collect::<Vec<_>>() {
        exact if !exact.is_empty() => exact,
        _ => all.iter().filter(|e| {
            let has = words(&e.title);
            !want.is_empty() && !has.is_empty() && (want.iter().all(|w| has.contains(w)) || has.iter().all(|w| want.contains(w)))
        }).collect(),
    };
    let first = fits.first().ok_or_else(|| format!("nothing called \"{title}\" is planned"))?;
    // two different things of that name: the user has to say which
    let mut others: Vec<String> = fits.iter().filter(|e| e.id != first.id).map(|e| format!("\"{}\" on {} at {}", e.title, e.day, when::clock(e.start))).collect();
    others.dedup();
    if others.is_empty() { Ok((*first).clone()) } else {
        others.truncate(4);
        Err(format!("several entries fit: \"{}\" on {} at {}, {}. Ask the user which one, then call again with its exact title and day", first.title, first.day, when::clock(first.start), others.join(", ")))
    }
}

/// The small model likes to add a second entry when it should move the first one: the user's own words decide.
pub fn wants_change(asked: &str) -> Option<&'static str> {
    let low = asked.to_lowercase();
    let words: Vec<&str> = low.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect();
    // the first word that says what to do: "add: cancel the gym" adds
    words.iter().find_map(|w| match *w {
        "add" | "put" | "create" | "new" | "book" | "schedule" | "plan" | "remind" | "set" | "make" => Some(None),
        "move" | "reschedule" | "postpone" | "shift" | "push" | "change" => Some(Some("move")),
        "remove" | "delete" | "cancel" => Some(Some("remove")),
        _ => None,
    }).flatten()
}

/// The time the user meant. The model tends to drop "pm", so the user's own words decide, and then what is usual.
fn time(given: &str, asked: &str) -> Result<u32, String> {
    let m = when::minutes(given)?;
    let low = given.to_lowercase();
    if low.contains(['a', 'p', 'n']) || m >= 780 || m < 60 {
        return Ok(m); // 3pm, noon, 15:00, 00:30
    }
    let said = asked.to_lowercase().replace("a.m.", "am").replace("p.m.", "pm");
    let words: Vec<&str> = said.split(|c: char| !(c.is_alphanumeric() || c == ':')).filter(|w| !w.is_empty()).collect();
    for (i, w) in words.iter().enumerate() {
        let next = words.get(i + 1).copied().unwrap_or("");
        let whole = if ["am", "pm"].contains(&next) { format!("{w}{next}") } else { w.to_string() };
        if let Some(t) = (whole.ends_with("am") || whole.ends_with("pm")).then(|| when::minutes(&whole).ok()).flatten() {
            if t % 720 == m % 720 {
                return Ok(t);
            }
        }
    }
    let late = ["afternoon", "evening", "tonight", "night"].iter().any(|w| words.contains(w));
    // nobody has a dentist at 3 in the night
    Ok(if m < 720 && (late || (m < 420 && !words.contains(&"morning"))) { m + 720 } else { m })
}

pub const TOOLS: [&str; 3] = ["schedule", "schedule_add", "schedule_change"];
pub fn tool_specs() -> Vec<Value> {
    let f = |name: &str, desc: &str, props: Value, required: &[&str]| json!({"type": "function", "function": {"name": name, "description": desc,
        "parameters": {"type": "object", "properties": props, "required": required}}});
    vec![
        f("schedule", "The user's own calendar and tasks, in their Dayflow app: what is planned on a day, or on several days from there.",
            json!({"day": {"type": "string", "description": "as the user said it: today, tomorrow, friday, dec 30"}, "days": {"type": "integer", "description": "how many days, 1 to 31. 7 for a week"}}), &["day"]),
        f("schedule_add", "Put something in the user's Dayflow calendar.", json!({"title": {"type": "string"}, "day": {"type": "string", "description": "as the user said it: today, tomorrow, friday, dec 30"},
            "time": {"type": "string", "description": "for example 3:30 pm"}, "minutes": {"type": "integer", "description": "how long, if the user said it"},
            "kind": {"type": "string", "enum": ["event", "task"], "description": "event: an appointment or meeting. task: something to do"},
            "repeat": {"type": "string", "enum": ["once", "daily", "weekdays", "weekly"]}}), &["title", "day", "time", "kind"]),
        f("schedule_change", "Change something in the user's Dayflow calendar: mark it done, move it or remove it.", json!({"title": {"type": "string", "description": "the name of the entry to change"},
            "day": {"type": "string", "description": "the day it is on now, if the user said it"}, "action": {"type": "string", "enum": ["done", "not_done", "move", "remove", "remove_all_repeats"]},
            "new_day": {"type": "string", "description": "for move"}, "new_time": {"type": "string", "description": "for move, for example 5 pm"}}), &["title", "action"]),
    ]
}

/// `asked`: what the user said. `entry`: what schedule_change is about, found before.
pub fn run(name: &str, a: &Value, asked: &str, entry: Option<&Entry>) -> Result<String, String> {
    let s = |k: &str| a[k].as_str().unwrap_or("").trim().to_string();
    let today = when::today();
    match name {
        "schedule" => {
            let from = when::day(&s("day"), today)?;
            let days = a["days"].as_u64().or_else(|| s("days").parse().ok()).unwrap_or(1).clamp(1, 31);
            Ok(show(&agenda(from, days)?, from, days, today))
        }
        "schedule_add" => {
            let title: String = s("title").chars().filter(|c| !c.is_control()).take(200).collect();
            if title.is_empty() {
                return Err("say what it is".into());
            }
            if let Some(action) = wants_change(asked) {
                return Err(format!("nothing was added: the user wants to change something that is already there. Call schedule_change with its title and action \"{action}\""));
            }
            let (day, start) = (when::day(&s("day"), today)?, time(&s("time"), asked)?);
            let event = s("kind") != "task";
            let minutes = a["minutes"].as_u64().or_else(|| s("minutes").parse().ok()).filter(|m| (1..=1440).contains(m)).unwrap_or(if event { 60 } else { 30 });
            use chrono::Datelike;
            let repeat = s("repeat");
            let days: Vec<u32> = match repeat.as_str() {
                "daily" => (0..7).collect(),
                "weekdays" => (1..6).collect(),
                "weekly" => vec![day.weekday().num_days_from_sunday()],
                _ => vec![],
            };
            change(json!({"action": "add", "kind": if event { "event" } else { "task" }, "title": title, "day": day.to_string(), "start": start, "duration": minutes, "days": days, "remind": true}))?;
            Ok(format!("Added \"{title}\" on {} at {}{}. Say so in one short sentence.", when::name(day, today), when::clock(start),
                match repeat.as_str() { "daily" => ", every day", "weekdays" => ", Monday to Friday", "weekly" => ", every week", _ => "" }))
        }
        "schedule_change" => {
            let e = entry.ok_or("say which entry")?;
            let what = s("action");
            let day = NaiveDate::parse_from_str(&e.day, "%Y-%m-%d").map_err(|e| e.to_string())?;
            let (body, said) = match what.as_str() {
                "done" => (json!({"action": "done", "item": e.id, "day": e.day}), format!("Marked \"{}\" as done.", e.title)),
                "not_done" => (json!({"action": "undone", "item": e.id, "day": e.day}), format!("\"{}\" is open again.", e.title)),
                "move" => {
                    let to = if s("new_day").is_empty() { day } else { when::day(&s("new_day"), today)? };
                    let at = if s("new_time").is_empty() { e.start } else { time(&s("new_time"), asked)? };
                    if (to, at) == (day, e.start) {
                        return Err("say the new day or the new time in new_day or new_time".into());
                    }
                    if e.repeats {
                        return Err("this one repeats, and Dayflow can only move single ones. Tell the user to change it in Dayflow".into());
                    }
                    (json!({"action": "move", "item": e.id, "day": e.day, "toDay": to.to_string(), "start": at, "duration": e.duration}),
                        format!("Moved \"{}\" to {} at {}.", e.title, when::name(to, today), when::clock(at)))
                }
                "remove" | "remove_all_repeats" => {
                    let all = what != "remove";
                    (json!({"action": "remove", "item": e.id, "day": e.day, "series": all}),
                        format!("Removed \"{}\"{}.", e.title, if !e.repeats { String::new() } else if all { " on all days".into() } else { format!(" on {} only", when::name(day, today)) }))
                }
                _ => return Err("action must be done, not_done, move, remove or remove_all_repeats".into()),
            };
            change(body)?;
            Ok(format!("{said} Say so in one short sentence."))
        }
        _ => Err(format!("there is no tool called {name}")),
    }
}

fn change(mut body: Value) -> Result<(), String> {
    let id = uuid::Uuid::new_v4().to_string();
    body["id"] = json!(id);
    let (status, v) = call("POST", "changes", &[], Some(&body))?;
    match (status, v["error"].as_str()) {
        (200 | 202, _) => {}
        (404, _) => return Err("that entry isn't in Dayflow any more. Call schedule again".into()),
        (422, Some("repeats")) => return Err("this one repeats, and Dayflow can only move single ones".into()),
        (s, _) => return Err(format!("Dayflow didn't accept it ({s})")),
    }
    // an open planner puts it in within a few seconds; a closed one keeps it for later
    for _ in 0..12 {
        std::thread::sleep(Duration::from_millis(500));
        match call("GET", &format!("changes/{id}"), &[], None) {
            Ok((200, v)) if v["status"] == "applied" => return Ok(()),
            Ok((200, v)) if v["status"] == "rejected" => return Err(format!("Dayflow didn't accept it: {}", v["reason"].as_str().unwrap_or("no reason given"))),
            _ => {}
        }
    }
    Ok(())
}

fn show(all: &[Entry], from: NaiveDate, days: u64, today: NaiveDate) -> String {
    let to = from + chrono::Days::new(days - 1);
    let span = if days == 1 { when::name(from, today) } else { format!("{} to {}", when::name(from, today), when::name(to, today)) };
    if all.is_empty() {
        return format!("Nothing is planned for {span}.");
    }
    let (mut out, mut last) = (format!("The user's schedule for {span}:"), "");
    for (n, e) in all.iter().enumerate() {
        if n >= 80 {
            out.push_str("\n… and more");
            break;
        }
        if e.day != last {
            last = &e.day;
            out.push_str(&format!("\n{}:", when::name(NaiveDate::parse_from_str(&e.day, "%Y-%m-%d").unwrap_or(from), today)));
        }
        out.push_str(&format!("\n- {} to {}: {} ({}{}{})", when::clock(e.start), when::clock((e.start + e.duration) % 1440), e.title, e.kind,
            if e.repeats { ", repeats" } else { "" }, if e.done { ", done" } else { "" }));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn week() -> Vec<Entry> {
        entries(&json!({"items": [{"id": "a", "kind": "task", "title": "Read a book", "day": "2026-12-28", "start": 1290, "duration": 30, "repeats": true, "done": true},
            {"id": "b", "kind": "event", "title": "Dentist", "day": "2026-12-29", "start": 900, "duration": 60, "repeats": false, "done": false},
            {"id": "a", "kind": "task", "title": "Read a book", "day": "2026-12-29", "start": 1290, "duration": 30, "repeats": true, "done": false},
            {"id": "c", "kind": "event", "title": "Call Sam", "day": "2026-12-30", "start": 600, "duration": 15, "repeats": false, "done": false},
            {"id": "d", "kind": "event", "title": "Call Kim", "day": "2026-12-30", "start": 660, "duration": 15, "repeats": false, "done": false}]}))
    }

    #[test]
    fn the_list_in_words() {
        let d = |s: &str| NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap();
        assert_eq!(show(&week()[..2], d("2026-12-28"), 7, d("2026-12-28")), "The user's schedule for today (Monday, December 28) to Sunday, January 3, 2027:\ntoday (Monday, December 28):\n\
            - 9:30 PM to 10:00 PM: Read a book (task, repeats, done)\ntomorrow (Tuesday, December 29):\n- 3:00 PM to 4:00 PM: Dentist (event)");
        assert_eq!(show(&[], d("2026-12-29"), 1, d("2026-12-28")), "Nothing is planned for tomorrow (Tuesday, December 29).");
    }

    #[test]
    fn finds_entries_by_name() {
        let w = week();
        for (said, id) in [("dentist", "b"), ("my dentist appointment", "b"), ("Dentist appointment", "b"), ("read a book", "a"), ("book", "a"), ("sam", "c"), ("Call Kim", "d")] {
            assert_eq!(pick(&w, said).map(|e| e.id), Ok(id.to_string()), "{said}");
        }
        assert_eq!(pick(&w, "read").unwrap().day, "2026-12-28", "the next one of a repeating entry");
        assert!(pick(&w, "haircut").unwrap_err().contains("nothing called"));
        assert!(pick(&w, "call").unwrap_err().contains("several"));
        assert!(pick(&w, "").is_err() && pick(&w, "appointment").is_err());
    }

    #[test]
    fn moving_is_not_adding() {
        assert_eq!(wants_change("move my dentist appointment tomorrow to 5 pm"), Some("move"));
        assert_eq!(wants_change("can you please reschedule the gym?"), Some("move"));
        assert_eq!(wants_change("cancel my dentist"), Some("remove"));
        for t in ["add cancel the gym contract on friday", "put move the car on my list", "dentist friday at 3", "schedule a call to change the plan"] {
            assert_eq!(wants_change(t), None, "{t}");
        }
    }

    #[test]
    fn afternoon_or_morning() {
        for (given, asked, want) in [("3:30", "add haircut on friday at 3:30 pm", 930), ("3:30 PM", "x", 930), ("3", "dentist at 3", 900), ("9", "gym at 9", 540), ("9", "movie at 9 tonight", 1260),
            ("5:00", "move it to 5 p.m.", 1020), ("5:00", "run at 5am", 300), ("5", "run at 5 in the morning", 300), ("15:30", "x", 930), ("12:00", "lunch at 12", 720), ("noon", "x", 720), ("8", "from 8 am to 5 pm", 480)] {
            assert_eq!(time(given, asked), Ok(want), "{given} / {asked}");
        }
    }
}
