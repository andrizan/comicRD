//! Which GPU and graphics API the window ended up on.

use gpui_kit::Window;

/// Logs the GPU, and warns when it is not driven through the system's native
/// API.
///
/// GPUI Fast draws with Vulkan on Linux, Direct3D 11 on Windows and Metal on
/// macOS. Only on Linux does it have something to fall back to: without a
/// Vulkan driver it uses OpenGL, so that the window can show at all.
pub fn report(window: &Window) {
    let Some(gpu) = window.gpu_specs() else {
        return;
    };
    log::info!(
        "graphics: {} ({} {})",
        gpu.device_name,
        gpu.driver_name,
        gpu.driver_info
    );
    if gpu.is_software_emulated {
        log::warn!("no usable GPU was found; drawing on the CPU will be slow");
    } else if fell_back_to_opengl(cfg!(target_os = "linux"), &gpu.driver_name) {
        log::warn!("no Vulkan driver was found; drawing through OpenGL instead");
    }
}

/// wgpu names the driver of every Vulkan adapter and of no OpenGL one.
fn fell_back_to_opengl(on_linux: bool, driver_name: &str) -> bool {
    on_linux && driver_name.is_empty()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_linux_adapter_without_a_driver_name_is_opengl() {
        assert!(fell_back_to_opengl(true, ""));
        assert!(!fell_back_to_opengl(true, "radv"));
        // The other systems have no fallback and need not name a driver.
        assert!(!fell_back_to_opengl(false, ""));
    }
}
