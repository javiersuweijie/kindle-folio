#![cfg(target_os = "linux")]
// Compile only for the Linux mock Kindle. All operating paths are local,
// and process signals can reach only the fixture executables in ./bin.
#[path = "../kindle/supervisor.rs"]
mod supervisor;
fn main() {
    let rc = match std::env::args().nth(1).as_deref() {
        Some("--supervise") => supervisor::run(),
        Some("--recover-ui") => supervisor::emergency(),
        _ => 2,
    };
    std::process::exit(rc)
}
