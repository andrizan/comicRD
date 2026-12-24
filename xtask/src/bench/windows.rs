//! The readings behind [`super::sample`] on Windows.

use std::{
    fs::OpenOptions,
    os::windows::fs::OpenOptionsExt,
    path::PathBuf,
    ptr::{null, null_mut},
};

use windows_sys::Win32::{
    Foundation::{CloseHandle, FILETIME, HANDLE},
    Storage::FileSystem::FILE_FLAG_NO_BUFFERING,
    System::{
        Performance::{
            PDH_FMT_COUNTERVALUE_ITEM_W, PDH_FMT_LARGE, PDH_HCOUNTER, PDH_HQUERY, PDH_MORE_DATA,
            PdhAddEnglishCounterW, PdhCollectQueryData, PdhGetFormattedCounterArrayW,
            PdhOpenQueryW,
        },
        ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX2},
        Threading::{GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION},
    },
};

use super::sample::Sample;

pub fn take(pid: u32) -> Option<Sample> {
    let process = Process::open(pid)?;
    let memory = process.memory()?;
    Some(Sample {
        rss_kb: memory.WorkingSetSize as u64 / 1024,
        // What Task Manager shows as the app's memory.
        anon_kb: memory.PrivateWorkingSetSize as u64 / 1024,
        gpu_kb: gpu_kb(pid),
        cpu_ms: process.cpu_ms()?,
    })
}

/// Opening a file unbuffered makes the cache manager drop what it holds of it,
/// as long as nobody else has the file open.
pub fn drop_cache(files: &[PathBuf]) -> bool {
    for path in files {
        let _ = OpenOptions::new()
            .read(true)
            .custom_flags(FILE_FLAG_NO_BUFFERING)
            .open(path);
    }
    true
}

struct Process(HANDLE);

impl Process {
    fn open(pid: u32) -> Option<Self> {
        // SAFETY: opens a handle, or returns null.
        let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
        (!handle.is_null()).then_some(Self(handle))
    }

    fn memory(&self) -> Option<PROCESS_MEMORY_COUNTERS_EX2> {
        let mut counters = PROCESS_MEMORY_COUNTERS_EX2::default();
        let size = size_of_val(&counters) as u32;
        // SAFETY: the handle is open, and `size` says which of the structures
        // the pointer leads to.
        let ok = unsafe { GetProcessMemoryInfo(self.0, (&raw mut counters).cast(), size) };
        (ok != 0).then_some(counters)
    }

    /// User plus kernel time.
    fn cpu_ms(&self) -> Option<u64> {
        let mut times = [FILETIME::default(); 4];
        let [created, exited, kernel, user] = &mut times;
        // SAFETY: the handle is open and the four structures outlive the call.
        let ok = unsafe { GetProcessTimes(self.0, created, exited, kernel, user) };
        let ticks =
            |time: FILETIME| (u64::from(time.dwHighDateTime) << 32) | u64::from(time.dwLowDateTime);
        // In steps of 100 ns.
        (ok != 0).then(|| (ticks(times[2]) + ticks(times[3])) / 10_000)
    }
}

impl Drop for Process {
    fn drop(&mut self) {
        // SAFETY: opened by `open` and closed only here.
        unsafe { CloseHandle(self.0) };
    }
}

/// Video memory plus the system memory the GPU uses, over all adapters.
fn gpu_kb(pid: u32) -> u64 {
    thread_local! {
        // Opening the query is the slow part, so it is kept for the whole run.
        static COUNTERS: Option<GpuCounters> = GpuCounters::open();
    }
    COUNTERS.with(|counters| counters.as_ref().map_or(0, |counters| counters.kb(pid)))
}

struct GpuCounters {
    query: PDH_HQUERY,
    dedicated: PDH_HCOUNTER,
    shared: PDH_HCOUNTER,
}

impl GpuCounters {
    fn open() -> Option<Self> {
        let mut counters = Self {
            query: null_mut(),
            dedicated: null_mut(),
            shared: null_mut(),
        };
        // SAFETY: the query is written before the counters are added to it, and
        // the paths are null-terminated. It lives until this program ends.
        unsafe {
            if PdhOpenQueryW(null(), 0, &mut counters.query) != 0 {
                return None;
            }
            for (path, counter) in [
                (
                    r"\GPU Process Memory(*)\Dedicated Usage",
                    &mut counters.dedicated,
                ),
                (r"\GPU Process Memory(*)\Shared Usage", &mut counters.shared),
            ] {
                let path: Vec<u16> = path.encode_utf16().chain([0]).collect();
                if PdhAddEnglishCounterW(counters.query, path.as_ptr(), 0, counter) != 0 {
                    return None;
                }
            }
        }
        Some(counters)
    }

    fn kb(&self, pid: u32) -> u64 {
        // SAFETY: the query was opened by `open`.
        if unsafe { PdhCollectQueryData(self.query) } != 0 {
            return 0;
        }
        (sum_of(self.dedicated, pid) + sum_of(self.shared, pid)) / 1024
    }
}

/// The counter summed over the instances that belong to `pid`. They are named
/// `pid_<pid>_luid_<adapter>_phys_<n>`.
fn sum_of(counter: PDH_HCOUNTER, pid: u32) -> u64 {
    let (mut bytes, mut count) = (0, 0);
    // SAFETY: with no buffer this only asks for the size.
    let status = unsafe {
        PdhGetFormattedCounterArrayW(counter, PDH_FMT_LARGE, &mut bytes, &mut count, null_mut())
    };
    if status != PDH_MORE_DATA {
        return 0;
    }
    // The names follow the items in the same buffer, so it is sized in bytes
    // and aligned for the items.
    let items = (bytes as usize).div_ceil(size_of::<PDH_FMT_COUNTERVALUE_ITEM_W>());
    let mut buffer = vec![PDH_FMT_COUNTERVALUE_ITEM_W::default(); items];
    // SAFETY: the buffer holds at least `bytes` bytes.
    let status = unsafe {
        PdhGetFormattedCounterArrayW(
            counter,
            PDH_FMT_LARGE,
            &mut bytes,
            &mut count,
            buffer.as_mut_ptr(),
        )
    };
    if status != 0 {
        return 0;
    }
    buffer
        .iter()
        .take(count as usize)
        .filter(|item| belongs_to(&name_of(item.szName), pid))
        // SAFETY: the values were asked for in the large format.
        .map(|item| unsafe { item.FmtValue.Anonymous.largeValue }.max(0) as u64)
        .sum()
}

fn name_of(name: *const u16) -> String {
    // SAFETY: PDH ends every name in its buffer with a null.
    unsafe {
        let len = (0..).take_while(|&at| *name.add(at) != 0).count();
        String::from_utf16_lossy(std::slice::from_raw_parts(name, len))
    }
}

fn belongs_to(instance: &str, pid: u32) -> bool {
    instance
        .strip_prefix("pid_")
        .and_then(|rest| rest.split('_').next())
        .is_some_and(|owner| owner.parse() == Ok(pid))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_this_process() {
        let sample = take(std::process::id()).expect("this process can be read");
        assert!(sample.rss_kb > 1024, "{sample:?}");
        assert!(
            sample.anon_kb > 0 && sample.anon_kb <= sample.rss_kb,
            "{sample:?}"
        );
        assert_eq!(take(0), None);
    }

    #[test]
    fn a_counter_instance_belongs_to_one_process() {
        let instance = "pid_1234_luid_0x00000000_0x01DF5514_phys_0";
        assert!(belongs_to(instance, 1234));
        assert!(!belongs_to(instance, 123));
        assert!(!belongs_to("_Total", 0));
    }
}
