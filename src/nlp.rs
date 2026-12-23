//! Lightweight natural-language due-time extractor for task text.
//! Supports phrases such as:
//! - "buy milk in 20m" / "stretch in 2h" / "walk in 1h 30m"
//! - "pay rent tomorrow 9am" / "call mom tomorrow at 6:30pm" / "standup tomorrow"
//! - "dinner today 7pm" / "submit report at 18:00" / "email bob 6pm"

use crate::model::DUE_FORMAT;
use chrono::{Duration as ChronoDuration, NaiveDateTime, NaiveTime};

pub fn extract_natural_due(input: &str, now: NaiveDateTime) -> (String, Option<String>) {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return (String::new(), None);
    }

    let words: Vec<&str> = trimmed.split_whitespace().collect();
    let lower: Vec<String> = words.iter().map(|w| w.to_lowercase()).collect();

    // 1. "in <N>m" / "in <N>h" / "in <N>d" / "in <N>h <M>m" at the end
    if let Some((cut, dt)) = match_relative_in(&lower, now) {
        let clean = words[..cut].join(" ").trim_end_matches(&[',', '-', ';'][..]).trim().to_string();
        if !clean.is_empty() {
            return (clean, Some(dt.format(DUE_FORMAT).to_string()));
        }
    }

    // 2. "tomorrow [at] <time>" or "today [at] <time>" or standalone "tomorrow" / "today"
    if let Some((cut, dt)) = match_day_and_time(&lower, now) {
        let clean = words[..cut].join(" ").trim_end_matches(&[',', '-', ';'][..]).trim().to_string();
        if !clean.is_empty() {
            return (clean, Some(dt.format(DUE_FORMAT).to_string()));
        }
    }

    // 3. Trailing "at <time>" or standalone "<H>am/<H>pm/<HH:MM>"
    if let Some((cut, time)) = match_trailing_time(&lower) {
        let has_at = cut > 0 && lower[cut - 1] == "at";
        let final_cut = if has_at { cut - 1 } else { cut };
        if final_cut > 0 {
            let date = if time <= now.time() {
                now.date() + ChronoDuration::days(1)
            } else {
                now.date()
            };
            let dt = NaiveDateTime::new(date, time);
            let clean = words[..final_cut].join(" ").trim_end_matches(&[',', '-', ';'][..]).trim().to_string();
            if !clean.is_empty() {
                return (clean, Some(dt.format(DUE_FORMAT).to_string()));
            }
        }
    }

    (trimmed.to_string(), None)
}

fn match_relative_in(lower: &[String], now: NaiveDateTime) -> Option<(usize, NaiveDateTime)> {
    let n = lower.len();
    // "... in 1h 30m"
    if n >= 4 && lower[n - 3] == "in" {
        if let (Some(h), Some(m)) = (parse_unit(&lower[n - 2], 'h'), parse_unit(&lower[n - 1], 'm'))
        {
            return Some((
                n - 3,
                now + ChronoDuration::hours(h) + ChronoDuration::minutes(m),
            ));
        }
    }
    // "... in 20m" / "in 2h" / "in 3d"
    if n >= 3 && lower[n - 2] == "in" {
        let tok = &lower[n - 1];
        if let Some(m) = parse_unit(tok, 'm') {
            return Some((n - 2, now + ChronoDuration::minutes(m)));
        }
        if let Some(h) = parse_unit(tok, 'h') {
            return Some((n - 2, now + ChronoDuration::hours(h)));
        }
        if let Some(d) = parse_unit(tok, 'd') {
            return Some((n - 2, now + ChronoDuration::days(d)));
        }
    }
    None
}

fn parse_unit(token: &str, suffix: char) -> Option<i64> {
    let cleaned = token.trim_end_matches(&['.', ',', '!'][..]);
    let num_str = cleaned.strip_suffix(suffix)?;
    let val: i64 = num_str.parse().ok()?;
    if val > 0 && val <= 1000 {
        Some(val)
    } else {
        None
    }
}

fn match_day_and_time(lower: &[String], now: NaiveDateTime) -> Option<(usize, NaiveDateTime)> {
    let n = lower.len();
    let default_time = NaiveTime::from_hms_opt(9, 0, 0).unwrap();

    // "... tomorrow at 6pm" (n >= 4)
    if n >= 4 && lower[n - 2] == "at" {
        if let Some(time) = parse_time_token(&lower[n - 1]) {
            if let Some(offset) = parse_day_word(&lower[n - 3]) {
                let date = now.date() + ChronoDuration::days(offset);
                return Some((n - 3, NaiveDateTime::new(date, time)));
            }
        }
    }

    // "... tomorrow 6pm" (n >= 3)
    if n >= 3 {
        if let Some(time) = parse_time_token(&lower[n - 1]) {
            if let Some(offset) = parse_day_word(&lower[n - 2]) {
                let date = now.date() + ChronoDuration::days(offset);
                return Some((n - 2, NaiveDateTime::new(date, time)));
            }
        }
    }

    // "... tomorrow" / "... today" (n >= 2)
    if n >= 2 {
        if let Some(offset) = parse_day_word(&lower[n - 1]) {
            let date = now.date() + ChronoDuration::days(offset);
            let time = if offset == 0 {
                NaiveTime::from_hms_opt(18, 0, 0).unwrap()
            } else {
                default_time
            };
            return Some((n - 1, NaiveDateTime::new(date, time)));
        }
    }

    None
}

fn parse_day_word(word: &str) -> Option<i64> {
    match word.trim_end_matches(&['.', ',', '!'][..]) {
        "today" => Some(0),
        "tomorrow" | "tmrw" => Some(1),
        _ => None,
    }
}

fn match_trailing_time(lower: &[String]) -> Option<(usize, NaiveTime)> {
    let n = lower.len();
    if n < 2 {
        return None;
    }
    let last = &lower[n - 1];
    // Require explicit "am"/"pm", ":", or preceding "at" so plain numbers aren't mistaken for times
    let explicit = last.ends_with("am")
        || last.ends_with("pm")
        || last.contains(':')
        || (n >= 3 && lower[n - 2] == "at");
    if !explicit {
        return None;
    }
    parse_time_token(last).map(|t| (n - 1, t))
}

fn parse_time_token(raw: &str) -> Option<NaiveTime> {
    let tok = raw.trim_end_matches(&['.', ',', '!'][..]);
    let (time_part, ampm) = if let Some(s) = tok.strip_suffix("am") {
        (s, Some(false))
    } else if let Some(s) = tok.strip_suffix("pm") {
        (s, Some(true))
    } else {
        (tok, None)
    };

    let (h, m): (u32, u32) = if let Some((hs, ms)) = time_part.split_once(':') {
        (hs.parse().ok()?, ms.parse().ok()?)
    } else {
        (time_part.parse().ok()?, 0)
    };

    if m > 59 {
        return None;
    }

    let hour24 = match ampm {
        Some(false) => {
            if h == 0 || h > 12 {
                return None;
            }
            if h == 12 { 0 } else { h }
        }
        Some(true) => {
            if h == 0 || h > 12 {
                return None;
            }
            if h == 12 { 12 } else { h + 12 }
        }
        None => {
            if h > 23 {
                return None;
            }
            h
        }
    };

    NaiveTime::from_hms_opt(hour24, m, 0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::NaiveDate;

    fn base_now() -> NaiveDateTime {
        NaiveDateTime::new(
            NaiveDate::from_ymd_opt(2026, 12, 23).unwrap(),
            NaiveTime::from_hms_opt(10, 0, 0).unwrap(),
        )
    }

    #[test]
    fn parses_relative_durations() {
        let now = base_now();
        let (t, d) = extract_natural_due("stretch in 20m", now);
        assert_eq!(t, "stretch");
        assert_eq!(d.as_deref(), Some("2026-12-23 10:20"));

        let (t2, d2) = extract_natural_due("deep work in 1h 30m", now);
        assert_eq!(t2, "deep work");
        assert_eq!(d2.as_deref(), Some("2026-12-23 11:30"));

        let (t3, d3) = extract_natural_due("check mail in 2d", now);
        assert_eq!(t3, "check mail");
        assert_eq!(d3.as_deref(), Some("2026-12-25 10:00"));
    }

    #[test]
    fn parses_day_and_time() {
        let now = base_now();
        let (t, d) = extract_natural_due("pay rent tomorrow 9am", now);
        assert_eq!(t, "pay rent");
        assert_eq!(d.as_deref(), Some("2026-12-24 09:00"));

        let (t2, d2) = extract_natural_due("call mom today at 6:30pm", now);
        assert_eq!(t2, "call mom");
        assert_eq!(d2.as_deref(), Some("2026-12-23 18:30"));

        let (t3, d3) = extract_natural_due("review notes tmrw", now);
        assert_eq!(t3, "review notes");
        assert_eq!(d3.as_deref(), Some("2026-12-24 09:00"));
    }

    #[test]
    fn parses_trailing_clock_time_and_rolls_next_day_if_past() {
        let now = base_now();
        let (t, d) = extract_natural_due("gym 6pm", now);
        assert_eq!(t, "gym");
        assert_eq!(d.as_deref(), Some("2026-12-23 18:00"));

        let (t2, d2) = extract_natural_due("coffee 8am", now);
        assert_eq!(t2, "coffee");
        assert_eq!(d2.as_deref(), Some("2026-12-24 08:00"));
    }

    #[test]
    fn leaves_plain_numbers_and_normal_text_untouched() {
        let now = base_now();
        let (t, d) = extract_natural_due("buy 3 apples", now);
        assert_eq!(t, "buy 3 apples");
        assert_eq!(d, None);

        let (t2, d2) = extract_natural_due("read chapter 4", now);
        assert_eq!(t2, "read chapter 4");
        assert_eq!(d2, None);
    }
}
