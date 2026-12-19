//! OS-facing engine modules: process watching, PE inspection, the native
//! memory engine and the global-hotkey/keystroke bridge.

pub mod hotkeys;
#[cfg(windows)]
pub mod memory;
pub mod pe;
pub mod process;
