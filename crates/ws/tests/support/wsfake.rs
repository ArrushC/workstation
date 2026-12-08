//! A stand-in for another program (python, mise, git, fzf) in tests. Copy it under the name
//! it should play and point `WSFAKE_DIR` at a scratch directory. It then:
//!
//! - appends one line per call to `<name>.calls`: its arguments, tab-separated, then for each
//!   variable named in `WSFAKE_RECORD_ENV` (comma-separated) `\tNAME=value`;
//! - prints `<name>.stdout` if that file exists;
//! - exits with the number in `<name>.exit` (any 32-bit status), or 0;
//! - or, when `<name>.rules` exists, answers by what it was asked: each line is
//!   `text<TAB>file<TAB>exit`, and the first whose text is in the space-joined arguments
//!   decides the file printed (relative to `WSFAKE_DIR`; empty for none) and the exit status.
//!   Two more fields may follow: a file whose content goes to stderr, and milliseconds to
//!   wait before answering (a program that is slow, or that does not answer in time).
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

    if let Ok(rules) = std::fs::read_to_string(dir.join(format!("{name}.rules"))) {
        let asked = std::env::args().skip(1).collect::<Vec<_>>().join(" ");
        for rule in rules.lines() {
            let mut fields = rule.split('\t');
            let (Some(text), Some(file), Some(exit)) =
                (fields.next(), fields.next(), fields.next())
            else {
                continue;
            };
            if asked.contains(text) {
                let stderr = fields.next().unwrap_or("");
                if let Some(wait) = fields.next().and_then(|ms| ms.trim().parse::<u64>().ok()) {
                    std::thread::sleep(std::time::Duration::from_millis(wait));
                }
                if !stderr.is_empty()
                    && let Ok(err) = std::fs::read(dir.join(stderr))
                {
                    let _ = std::io::stderr().write_all(&err);
                }
                if !file.is_empty()
                    && let Ok(out) = std::fs::read(dir.join(file))
                {
                    let _ = std::io::stdout().write_all(&out);
                }
                return ExitCode::from(exit.trim().parse::<u8>().unwrap_or(0));
            }
        }
    }

    if let Ok(out) = std::fs::read(dir.join(format!("{name}.stdout"))) {
        let _ = std::io::stdout().write_all(&out);
    }
    // A whole 32-bit status, for the ones Windows gives a program that was killed
    // (`-1073741510`); a small one goes out the ordinary way.
    let code = std::fs::read_to_string(dir.join(format!("{name}.exit")))
        .ok()
        .and_then(|c| c.trim().parse::<i32>().ok())
        .unwrap_or(0);
    match u8::try_from(code) {
        Ok(code) => ExitCode::from(code),
        Err(_) => std::process::exit(code),
    }
}
