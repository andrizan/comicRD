//! This process, as the system sees it.

/// Milliseconds since this process was started, from the kernel's records.
/// Known on Linux only.
#[cfg(target_os = "linux")]
pub fn since_start() -> Option<f64> {
    let stat = std::fs::read_to_string("/proc/self/stat").ok()?;
    // Field 22, counted after the parenthesised name; in 1/100 s since boot.
    let started: f64 = stat.rsplit_once(") ")?.1.split(' ').nth(19)?.parse().ok()?;
    let uptime = std::fs::read_to_string("/proc/uptime").ok()?;
    let now: f64 = uptime.split(' ').next()?.parse().ok()?;
    Some(now * 1000. - started * 10.)
}

#[cfg(not(target_os = "linux"))]
pub fn since_start() -> Option<f64> {
    None
}
