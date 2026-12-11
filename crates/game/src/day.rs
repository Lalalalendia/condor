use std::time::{SystemTime, UNIX_EPOCH};

pub fn day_at(now: SystemTime) -> Option<u32> {
    u32::try_from(now.duration_since(UNIX_EPOCH).ok()?.as_secs() / 86_400).ok()
}

pub fn market_seed(day: u32) -> u32 {
    day.wrapping_mul(0x9e37_79b9).rotate_left(13) ^ 0x796f_5c31
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn utc_day_and_market_change_at_midnight_only() {
        let start = UNIX_EPOCH + Duration::from_secs(86_400 * 20_000);
        let last = start + Duration::from_secs(86_399);
        assert_eq!(day_at(start), Some(20_000));
        assert_eq!(day_at(last), day_at(start));
        assert_eq!(day_at(last + Duration::from_secs(1)), Some(20_001));
        assert_eq!(
            market_seed(day_at(start).unwrap()),
            market_seed(day_at(last).unwrap())
        );
        assert_ne!(market_seed(20_000), market_seed(20_001));
        assert_eq!(day_at(UNIX_EPOCH - Duration::from_secs(1)), None);
    }
}
