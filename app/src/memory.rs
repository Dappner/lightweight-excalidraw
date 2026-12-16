//! Keeps the process footprint small.
//!
//! Rendering allocates large buffers that come and go: a frame the size of the viewport on its
//! way to the GPU, an image decoded at full size before it is reduced to the size it is drawn at.
//! The system allocators hold on to such memory after it is freed and it keeps counting against
//! the app, so they are told to give it back:
//!
//! - macOS: `MallocSpaceEfficient=1` makes the allocator hand freed memory back promptly. It is
//!   only read at launch ([`relaunch`]).
//! - Linux (glibc): large blocks always get a mapping of their own, which goes back to the system
//!   the moment it is freed ([`setup`]), and what is left free at the top of the heap is trimmed
//!   whenever the canvas comes to rest ([`rest`]).

/// Embedded images that are not on the canvas keep their decoded pixels up to this many bytes
/// (the most recently shown first), so going back to them costs nothing. Beyond it they are
/// decoded again when they come back into view.
const IDLE_IMAGE_BUDGET: usize = 32 << 20;

/// Called by the render worker when no frame has been asked for in a while: the view is at rest.
pub fn rest(low_memory: bool) {
    excalidraw_render::image_cache::trim(if low_memory { 0 } else { IDLE_IMAGE_BUDGET });
    release_free_memory();
}

#[cfg(all(target_os = "linux", target_env = "gnu"))]
mod glibc {
    use std::ffi::{c_int, c_ulong};

    pub const M_MMAP_THRESHOLD: c_int = -3;

    unsafe extern "C" {
        pub fn mallopt(param: c_int, value: c_int) -> c_int;
        pub fn malloc_trim(pad: c_ulong) -> c_int;
    }
}

/// Blocks this large get their own mapping. glibc starts there too (128 KiB) but raises the bar
/// each time such a block is freed, up to 32 MiB: after the first frame, frames would come from
/// the heap and stay there. Setting it pins it.
#[cfg(all(target_os = "linux", target_env = "gnu"))]
const MMAP_THRESHOLD: std::ffi::c_int = 256 << 10;

/// Sets the allocator up. Must run first thing in `main`, before any thread starts.
pub fn setup() {
    #[cfg(target_os = "macos")]
    relaunch();
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    // SAFETY: `mallopt` only sets a tuning parameter of the allocator; no other thread runs yet.
    unsafe {
        glibc::mallopt(glibc::M_MMAP_THRESHOLD, MMAP_THRESHOLD);
    }
}

/// Hands memory that was freed but is still held by the allocator back to the system.
pub fn release_free_memory() {
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    // SAFETY: `malloc_trim` is thread-safe; it returns free pages to the system and moves nothing.
    unsafe {
        glibc::malloc_trim(0);
    }
}

#[cfg(target_os = "macos")]
const SPACE_EFFICIENT: &str = "MallocSpaceEfficient";

/// Restarts the process with `MallocSpaceEfficient=1` if it isn't set. The app bundle's
/// `LSEnvironment` sets it, so launching from Finder or the Dock needs no restart; launching the
/// binary directly (`cargo run`) restarts once, in ~5 ms.
#[cfg(target_os = "macos")]
fn relaunch() {
    use std::os::unix::process::CommandExt;
    if std::env::var_os(SPACE_EFFICIENT).is_some_and(|v| v == "1") {
        return;
    }
    let Ok(exe) = std::env::current_exe() else { return };
    let mut args = std::env::args_os();
    let mut command = std::process::Command::new(exe);
    if let Some(arg0) = args.next() {
        command.arg0(arg0);
    }
    // `exec` only returns on failure, in which case the app runs on as it is.
    let _ = command.env(SPACE_EFFICIENT, "1").args(args).exec();
}
