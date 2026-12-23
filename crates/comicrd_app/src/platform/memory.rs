//! How freed memory goes back to the system.

/// Has page-sized buffers returned to the system as soon as they are freed.
///
/// glibc raises the size from which it does that every time a large buffer is
/// freed, so after a few decoded pages it keeps all of them in its arenas.
/// Setting the size once turns that off; scrolling kept about 170 MB more
/// resident without it. Other systems' allocators need no such hint.
pub fn return_large_buffers_to_system() {
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    // SAFETY: mallopt only sets a malloc parameter and may be called any time.
    unsafe {
        libc::mallopt(libc::M_MMAP_THRESHOLD, 128 * 1024);
    }
}
