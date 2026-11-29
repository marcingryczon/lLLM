// Prevents an extra console from popping up on Windows debug builds.
#![windows_subsystem = "windows"]

fn main() {
    llm_lib::run()
}
