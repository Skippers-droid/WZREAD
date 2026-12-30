use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

static HLC: AtomicU64 = AtomicU64::new(0);

fn now_millis() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

pub fn next_changed_at() -> u64 {
    let now = now_millis();
    loop {
        let current = HLC.load(Ordering::Relaxed);
        let next = if current >= now { current + 1 } else { now };
        match HLC.compare_exchange_weak(current, next, Ordering::Relaxed, Ordering::Relaxed) {
            Ok(_) => return next,
            Err(_) => continue,
        }
    }
}

pub fn is_newer(a: u64, b: u64) -> bool {
    a > b
}