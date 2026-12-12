use chrono::{DateTime, Datelike, Timelike, Utc};
use chrono_tz::America::Santo_Domingo;

/// Parses `"HH:MM"` into minutes since midnight (`0..1440`).
/// Exact parity with `live_scheduler.js::parseTimeToMinutes`.
pub fn parse_time_to_minutes(hhmm: &str) -> Option<u32> {
    let s = hhmm.trim();
    let (h_str, m_str) = s.split_once(':')?;
    if h_str.len() != 2 || m_str.len() != 2 {
        return None;
    }
    let h: u32 = h_str.parse().ok()?;
    let m: u32 = m_str.parse().ok()?;
    if h > 23 || m > 59 {
        return None;
    }
    Some(h * 60 + m)
}

/// Checks whether `now_utc` (converted to `America/Santo_Domingo`) falls inside
/// `[start_time, end_time)` on one of `days_of_week` (`0 = Sunday .. 6 = Saturday`).
/// Handles midnight-crossing windows (e.g. `22:00 -> 02:00`).
pub fn is_within_schedule_window(
    start_time: &str,
    end_time: &str,
    days_of_week: &[u32],
    now_utc: DateTime<Utc>,
) -> bool {
    let Some(s_min) = parse_time_to_minutes(start_time) else {
        return false;
    };
    let Some(e_min) = parse_time_to_minutes(end_time) else {
        return false;
    };
    if s_min == e_min {
        return false;
    }
    let default_days = [0u32, 1, 2, 3, 4, 5, 6];
    let days = if days_of_week.is_empty() {
        &default_days[..]
    } else {
        days_of_week
    };
    let local = now_utc.with_timezone(&Santo_Domingo);
    let cur_min = local.hour() * 60 + local.minute();
    let today = local.weekday().num_days_from_sunday();

    if s_min < e_min {
        days.contains(&today) && cur_min >= s_min && cur_min < e_min
    } else if cur_min >= s_min {
        days.contains(&today)
    } else if cur_min < e_min {
        let yesterday = (today + 6) % 7;
        days.contains(&yesterday)
    } else {
        false
    }
}
