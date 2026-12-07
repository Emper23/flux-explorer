use jiff::{tz::TimeZone, Timestamp};
use std::time::SystemTime;

pub(crate) fn now_nanos() -> i128 {
    Timestamp::now().as_nanosecond()
}

pub(crate) fn now_millis() -> i64 {
    Timestamp::now().as_millisecond()
}

pub(crate) fn format_local(time: SystemTime, pattern: &str) -> String {
    format_in_zone(time, TimeZone::system(), pattern)
}

pub(crate) fn format_in_zone(time: SystemTime, zone: TimeZone, pattern: &str) -> String {
    match Timestamp::try_from(time) {
        Ok(ts) => ts.to_zoned(zone).strftime(pattern).to_string(),
        Err(_) => "-".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, UNIX_EPOCH};

    #[test]
    fn preserves_existing_display_and_history_formats() {
        let instant = UNIX_EPOCH + Duration::from_secs(1_704_067_200);
        let zone = TimeZone::get("Asia/Bangkok").unwrap();
        assert_eq!(format_in_zone(instant, zone.clone(), "%d/%m/%Y %H:%M"), "01/01/2024 07:00");
        assert_eq!(format_in_zone(instant, zone.clone(), "%Y-%m-%d %H:%M"), "2024-01-01 07:00");
        assert_eq!(format_in_zone(instant, zone, "%Y-%m-%d %H:%M:%S"), "2024-01-01 07:00:00");
    }

    #[test]
    fn formats_pre_epoch_and_dst_dates() {
        let old = UNIX_EPOCH - Duration::from_secs(60);
        assert_eq!(format_in_zone(old, TimeZone::UTC, "%Y-%m-%d %H:%M"), "1969-12-31 23:59");
        let zone = TimeZone::get("America/New_York").unwrap();
        let winter = UNIX_EPOCH + Duration::from_secs(1_704_067_200);
        let summer = UNIX_EPOCH + Duration::from_secs(1_719_792_000);
        assert_eq!(format_in_zone(winter, zone.clone(), "%H:%M"), "19:00");
        assert_eq!(format_in_zone(summer, zone, "%H:%M"), "20:00");
    }
}
