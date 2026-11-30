// Prevents an extra console from popping up on Windows debug builds.
#![windows_subsystem = "windows"]
// The binary is named after the app (lLLM.exe), not in snake case.
#![allow(non_snake_case)]

fn main() {
    lllm_lib::run()
}
