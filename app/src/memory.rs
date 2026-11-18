//! Keeps the process footprint small on macOS.
//!
//! The system allocator holds on to memory freed after rendering (the viewport-sized frames
//! come and go) and counts it against the app. `MallocSpaceEfficient=1` makes it hand freed
//! memory back promptly, but it is only read at launch.

use std::os::unix::process::CommandExt;

const SPACE_EFFICIENT: &str = "MallocSpaceEfficient";

/// Restarts the process with `MallocSpaceEfficient=1` if it isn't set. Must run first thing
/// in `main`. The app bundle's `LSEnvironment` sets it, so launching from Finder or the Dock
/// needs no restart; launching the binary directly (`cargo run`) restarts once, in ~5 ms.
pub fn relaunch() {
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
