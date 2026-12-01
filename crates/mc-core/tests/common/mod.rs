//! Shared by the integration tests: how long to wait for something to happen.
//!
//! GitHub's Windows runners sometimes stall for many seconds, so an app that
//! attaches in under a second here can miss a 15 s wait there. CI sets
//! `MC_TEST_TIME_SCALE` (4 on Windows) to stretch these waits; a local run
//! keeps them as written. Only waits for something to happen are stretched,
//! never a check that something does not.

use std::time::Duration;

/// `n` seconds, times `MC_TEST_TIME_SCALE` (1 when unset or not a number from 1 to 20).
pub fn secs(n: u64) -> Duration {
    Duration::from_secs(n * scale(std::env::var("MC_TEST_TIME_SCALE").ok().as_deref()))
}

/// The scale `value` asks for: a whole number from 1 to 20, else 1.
pub fn scale(value: Option<&str>) -> u64 {
    value.and_then(|v| v.trim().parse::<u64>().ok()).filter(|n| (1..=20).contains(n)).unwrap_or(1)
}
