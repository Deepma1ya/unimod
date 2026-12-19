// Binary entry — delegates to the library's `run()`.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    unimod_lib::run();
}
