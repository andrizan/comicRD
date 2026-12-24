//! What a running process costs, read from outside it.
//!
//! On Linux: memory from `smaps_rollup`, GPU buffers from the DRM `fdinfo`
//! entries and CPU time from `stat`. On Windows the same from the system's
//! process and performance counters (`windows.rs`). Elsewhere nothing is sampled
//! and the memory and CPU budgets are reported as not measured.

// The readings are parsed by plain functions that the tests cover everywhere.
#![cfg_attr(not(target_os = "linux"), allow(dead_code))]

use std::path::Path;

/// One reading of a process.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Sample {
    /// Everything resident, shared libraries included.
    pub rss_kb: u64,
    /// Memory the process allocated itself (heap, stacks, anonymous maps).
    pub anon_kb: u64,
    /// GPU buffers, in video memory and in system memory.
    pub gpu_kb: u64,
    /// CPU time used so far, user plus system.
    pub cpu_ms: u64,
}

impl Sample {
    /// What the app itself holds: its own allocations plus its GPU buffers.
    ///
    /// The budget is on this figure and not on the resident or proportional
    /// size, because those include the graphics driver's libraries (well over
    /// 100 MB with Mesa), and the proportional size also moves with whatever
    /// other programs happen to share those libraries.
    pub fn own_mb(&self) -> f64 {
        (self.anon_kb + self.gpu_kb) as f64 / 1024.
    }

    pub fn resident_mb(&self) -> f64 {
        (self.rss_kb + self.gpu_kb) as f64 / 1024.
    }
}

#[cfg(target_os = "linux")]
pub fn take(pid: u32) -> Option<Sample> {
    let proc_dir = format!("/proc/{pid}");
    let rollup = std::fs::read_to_string(format!("{proc_dir}/smaps_rollup")).ok()?;
    let stat = std::fs::read_to_string(format!("{proc_dir}/stat")).ok()?;
    Some(Sample {
        rss_kb: field_kb(&rollup, "Rss:")?,
        anon_kb: field_kb(&rollup, "Anonymous:")?,
        gpu_kb: gpu_kb(Path::new(&proc_dir)),
        cpu_ms: cpu_ms(&stat)?,
    })
}

#[cfg(windows)]
pub use super::windows::{drop_cache, take};

#[cfg(not(any(target_os = "linux", windows)))]
pub fn take(_pid: u32) -> Option<Sample> {
    None
}

/// `Rss:   1234 kB` in a `smaps_rollup` listing.
fn field_kb(text: &str, name: &str) -> Option<u64> {
    text.lines()
        .find_map(|line| line.strip_prefix(name))?
        .split_whitespace()
        .next()?
        .parse()
        .ok()
}

/// User plus system time from `/proc/<pid>/stat`.
#[cfg(target_os = "linux")]
fn cpu_ms(stat: &str) -> Option<u64> {
    // SAFETY: sysconf only reads a system constant.
    let ticks_per_second = unsafe { libc::sysconf(libc::_SC_CLK_TCK) };
    let ticks = cpu_ticks(stat)?;
    u64::try_from(ticks_per_second)
        .ok()
        .filter(|per_second| *per_second > 0)
        .map(|per_second| ticks * 1000 / per_second)
}

/// The process name may hold spaces and brackets, so fields are counted from
/// the last `)`: utime and stime are the 12th and 13th after it.
fn cpu_ticks(stat: &str) -> Option<u64> {
    let mut fields = stat.rsplit_once(") ")?.1.split(' ');
    let user: u64 = fields.nth(11)?.parse().ok()?;
    let system: u64 = fields.next()?.parse().ok()?;
    Some(user + system)
}

/// GPU memory over the process's DRM clients, each counted once however many
/// file descriptors point at it.
fn gpu_kb(proc_dir: &Path) -> u64 {
    let Ok(entries) = std::fs::read_dir(proc_dir.join("fdinfo")) else {
        return 0;
    };
    let mut seen = Vec::new();
    let mut total = 0;
    for entry in entries.flatten() {
        let Ok(text) = std::fs::read_to_string(entry.path()) else {
            continue;
        };
        let Some(client) = drm_client(&text) else {
            continue;
        };
        if !seen.contains(&client) {
            total += drm_memory_kb(&text);
            seen.push(client);
        }
    }
    total
}

/// The device and client an fdinfo entry belongs to, when it is a DRM one.
fn drm_client(fdinfo: &str) -> Option<(String, String)> {
    let value = |key: &str| {
        fdinfo
            .lines()
            .find_map(|line| line.strip_prefix(key))
            .map(|rest| rest.trim().to_string())
    };
    value("drm-driver:")?;
    Some((
        value("drm-pdev:").unwrap_or_default(),
        value("drm-client-id:")?,
    ))
}

/// Video memory plus GTT of one client. Drivers report either `drm-total-*`
/// or the older `drm-memory-*`.
fn drm_memory_kb(fdinfo: &str) -> u64 {
    ["vram", "gtt"]
        .iter()
        .filter_map(|region| {
            ["drm-total-", "drm-memory-"].iter().find_map(|prefix| {
                let key = format!("{prefix}{region}:");
                let rest = fdinfo.lines().find_map(|line| line.strip_prefix(&key))?;
                rest.split_whitespace().next()?.parse::<u64>().ok()
            })
        })
        .sum()
}

/// Asks the kernel to forget its cached copy of `files`, so the next read
/// comes from the disk.
#[cfg(target_os = "linux")]
pub fn drop_cache(files: &[std::path::PathBuf]) -> bool {
    use std::os::fd::AsRawFd;
    for path in files {
        let Ok(file) = std::fs::File::open(path) else {
            continue;
        };
        // SAFETY: the descriptor is open for the whole call; fadvise only
        // advises the page cache.
        unsafe {
            libc::posix_fadvise(file.as_raw_fd(), 0, 0, libc::POSIX_FADV_DONTNEED);
        }
    }
    true
}

#[cfg(not(any(target_os = "linux", windows)))]
pub fn drop_cache(_files: &[std::path::PathBuf]) -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_fields_from_a_rollup() {
        let rollup = "Rss:              255000 kB\nPss:              227000 kB\nAnonymous:  5 kB\n";
        assert_eq!(field_kb(rollup, "Rss:"), Some(255_000));
        assert_eq!(field_kb(rollup, "Anonymous:"), Some(5));
        assert_eq!(field_kb(rollup, "Swap:"), None);
    }

    #[test]
    fn own_memory_leaves_the_shared_libraries_out() {
        let sample = Sample {
            rss_kb: 300 * 1024,
            anon_kb: 100 * 1024,
            gpu_kb: 50 * 1024,
            cpu_ms: 0,
        };
        assert_eq!(sample.own_mb(), 150.);
        assert_eq!(sample.resident_mb(), 350.);
    }

    #[test]
    fn counts_cpu_ticks_past_a_name_with_spaces_and_brackets() {
        let stat = "4242 (comic rd) x) S 1 2 3 4 5 6 7 8 9 10 250 50 0 0 20 0";
        assert_eq!(cpu_ticks(stat), Some(300));
    }

    #[test]
    fn sums_drm_memory_and_prefers_the_total_keys() {
        let fdinfo = "pos:\t0\ndrm-driver:\tamdgpu\ndrm-pdev:\t0000:05:00.0\ndrm-client-id:\t77\n\
                      drm-total-vram:\t500 KiB\ndrm-memory-vram:\t9 KiB\ndrm-memory-gtt:\t20 KiB\n";
        assert_eq!(drm_memory_kb(fdinfo), 520);
        assert_eq!(
            drm_client(fdinfo),
            Some(("0000:05:00.0".to_string(), "77".to_string()))
        );
        assert_eq!(drm_client("pos:\t0\nflags:\t02\n"), None);
    }
}
