//! The weather, from Open-Meteo: free, without an account or a key. It is only told the name of the place.

use serde_json::Value;
use std::time::Duration;

fn get(url: &str, query: &[(&str, &str)]) -> Result<Value, String> {
    let agent: ureq::Agent = ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(12))).build().into();
    let mut r = agent.get(url);
    for (k, v) in query {
        r = r.query(k, v);
    }
    let t = r.call().and_then(|mut r| r.body_mut().read_to_string()).map_err(|e| format!("the weather service did not answer ({e})"))?;
    serde_json::from_str(&t).map_err(|e| e.to_string())
}

/// The weather now and for the next days, in the units used there.
pub fn report(place: &str) -> Result<String, String> {
    let place: String = place.trim().chars().take(80).collect();
    if place.is_empty() {
        return Err("no place given. Ask the user which town, and tell them they can set it in Orbem under Settings, PC assistant".into());
    }
    let spot = find(&place)?;
    let us = matches!(spot["country_code"].as_str(), Some("US" | "LR" | "BS" | "BZ" | "KY" | "PW"));
    let (lat, lon) = (spot["latitude"].to_string(), spot["longitude"].to_string());
    let (deg, wind) = if us { ("fahrenheit", "mph") } else { ("celsius", "kmh") };
    let w = get("https://api.open-meteo.com/v1/forecast", &[("latitude", &lat), ("longitude", &lon), ("timezone", "auto"), ("forecast_days", "7"),
        ("current", "temperature_2m,apparent_temperature,weather_code,wind_speed_10m,relative_humidity_2m"),
        ("daily", "weather_code,temperature_2m_max,temperature_2m_min,precipitation_probability_max"), ("temperature_unit", deg), ("wind_speed_unit", wind)])?;
    let name = [spot["name"].as_str(), spot["admin1"].as_str().filter(|a| Some(*a) != spot["name"].as_str()), spot["country"].as_str()].into_iter().flatten().collect::<Vec<_>>().join(", ");
    text(&name, &w, if us { "°F" } else { "°C" }, if us { "mph" } else { "km/h" }).ok_or_else(|| "the weather service sent something unexpected".into())
}

/// "Austin, Texas" → the place itself: the service only looks up the first part, so the rest picks among the results.
fn find(place: &str) -> Result<Value, String> {
    let mut parts = place.split(',').map(str::trim).filter(|p| !p.is_empty());
    let first = parts.next().unwrap_or(place);
    let rest: Vec<String> = parts.map(str::to_lowercase).collect();
    let found = get("https://geocoding-api.open-meteo.com/v1/search", &[("name", first), ("count", "20"), ("language", "en")])?;
    pick(found["results"].as_array().map(Vec::as_slice).unwrap_or_default(), &rest).cloned().ok_or_else(|| format!("no town called \"{place}\" was found"))
}
fn pick<'a>(all: &'a [Value], rest: &[String]) -> Option<&'a Value> {
    all.iter().find(|r| rest.iter().all(|w| ["admin1", "admin2", "country", "country_code"].iter().any(|k| {
        let v = r[*k].as_str().unwrap_or("").to_lowercase();
        v == *w || state(w).is_some_and(|s| v == s) || (w.len() > 3 && v.starts_with(w.as_str())) || (w == "usa" && v == "us") || (w == "uk" && v == "gb")
    }))).or_else(|| all.first().filter(|_| rest.is_empty()))
}
/// "tx" → "texas"
fn state(w: &str) -> Option<&'static str> {
    const S: &str = "al alabama,ak alaska,az arizona,ar arkansas,ca california,co colorado,ct connecticut,de delaware,fl florida,ga georgia,hi hawaii,id idaho,il illinois,\
in indiana,ia iowa,ks kansas,ky kentucky,la louisiana,me maine,md maryland,ma massachusetts,mi michigan,mn minnesota,ms mississippi,mo missouri,mt montana,ne nebraska,nv nevada,\
nh new hampshire,nj new jersey,nm new mexico,ny new york,nc north carolina,nd north dakota,oh ohio,ok oklahoma,or oregon,pa pennsylvania,ri rhode island,sc south carolina,\
sd south dakota,tn tennessee,tx texas,ut utah,vt vermont,va virginia,wa washington,wv west virginia,wi wisconsin,wy wyoming";
    S.split(',').find_map(|p| p.split_once(' ').filter(|(k, _)| *k == w).map(|(_, v)| v))
}

fn text(name: &str, w: &Value, deg: &str, wind: &str) -> Option<String> {
    let (now, d) = (&w["current"], &w["daily"]);
    let n = |v: &Value| v.as_f64().map(|x| x.round() as i64);
    let mut out = format!("Weather in {name}. Now: {}, {}{deg}, feels like {}{deg}, wind {} {wind}, humidity {}%.", sky(now["weather_code"].as_u64()?),
        n(&now["temperature_2m"])?, n(&now["apparent_temperature"])?, n(&now["wind_speed_10m"])?, n(&now["relative_humidity_2m"])?);
    for (i, day) in d["time"].as_array()?.iter().enumerate() {
        let date = chrono::NaiveDate::parse_from_str(day.as_str()?, "%Y-%m-%d").ok()?;
        let label = match i { 0 => "Today".to_string(), 1 => "Tomorrow".into(), _ => date.format("%A, %B %-d").to_string() };
        let rain = n(&d["precipitation_probability_max"][i]).map(|r| format!(", {r}% chance of rain or snow")).unwrap_or_default();
        out.push_str(&format!("\n{label}: {}, {} to {}{deg}{rain}", sky(d["weather_code"][i].as_u64()?), n(&d["temperature_2m_min"][i])?, n(&d["temperature_2m_max"][i])?));
    }
    Some(out)
}
/// The weather codes of the World Meteorological Organization.
fn sky(code: u64) -> &'static str {
    match code {
        0 => "clear", 1 => "mostly clear", 2 => "partly cloudy", 3 => "overcast", 45 | 48 => "fog", 51..=57 => "drizzle", 61 | 80 => "light rain", 63 | 81 => "rain",
        65 | 82 => "heavy rain", 66 | 67 => "freezing rain", 71 | 85 => "light snow", 73 | 77 => "snow", 75 | 86 => "heavy snow", 95 => "thunderstorms", 96 | 99 => "thunderstorms with hail",
        _ => "mixed",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn picks_the_right_town() {
        let all = [json!({"name": "Paris", "admin1": "Île-de-France", "country": "France", "country_code": "FR"}), json!({"name": "Paris", "admin1": "Texas", "country": "United States", "country_code": "US"})];
        let of = |r: &[&str]| pick(&all, &r.iter().map(|s| s.to_string()).collect::<Vec<_>>()).map(|v| v["country_code"].as_str().unwrap().to_string());
        assert_eq!((of(&[]), of(&["texas"]), of(&["tx"]), of(&["usa"])), (Some("FR".into()), Some("US".into()), Some("US".into()), Some("US".into())));
        assert_eq!(of(&["spain"]), None);
    }

    #[test]
    fn says_it_in_words() {
        let w = json!({"current": {"temperature_2m": 41.6, "apparent_temperature": 35.0, "weather_code": 3, "wind_speed_10m": 9.4, "relative_humidity_2m": 80},
            "daily": {"time": ["2026-12-28", "2026-12-29", "2026-12-30"], "weather_code": [61, 0, 73], "temperature_2m_max": [44.0, 50.2, 30.0], "temperature_2m_min": [33.0, 31.0, 20.0], "precipitation_probability_max": [70, null, 90]}});
        assert_eq!(text("Paris, Texas", &w, "°F", "mph").unwrap(), "Weather in Paris, Texas. Now: overcast, 42°F, feels like 35°F, wind 9 mph, humidity 80%.\n\
            Today: light rain, 33 to 44°F, 70% chance of rain or snow\nTomorrow: clear, 31 to 50°F\nWednesday, December 30: snow, 20 to 30°F, 90% chance of rain or snow");
        assert!(text("x", &json!({}), "", "").is_none());
    }

    #[test]
    #[ignore] // reaches the internet
    fn live_weather() {
        for p in ["Austin, TX", "London", "Paris, Texas"] {
            println!("{}\n", report(p).unwrap());
        }
        assert!(report("Qwxzzyplace").is_err());
    }
}
