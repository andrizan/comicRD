//! This process, as the system sees it.

use std::time::Duration;

use gpui_kit::BackgroundExecutor;

/// Milliseconds since this process was started, from the kernel's records.
/// Not known on macOS.
#[cfg(target_os = "linux")]
pub fn since_start() -> Option<f64> {
    let stat = std::fs::read_to_string("/proc/self/stat").ok()?;
    // Field 22, counted after the parenthesised name; in 1/100 s since boot.
    let started: f64 = stat.rsplit_once(") ")?.1.split(' ').nth(19)?.parse().ok()?;
    let uptime = std::fs::read_to_string("/proc/uptime").ok()?;
    let now: f64 = uptime.split(' ').next()?.parse().ok()?;
    Some(now * 1000. - started * 10.)
}

#[cfg(windows)]
pub fn since_start() -> Option<f64> {
    use windows_sys::Win32::{
        Foundation::FILETIME,
        System::{
            SystemInformation::GetSystemTimePreciseAsFileTime,
            Threading::{GetCurrentProcess, GetProcessTimes},
        },
    };

    // In steps of 100 ns.
    let ticks =
        |time: FILETIME| (u64::from(time.dwHighDateTime) << 32) | u64::from(time.dwLowDateTime);
    let [mut created, mut exited, mut kernel, mut user, mut now] = [FILETIME::default(); 5];
    // SAFETY: the handle needs no closing, and every structure outlives the
    // call that fills it.
    unsafe {
        let process = GetCurrentProcess();
        if GetProcessTimes(process, &mut created, &mut exited, &mut kernel, &mut user) == 0 {
            return None;
        }
        GetSystemTimePreciseAsFileTime(&mut now);
    }
    Some(ticks(now).saturating_sub(ticks(created)) as f64 / 10_000.)
}

#[cfg(not(any(target_os = "linux", windows)))]
pub fn since_start() -> Option<f64> {
    None
}

/// Waits for `time`, to about a millisecond.
///
/// GPUI's timers are the thread pool's on Windows, and those fire on a grid of
/// 15.6 ms whatever `timeBeginPeriod` asks for (measured on Windows 11): the
/// benchmark's wheel event "every 16 ms" came every 31, and the scroll ran at
/// half speed and 30 fps. A sleeping thread is woken on time.
pub async fn pause(executor: &BackgroundExecutor, time: Duration) {
    if cfg!(windows) {
        executor
            .spawn(async move { std::thread::sleep(time) })
            .await;
    } else {
        executor.timer(time).await;
    }
}

#[cfg(test)]
mod tests {
    #[test]
    #[cfg(any(target_os = "linux", windows))]
    fn a_process_knows_its_age() {
        let age = super::since_start().expect("the system records when it started");
        // Seconds to minutes, not an error in units.
        assert!((0. ..3_600_000.).contains(&age), "{age} ms");
        assert!(super::since_start().unwrap() >= age);
    }
}
