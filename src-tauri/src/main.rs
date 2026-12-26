// Prevents additional console window on Windows in release, DO NOT REMOVE!!
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    // Before anything that starts a thread.
    #[cfg(target_os = "linux")]
    sonante_lib::keep_open();
    sonante_lib::initialize_process_diagnostics();
    sonante_lib::run()
}
