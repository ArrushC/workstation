use std::process::ExitCode;

fn main() -> ExitCode {
    ws::cli::main(std::env::args_os().skip(1).collect())
}
