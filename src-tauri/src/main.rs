#![cfg_attr(not(debug_assertions),windows_subsystem="windows")]
fn main() {
    let args: Vec<String> = std::env::args().collect();
    if offgrid_launcher_lib::run_zerotier_helper_mode(&args) {
        return;
    }
    offgrid_launcher_lib::run()
}
