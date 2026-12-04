//! A stand-in for another program (python, mise, git, fzf) in tests. Copy it under the name
//! it should play and point `WSFAKE_DIR` at a scratch directory. It then:
//!
//! - appends one line per call to `<name>.calls`: its arguments, tab-separated, then for each
//!   variable named in `WSFAKE_RECORD_ENV` (comma-separated) `\tNAME=value`;
//! - prints `<name>.stdout` if that file exists;
//! - exits with the number in `<name>.exit`, or 0.
//!
//! `<name>` is its own file name without an extension.

use std::io::Write;
use std::path::PathBuf;
use std::process::ExitCode;

fn main() -> ExitCode {
    let mut args = std::env::args();
    let me = PathBuf::from(args.next().unwrap_or_default());
    let name = me
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let Some(dir) = std::env::var_os("WSFAKE_DIR").map(PathBuf::from) else {
        eprintln!("{name} (stand-in): WSFAKE_DIR is not set");
        return ExitCode::from(99);
    };

    let mut line = args.collect::<Vec<_>>().join("\t");
    if let Ok(names) = std::env::var("WSFAKE_RECORD_ENV") {
        for var in names.split(',').filter(|v| !v.is_empty()) {
            let value = std::env::var(var).unwrap_or_default();
            line.push_str(&format!("\t{var}={value}"));
        }
    }
    line.push('\n');
    let calls = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(dir.join(format!("{name}.calls")));
    if let Ok(mut calls) = calls {
        let _ = calls.write_all(line.as_bytes());
    }

    if let Ok(out) = std::fs::read(dir.join(format!("{name}.stdout"))) {
        let _ = std::io::stdout().write_all(&out);
    }
    let code = std::fs::read_to_string(dir.join(format!("{name}.exit")))
        .ok()
        .and_then(|c| c.trim().parse::<u8>().ok())
        .unwrap_or(0);
    ExitCode::from(code)
}
