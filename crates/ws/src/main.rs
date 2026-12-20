use std::process::ExitCode;

fn main() -> ExitCode {
    // Legacy sanitisation, before anything else runs (`core::process::LEGACY_HAND_OFF_ENV`):
    // this program reads none of these, and no program it starts, now or after any later
    // change, inherits a stale one from a shell still running `ws.py`.
    for name in ws::core::process::LEGACY_HAND_OFF_ENV {
        // SAFETY: the first thing `main` does, while this process has one thread and has
        // started nothing: no other thread can be reading or writing the environment.
        unsafe { std::env::remove_var(name) };
    }
    ws::cli::main(std::env::args_os().skip(1).collect())
}
