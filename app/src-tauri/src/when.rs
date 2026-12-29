//! Days and times the way people say them: "tomorrow", "friday", "3pm". The small model passes them on as they were
//! said, because it is bad at working out dates itself.

use chrono::{Datelike, Days, NaiveDate, NaiveTime, Weekday};

pub fn today() -> NaiveDate {
    chrono::Local::now().date_naive()
}

/// "today", "tomorrow", "in 3 days", "friday", "next friday", "2026-12-30", "dec 30", "30 december", "12/30".
pub fn day(said: &str, today: NaiveDate) -> Result<NaiveDate, String> {
    let t = said.to_lowercase().replace([',', '.'], " ");
    let t = t.trim();
    if let Some(d) = t.get(..10).and_then(|d| NaiveDate::parse_from_str(d, "%Y-%m-%d").ok()) {
        return Ok(d);
    }
    let words: Vec<&str> = t.split_whitespace().filter(|w| !["on", "the", "this", "of", "coming", "at"].contains(w)).collect();
    let add = |n: u64| today.checked_add_days(Days::new(n)).ok_or_else(|| "that day is too far away".to_string());
    match words.as_slice() {
        [] | ["today" | "tonight" | "now"] => return Ok(today),
        ["tomorrow", ..] => return add(1),
        ["yesterday"] => return today.pred_opt().ok_or_else(|| "no such day".into()),
        ["day", "after", "tomorrow"] => return add(2),
        ["in", n, "day" | "days"] => return add(number(n).ok_or("say how many days")?.min(3650)),
        ["in", n, "week" | "weeks"] => return add(number(n).ok_or("say how many weeks")?.min(520) * 7),
        ["next", "week"] => return add(7),
        [w] | [w, "morning" | "afternoon" | "evening" | "night"] if weekday(w).is_some() => return Ok(upcoming(weekday(w).unwrap(), today)),
        // the one after the coming one, unless that is still most of a week away
        ["next", w] if weekday(w).is_some() => {
            let d = upcoming(weekday(w).unwrap(), today);
            return if d == today || (d - today).num_days() < 3 { d.checked_add_days(Days::new(7)).ok_or_else(|| "no such day".into()) } else { Ok(d) };
        }
        _ => {}
    }
    // 12/30 or 12/30/2027
    let parts: Vec<u32> = if words.len() == 1 && words[0].contains('/') { words[0].split('/').filter_map(|n| n.parse().ok()).collect() } else { vec![] };
    let (month, date, year) = match parts.as_slice() {
        [m, d] => (Some(*m), Some(*d), None),
        [m, d, y] => (Some(*m), Some(*d), Some(if *y < 100 { 2000 + *y as i32 } else { *y as i32 })),
        _ => (
            words.iter().find_map(|w| month(w)),
            words.iter().find_map(|w| w.trim_end_matches(["s", "t", "n", "d", "r", "h"].map(|c: &str| c.chars().next().unwrap())).parse().ok().filter(|n: &u32| (1..=31).contains(n))),
            words.iter().find_map(|w| w.parse().ok().filter(|y: &i32| (2000..2200).contains(y))),
        ),
    };
    if let (Some(m), Some(d)) = (month, date) {
        let this = NaiveDate::from_ymd_opt(year.unwrap_or(today.year()), m, d);
        // without a year it is the next one to come
        return match this {
            Some(x) if year.is_none() && x < today => NaiveDate::from_ymd_opt(today.year() + 1, m, d),
            x => x,
        }.ok_or_else(|| format!("there is no {said}"));
    }
    Err(format!("I don't know which day \"{said}\" is. Use today, tomorrow, a weekday or a date like 2026-12-30"))
}
fn number(w: &str) -> Option<u64> {
    let words = ["zero", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten"];
    w.parse().ok().or_else(|| words.iter().position(|x| *x == w).map(|n| n as u64)).or((w == "a").then_some(1))
}
fn upcoming(w: Weekday, today: NaiveDate) -> NaiveDate {
    let n = (7 + w.num_days_from_monday() - today.weekday().num_days_from_monday()) % 7;
    today.checked_add_days(Days::new(n as u64)).unwrap_or(today)
}
pub fn weekday(w: &str) -> Option<Weekday> {
    let w = w.trim_end_matches('s');
    if w.len() < 3 { None } else { w.parse().ok() } // chrono knows mon and monday
}
fn month(w: &str) -> Option<u32> {
    const M: [&str; 12] = ["january", "february", "march", "april", "may", "june", "july", "august", "september", "october", "november", "december"];
    (w.len() >= 3).then(|| M.iter().position(|m| m.starts_with(w)).map(|n| n as u32 + 1)).flatten().or((w == "sept").then_some(9))
}

/// Minutes after midnight: "3pm", "3:30 pm", "15:00", "noon".
pub fn minutes(said: &str) -> Result<u32, String> {
    let t = said.to_lowercase().replace(['.', ' '], "");
    let t = t.trim_start_matches("at");
    let bad = || format!("I don't know what time \"{said}\" is. Use a time like 3:30 pm");
    match t {
        "noon" | "midday" => return Ok(720),
        "midnight" => return Ok(0),
        _ => {}
    }
    let (n, half) = if let Some(n) = t.strip_suffix("pm") { (n, Some(12)) } else if let Some(n) = t.strip_suffix("am") { (n, Some(0)) } else { (t.trim_end_matches("oclock"), None) };
    let (h, m) = n.split_once(':').unwrap_or((n, "0"));
    let (h, m): (u32, u32) = (h.parse().map_err(|_| bad())?, m.parse().map_err(|_| bad())?);
    match half {
        _ if m > 59 => Err(bad()),
        Some(p) if (1..=12).contains(&h) => Ok((h % 12 + p) * 60 + m),
        None if h < 24 => Ok(h * 60 + m),
        _ => Err(bad()),
    }
}

pub fn clock(minutes: u32) -> String {
    NaiveTime::from_hms_opt(minutes / 60 % 24, minutes % 60, 0).map(|t| t.format("%-I:%M %p").to_string()).unwrap_or_default()
}
/// "today (Monday, December 28)"
pub fn name(d: NaiveDate, today: NaiveDate) -> String {
    let plain = d.format(if d.year() == today.year() { "%A, %B %-d" } else { "%A, %B %-d, %Y" }).to_string();
    match (d - today).num_days() {
        0 => format!("today ({plain})"),
        1 => format!("tomorrow ({plain})"),
        -1 => format!("yesterday ({plain})"),
        _ => plain,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn days_as_people_say_them() {
        let t = NaiveDate::from_ymd_opt(2026, 12, 28).unwrap(); // a Monday
        for (said, want) in [("today", "2026-12-28"), ("Tomorrow", "2026-12-29"), ("tomorrow morning", "2026-12-29"), ("friday", "2027-01-01"), ("on Friday", "2027-01-01"),
            ("monday", "2026-12-28"), ("next monday", "2027-01-04"), ("next tuesday", "2027-01-05"), ("next friday", "2027-01-01"), ("in three days", "2026-12-31"),
            ("in 2 weeks", "2027-01-11"), ("2027-02-03", "2027-02-03"), ("2027-02-03T10:00", "2027-02-03"), ("dec 30", "2026-12-30"), ("January 5th", "2027-01-05"),
            ("the 3rd of March", "2027-03-03"), ("12/30", "2026-12-30"), ("1/2", "2027-01-02"), ("December 1 2027", "2027-12-01"), ("", "2026-12-28")] {
            assert_eq!(day(said, t).map(|d| d.to_string()), Ok(want.to_string()), "{said}");
        }
        for bad in ["someday", "feb 30", "13/45", "32 december"] {
            assert!(day(bad, t).is_err(), "{bad}");
        }
    }

    #[test]
    fn times_as_people_say_them() {
        for (said, want) in [("3pm", 900), ("3:30 PM", 930), ("15:00", 900), ("12 am", 0), ("12pm", 720), ("noon", 720), ("9", 540), ("at 7 a.m.", 420), ("00:05", 5)] {
            assert_eq!(minutes(said), Ok(want), "{said}");
        }
        for bad in ["", "25:00", "13pm", "3:75", "soon"] {
            assert!(minutes(bad).is_err(), "{bad}");
        }
        assert_eq!((clock(900), clock(5)), ("3:00 PM".into(), "12:05 AM".into()));
    }
}
