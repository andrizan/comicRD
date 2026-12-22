//! Process-wide allocator tuning for the desktop app.

/// Pins glibc's mmap threshold at its 128 KiB default, so page-sized buffers
/// (a decoded strip is 30-130 MB) always go back to the system when freed.
///
/// Left alone, glibc raises the threshold to the size of every mapped block it
/// frees (up to 32 MB). After the first pages, decode buffers then come from
/// the per-thread heaps instead, and stay there: with one bridge thread per
/// core, reading four chapters kept 1.1 GB resident with 2 MB in use.
/// `malloc_trim` does not help, it leaves the top of those heaps alone.
#[cfg(all(target_os = "linux", target_env = "gnu"))]
pub(crate) fn return_large_buffers_to_system() {
    const MMAP_THRESHOLD: libc::c_int = 128 * 1024;
    // SAFETY: mallopt only sets a malloc parameter and may be called any time.
    unsafe {
        libc::mallopt(libc::M_MMAP_THRESHOLD, MMAP_THRESHOLD);
    }
}

#[cfg(not(all(target_os = "linux", target_env = "gnu")))]
pub(crate) fn return_large_buffers_to_system() {}

#[cfg(all(test, target_os = "linux", target_env = "gnu"))]
mod tests {
    use super::return_large_buffers_to_system;

    const MB: usize = 1024 * 1024;

    fn mapped_bytes() -> usize {
        // SAFETY: mallinfo2 only reads malloc statistics.
        unsafe { libc::mallinfo2().hblkhd }
    }

    #[test]
    fn large_buffers_stay_mapped_after_one_is_freed() {
        return_large_buffers_to_system();
        // Freeing this one is what raises an unpinned threshold to 16 MB.
        drop(std::hint::black_box(vec![1u8; 16 * MB]));

        let before = mapped_bytes();
        let buffer = std::hint::black_box(vec![1u8; 8 * MB]);
        assert!(mapped_bytes() >= before + 8 * MB);
        drop(buffer);
        assert_eq!(mapped_bytes(), before);
    }
}
