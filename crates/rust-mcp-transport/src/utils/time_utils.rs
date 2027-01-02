use web_time::{SystemTime, UNIX_EPOCH};

#[allow(dead_code)]
pub fn current_timestamp() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos()
}
