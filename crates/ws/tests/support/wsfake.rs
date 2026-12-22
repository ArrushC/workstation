//! A stand-in for another program (python, mise, git, fzf) in tests. Copy it under the name
//! it should play and point `WSFAKE_DIR` at a scratch directory. It then:
//!
//! - appends one line per call to `<name>.calls`: its arguments, tab-separated, then for each
//!   variable named in `WSFAKE_RECORD_ENV` (comma-separated) `\tNAME=value`;
//!   and with `WSFAKE_RECORD_CWD` set, `\tcwd=<the directory it was started in>`; for each
//!   variable named in `WSFAKE_RECORD_PRESENCE`, `\tNAME=<set>`, `<empty>` or `<unset>`, and
//!   never its value (a credential's presence is recorded, not the credential). With
//!   `WSFAKE_ESCAPE` set, a backslash, tab, line feed or carriage return inside an
//!   argument, a value or the directory is written `\\`, `\t`, `\n` or `\r`, so that where
//!   one argument ends is never in doubt (without it they are written as they are, as the
//!   records made before stage 2.6a were);
//! - prints `<name>.stdout` if that file exists;
//! - exits with the number in `<name>.exit` (any 32-bit status), or 0;
//! - or, when `<name>.rules` exists, answers by what it was asked: each line is
//!   `text<TAB>file<TAB>exit`, and the first whose text is in the space-joined arguments
//!   decides the file printed (relative to `WSFAKE_DIR`; empty for none) and the exit status.
//!   Two more fields may follow: a file whose content goes to stderr, and milliseconds to
//!   wait before answering (a program that is slow, or that does not answer in time).
//!
//! Before it answers, when `<name>.tree` exists and it was given `--target <directory>` inside
//! its own world (the directory above `WSFAKE_DIR`; anywhere else it makes nothing and says
//! so): the directory is made, with any parent it lacks (as restic 0.20's `restore` does, by
//! its source), and each line `path<TAB>file|dir<TAB>mode` (octal) is made under it, or
//! `path<TAB>hardlink<TAB>other` a hard link to `other` (a path under the world), the modes
//! set last, deepest first, so that a read-only directory can still be filled (on Windows a
//! mode without the owner's write bit makes a file read-only, and directories are left as
//! they are). That is a restore that leaves read-only files behind. What it made is
//! appended to `<name>.made`, a line each (`path<TAB>kind<TAB>mode`), so a test can show it
//! was there even when it is gone afterwards.
//!
//! Before it answers, when `<name>.build` exists: what a program that builds a directory (uv,
//! npm) leaves. Each line is `text<TAB>path<TAB>file|exe|link<TAB>source[<TAB>late]`, and is
//! for a call whose space-joined arguments hold `text`. `path` is made under the directory
//! given with `--project`, or else the one it was started in: a `file` with the content of
//! `source` (in `WSFAKE_DIR`), an `exe` that is this stand-in again under that name, or
//! (Unix) a `link` to `source`, a path under the world. `late`: only after the hold (below),
//! so never for a call that a rule answers. Nothing is written over, and nothing is made
//! outside its own world (the directory above `WSFAKE_DIR`), links followed: a call with one
//! line that would makes none of its lines, says so and exits 97.
//!
//! With `WSFAKE_RECORD_SELF` set, a call's line ends in `\tself=<the path it was started
//! by>`: two stand-ins of one name are told apart. With `WSFAKE_RECORD_ALL` set, each call
//! also appends to `<name>.seen` its whole environment, sorted and escaped, and the names
//! under the directory it would build in, as they are then. That is refused (exit 97), and
//! nothing is written down, in a world whose programs inherit this machine's environment
//! (`shared::FROM_NOTHING`) and where that directory is not inside its own world.
//!
//! After its rules (a call one of them answers is answered at once, never kept waiting) and
//! before anything else it answers, on Windows, when `<name>.deaf` exists: it ignores Ctrl-C (a console's
//! interrupt), makes the file `ready` beside `WSFAKE_DIR`'s world (`work/ready`) and waits
//! for `work/stop`, or for as many seconds as `<name>.deaf` holds (30 when it holds none);
//! it then writes `<name>.ended` (`released`, or `at its own limit`) and goes on to answer.
//! A stand-in that is killed while it waits never writes `<name>.ended`. (Linux tests use
//! the test's own workload for this.)
//!
//! Then, on Windows, when `<name>.on-break` exists: Ctrl-Break and Ctrl-C are this program's
//! to answer, and it answers them by tidying up (half a second, then the file
//! `work/cleaned`, beside `WSFAKE_DIR`) and exiting with the number `<name>.on-break` holds.
//! And then, on any system, when `<name>.hold` exists: it writes its own process id to
//! `work/<name>.ready` (whole, by a rename) and waits for `work/stop`, or for as many seconds
//! as `<name>.hold` holds (60 when it holds none); it then writes `<name>.ended` (`released`,
//! or `at its own limit`) and goes on to answer. Ended while it waits, it writes no
//! `<name>.ended`. (A child of `ws` that a test interrupts, kills `ws` under, or leaves
//! running: `tests/hand_over_windows.rs`.)
//!
//! Before it answers, when `<name>.spawn` exists: each line is a program and its arguments,
//! tab-separated, started with no stream of this one's and not waited for (a program that
//! leaves something running on purpose).
//!
//! Before it answers, when `<name>.copy` exists: each line is `VARIABLE<TAB>file`, and the
//! file (in `WSFAKE_DIR`) is copied to the path that variable holds, when it is set. That is
//! a program that writes a report where it was told to (`WS_HEALTH_ROWS`).
//!
//! And when `<name>.export` exists: each line is `flag<TAB>file`, and the file is copied to
//! the path that follows `flag` among the arguments. That is a program told on its command
//! line where to write a report (hyperfine's `--export-json <path>`).
//!
//! As `mise exec` (after its rules, and only for a call holding `--`), when `<name>.exec-env`
//! exists: the program after the first `--` is run with the words that follow it, its
//! environment this one's changed as the file says, a line each (`set<TAB>NAME<TAB>VALUE`,
//! `unset<TAB>NAME`, `prepend-path<TAB>DIR`), and its status is this one's: a stand-in for
//! the environment mise's configuration sets over what it inherits.
//!
//! As a picker (fzf), when `<name>.pick` exists: it reads the rows on its standard input
//! and answers as the line of `.pick` for this call says (the first line for the first
//! call, and so on; past the end it is cancelled):
//!
//! - `!cancel`: exit 130, as Esc does;
//! - `!none`: exit 1, as when nothing matches;
//! - `!print:<text>`: print that text (`\t` for a tab, `\n` for a line break) whatever the
//!   rows were, as a picker that has been tampered with, or given other options, might;
//! - `!key:<key>:<text>`: as `<text>` below, with the name of the key that ended the
//!   picker printed on the line before the row (empty for Enter), as fzf does when it is
//!   given `--expect`;
//! - anything else: the first row whose shown part (after the first tab) contains that
//!   text is printed whole; none is exit 1.
//!
//! The shown part of every row is appended to `<name>.offered`. When `<name>.between`
//! exists, the steps it lists are then made to the world before the answer (`between`).
//!
//! Any stand-in, when `<name>.between-at` holds `text<TAB>n`: the steps of `<name>.between`
//! are made at the n-th call whose arguments hold `text`, before it is answered (herdr-core's
//! `ls --json` that an open asks after a pick's first look, say). When it was given
//! `--preview <command>`, the command is run for the chosen row as fzf runs it (through
//! the shell, the row's first field added) and what it prints is appended to
//! `<name>.preview`.
//!
//! `<name>` is its own file name without an extension.
//!
//! Named `wsconsole` (Windows), it is something else: the controlled helper of a test that
//! interrupts a program in a console of the test's own (`wsconsole <ready-file> <seconds>
//! -- <program> <args…>`). Started by the test in a new console without a window, it
//! starts the program in that console with Ctrl-C processed as a console processes it (a
//! process started from a CI runner can have Ctrl-C ignored, which its children inherit:
//! it is turned back on before the program is started), then makes itself ignore Ctrl-C
//! (after the start, so the program does not inherit that), waits for the ready file, sends Ctrl-C to its
//! console (every process in it, and nothing outside it: the test's own console is
//! another), and ends with the program's status; a program still running after `seconds`
//! is ended through the handle it was started with, and the status is 99.

use std::io::Write;
use std::path::PathBuf;
use std::process::ExitCode;

#[path = "shared.rs"]
mod shared;
use shared::{FROM_NOTHING, inside};

fn main() -> ExitCode {
    let mut args = std::env::args();
    let me = PathBuf::from(args.next().unwrap_or_default());
    let name = me
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    if name == "wsconsole" {
        return console(args.collect());
    }
    let Some(dir) = std::env::var_os("WSFAKE_DIR").map(PathBuf::from) else {
        eprintln!("{name} (stand-in): WSFAKE_DIR is not set");
        return ExitCode::from(99);
    };

    let record_all = std::env::var_os("WSFAKE_RECORD_ALL").is_some();
    if record_all && !dir.with_file_name(FROM_NOTHING).exists() {
        eprintln!("{name} (stand-in): this environment is a machine's, and is not written down");
        return ExitCode::from(97);
    }
    // Before anything is listed or written down, and whether or not there is a line to build:
    // what lies in a directory outside is the machine's too.
    let place = place();
    if record_all && !dir.parent().is_some_and(|world| inside(world, &place)) {
        eprintln!("{name} (stand-in): where it would build is not inside this world: not listed");
        return ExitCode::from(97);
    }

    let escape = std::env::var_os("WSFAKE_ESCAPE").is_some();
    let shown = |text: &str| -> String {
        if !escape {
            return text.to_string();
        }
        text.replace('\\', "\\\\")
            .replace('\t', "\\t")
            .replace('\n', "\\n")
            .replace('\r', "\\r")
    };
    let mut line = args.map(|arg| shown(&arg)).collect::<Vec<_>>().join("\t");
    if let Ok(names) = std::env::var("WSFAKE_RECORD_ENV") {
        for var in names.split(',').filter(|v| !v.is_empty()) {
            let value = std::env::var(var).unwrap_or_default();
            line.push_str(&format!("\t{var}={}", shown(&value)));
        }
    }
    if let Ok(names) = std::env::var("WSFAKE_RECORD_PRESENCE") {
        for var in names.split(',').filter(|v| !v.is_empty()) {
            let presence = match std::env::var_os(var) {
                None => "<unset>",
                Some(value) if value.is_empty() => "<empty>",
                Some(_) => "<set>",
            };
            line.push_str(&format!("\t{var}={presence}"));
        }
    }
    if std::env::var_os("WSFAKE_RECORD_CWD").is_some() {
        let here = std::env::current_dir().unwrap_or_default();
        line.push_str(&format!("\tcwd={}", shown(&here.display().to_string())));
    }
    if std::env::var_os("WSFAKE_RECORD_SELF").is_some() {
        line.push_str(&format!("\tself={}", shown(&me.display().to_string())));
    }
    line.push('\n');
    let record = dir.join(format!("{name}.calls"));
    // Which call this is: the picker's answers are one per call, in order.
    let nth = std::fs::read_to_string(&record).map_or(0, |calls| calls.lines().count());
    let calls = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&record);
    if let Ok(mut calls) = calls {
        let _ = calls.write_all(line.as_bytes());
    }

    if record_all {
        append(dir.join(format!("{name}.seen")), &given(nth, &place));
    }

    let builds = std::fs::read_to_string(dir.join(format!("{name}.build"))).unwrap_or_default();
    if let Err(why) = build(&dir, &builds, false) {
        eprintln!("{name} (stand-in): {why}: nothing made");
        return ExitCode::from(97);
    }

    if let Ok(tree) = std::fs::read_to_string(dir.join(format!("{name}.tree"))) {
        let given: Vec<String> = std::env::args().collect();
        if let Some(at) = given.iter().position(|arg| arg == "--target")
            && let Some(target) = given.get(at + 1)
        {
            let world = dir
                .parent()
                .map(std::path::Path::to_path_buf)
                .unwrap_or_default();
            let made = if inside(&world, std::path::Path::new(target)) {
                make_tree(&world, std::path::Path::new(target), &tree)
            } else {
                format!("{target}\t(outside this world: nothing made)\n")
            };
            append(dir.join(format!("{name}.made")), &made);
        }
    }

    if let Ok(spawns) = std::fs::read_to_string(dir.join(format!("{name}.spawn"))) {
        for line in spawns.lines() {
            let mut words = line.split('\t');
            if let Some(program) = words.next() {
                let _ = std::process::Command::new(program)
                    .args(words)
                    .stdin(std::process::Stdio::null())
                    .stdout(std::process::Stdio::null())
                    .stderr(std::process::Stdio::null())
                    .spawn();
            }
        }
    }

    if let Ok(copies) = std::fs::read_to_string(dir.join(format!("{name}.copy"))) {
        for copy in copies.lines() {
            if let Some((variable, file)) = copy.split_once('\t')
                && let Some(to) = std::env::var_os(variable)
            {
                let _ = std::fs::copy(dir.join(file), to);
            }
        }
    }

    if let Ok(exports) = std::fs::read_to_string(dir.join(format!("{name}.export"))) {
        let given: Vec<String> = std::env::args().collect();
        for export in exports.lines() {
            if let Some((flag, file)) = export.split_once('\t')
                && let Some(at) = given.iter().position(|arg| arg == flag)
                && let Some(to) = given.get(at + 1)
            {
                let _ = std::fs::copy(dir.join(file), to);
            }
        }
    }

    // `<name>.between-at` (`text<TAB>n`): the steps of `<name>.between` made at the n-th
    // call whose arguments hold `text`, before it is answered (a picker's are made by
    // `pick`, after it reads its rows).
    if let Ok(at) = std::fs::read_to_string(dir.join(format!("{name}.between-at")))
        && let Some((text, nth)) = at.trim_end().split_once('\t')
        && std::env::args()
            .skip(1)
            .collect::<Vec<_>>()
            .join(" ")
            .contains(text)
    {
        let counted = dir.join(format!("{name}.between-count"));
        let count = std::fs::read_to_string(&counted)
            .ok()
            .and_then(|count| count.trim().parse::<u32>().ok())
            .unwrap_or(0)
            + 1;
        let _ = std::fs::write(&counted, count.to_string());
        if nth.parse::<u32>() == Ok(count)
            && let Ok(steps) = std::fs::read_to_string(dir.join(format!("{name}.between")))
            && let Err(why) = between(&dir, &steps)
        {
            eprintln!("{name} (stand-in): {why}");
            return ExitCode::from(99);
        }
    }

    if let Ok(picks) = std::fs::read_to_string(dir.join(format!("{name}.pick"))) {
        return pick(
            &dir,
            &name,
            picks.lines().nth(nth).unwrap_or("!cancel"),
            nth,
        );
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

    // (After the rules: a question they answer, such as where the pinned restic is, is
    // answered at once, and only what follows waits.)
    #[cfg(windows)]
    if dir.join(format!("{name}.deaf")).exists() {
        deaf(&dir, &name);
    }
    #[cfg(windows)]
    if let Ok(code) = std::fs::read_to_string(dir.join(format!("{name}.on-break"))) {
        on_break(&dir, code.trim().parse().unwrap_or(1));
    }
    if dir.join(format!("{name}.hold")).exists() {
        hold(&dir, &name);
    }
    if let Err(why) = build(&dir, &builds, true) {
        eprintln!("{name} (stand-in): {why}: nothing made");
        return ExitCode::from(97);
    }

    // As `mise exec` does: when `<name>.exec-env` exists, the program after the first `--`
    // is run with the words that follow it, in this process's environment changed as that
    // file says, a line each: `set<TAB>NAME<TAB>VALUE`, `unset<TAB>NAME`,
    // `prepend-path<TAB>DIR`; its status is this one's. (A stand-in for the environment
    // mise's configuration sets over what it inherits.)
    if let Ok(changes) = std::fs::read_to_string(dir.join(format!("{name}.exec-env"))) {
        let given: Vec<String> = std::env::args().skip(1).collect();
        if let Some(at) = given.iter().position(|arg| arg == "--")
            && at + 1 < given.len()
        {
            let mut command = std::process::Command::new(&given[at + 1]);
            command.args(&given[at + 2..]);
            let mut path: Vec<PathBuf> =
                std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()).collect();
            for change in changes.lines() {
                match change.split('\t').collect::<Vec<_>>().as_slice() {
                    ["set", var, value] => {
                        command.env(var, value);
                    }
                    ["unset", var] => {
                        command.env_remove(var);
                    }
                    ["prepend-path", first] => {
                        path.insert(0, PathBuf::from(first));
                        command.env("PATH", std::env::join_paths(&path).unwrap_or_default());
                    }
                    _ => {}
                }
            }
            let code = match command.status() {
                Ok(status) => {
                    #[cfg(unix)]
                    let signalled = {
                        use std::os::unix::process::ExitStatusExt;
                        status.signal().map(|signal| 128 + signal)
                    };
                    #[cfg(not(unix))]
                    let signalled: Option<i32> = None;
                    status.code().or(signalled).unwrap_or(1)
                }
                Err(error) => {
                    eprintln!("{name} (stand-in): {error}");
                    127
                }
            };
            return match u8::try_from(code) {
                Ok(code) => ExitCode::from(code),
                Err(_) => std::process::exit(code),
            };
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

/// The directory a call builds in: its `--project`, or the one it was started in.
fn place() -> PathBuf {
    let here = std::env::current_dir().unwrap_or_default();
    let given: Vec<_> = std::env::args_os().collect();
    match given.iter().position(|arg| arg == "--project") {
        Some(at) => here.join(given.get(at + 1).cloned().unwrap_or_default()),
        None => here,
    }
}

/// What this call was given: its whole environment, and the names in `place`, where it would
/// build (which the caller has found to be inside this world).
fn given(nth: usize, place: &std::path::Path) -> String {
    let one_line = |text: std::borrow::Cow<str>| {
        text.replace('\\', "\\\\")
            .replace('\t', "\\t")
            .replace('\n', "\\n")
            .replace('\r', "\\r")
    };
    let mut lines: Vec<String> = std::env::vars_os()
        .map(|(name, value)| {
            let (name, value) = (name.to_string_lossy(), value.to_string_lossy());
            format!("{}={}\n", one_line(name), one_line(value))
        })
        .collect();
    lines.sort_unstable();
    let mut names = Vec::new();
    list(place, "", &mut names);
    names.sort_unstable();
    format!(
        "-- call {}\n{}-- in {}\n{}",
        nth + 1,
        lines.concat(),
        place.display().to_string().replace('\\', "/"),
        names.concat()
    )
}

/// The names under `dir`, a line each from `under` on, a directory's ending in `/`; no link
/// is followed.
fn list(dir: &std::path::Path, under: &str, into: &mut Vec<String>) {
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let name = format!("{under}{}", entry.file_name().to_string_lossy());
        if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
            into.push(format!("{name}/\n"));
            list(&entry.path(), &format!("{name}/"), into);
        } else {
            into.push(format!("{name}\n"));
        }
    }
}

/// Make the lines of a `.build` file that are for this call and for this moment (`late`: after
/// the hold), or none of them. Before anything is made at all, the lines for later are looked
/// at too.
fn build(dir: &std::path::Path, lines: &str, late: bool) -> Result<(), String> {
    let asked = std::env::args().skip(1).collect::<Vec<_>>().join(" ");
    let world = dir.parent().ok_or("WSFAKE_DIR has no parent")?;
    let place = place();
    let me = std::env::current_exe().and_then(|me| me.canonicalize());
    let me = me.map_err(|error| error.to_string())?;
    // `path` under `base`: a plain relative path, and inside the world by where it leads.
    let under = |base: &std::path::Path, path: &str| {
        let at = base.join(path);
        let plain = !path.is_empty()
            && std::path::Path::new(path)
                .components()
                .all(|part| matches!(part, std::path::Component::Normal(_)));
        if plain && inside(world, &at) {
            Ok(at)
        } else {
            Err(format!("{path} is not inside this world"))
        }
    };
    let mut makes = Vec::new();
    for line in lines.lines() {
        let fields: Vec<&str> = line.split('\t').collect();
        let [text, path, kind, source, when @ ..] = fields.as_slice() else {
            return Err(format!("a line of {} fields", fields.len()));
        };
        let later = *when == ["late"];
        if !asked.contains(text) || late && !later {
            continue;
        }
        // (Of the whole path: so of the directory it is in, too.)
        let at = under(&place, path)?;
        let source = match *kind {
            "file" => under(dir, source)?,
            "exe" => me.clone(),
            "link" if cfg!(unix) => under(world, source)?,
            other => return Err(format!("no {other:?} here")),
        };
        if at.symlink_metadata().is_ok() {
            return Err(format!("{path} is there already"));
        }
        if later == late {
            makes.push((at, *kind, source));
        }
    }
    for (at, kind, source) in makes {
        make(&at, kind, &source).map_err(|error| format!("{}: {error}", at.display()))?;
    }
    Ok(())
}

/// One entry of a build, and the directories above it: always new, never through a link.
#[cfg_attr(
    not(unix),
    expect(unused_variables, reason = "links and modes are Unix's")
)]
fn make(at: &std::path::Path, kind: &str, source: &std::path::Path) -> std::io::Result<()> {
    std::fs::create_dir_all(at.parent().unwrap_or(at))?;
    #[cfg(unix)]
    if kind == "link" {
        return std::os::unix::fs::symlink(source, at);
    }
    let mut new = std::fs::OpenOptions::new();
    new.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        new.mode(if kind == "exe" { 0o755 } else { 0o644 });
    }
    new.open(at)?.write_all(&std::fs::read(source)?)
}

/// Make what a `.tree` file lists under `target` (see the module's description).
/// Ignore Ctrl-C, say it is ready, wait to be released (or 30 seconds), say it ended.
#[cfg(windows)]
fn deaf(dir: &std::path::Path, name: &str) {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn SetConsoleCtrlHandler(handler: *const std::ffi::c_void, add: i32) -> i32;
    }
    // SAFETY: a null handler with TRUE: this process ignores Ctrl-C from here on.
    unsafe { SetConsoleCtrlHandler(std::ptr::null(), 1) };
    let work = dir.parent().unwrap_or(dir).join("work");
    let _ = std::fs::create_dir_all(&work);
    let _ = std::fs::write(work.join("ready"), "");
    let limit = std::fs::read_to_string(dir.join(format!("{name}.deaf")))
        .ok()
        .and_then(|text| text.trim().parse::<u64>().ok())
        .unwrap_or(30);
    let began = std::time::Instant::now();
    let released = loop {
        if work.join("stop").exists() {
            break true;
        }
        if began.elapsed() >= std::time::Duration::from_secs(limit) {
            break false;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    };
    let said = if released {
        "released"
    } else {
        "at its own limit"
    };
    let _ = std::fs::write(dir.join(format!("{name}.ended")), said);
}

/// Where the tidying up of `on_break` is written, and the status it exits with then.
#[cfg(windows)]
static ON_BREAK: std::sync::OnceLock<(PathBuf, i32)> = std::sync::OnceLock::new();

/// Answer Ctrl-Break and Ctrl-C itself: tidy up (half a second, then `work/cleaned`) and
/// exit with `code`, from the thread the system starts for the event.
#[cfg(windows)]
fn on_break(dir: &std::path::Path, code: i32) {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn SetConsoleCtrlHandler(handler: *const std::ffi::c_void, add: i32) -> i32;
    }
    unsafe extern "system" fn answer(event: u32) -> i32 {
        // CTRL_C_EVENT is 0, CTRL_BREAK_EVENT 1; anything else (the window closing) is not
        // this handler's.
        if event > 1 {
            return 0;
        }
        if let Some((cleaned, code)) = ON_BREAK.get() {
            std::thread::sleep(std::time::Duration::from_millis(500));
            let _ = std::fs::write(cleaned, "tidied up");
            std::process::exit(*code);
        }
        0
    }
    let work = dir.parent().unwrap_or(dir).join("work");
    let _ = std::fs::create_dir_all(&work);
    let _ = ON_BREAK.set((work.join("cleaned"), code));
    let handler: unsafe extern "system" fn(u32) -> i32 = answer;
    // SAFETY: registers a handler that only reads what was set above, for the life of the
    // process.
    unsafe { SetConsoleCtrlHandler(handler as *const std::ffi::c_void, 1) };
}

/// Say it is ready with its own process id (`work/<name>.ready`, whole), wait to be released
/// or for its own limit, say how it ended.
fn hold(dir: &std::path::Path, name: &str) {
    let work = dir.parent().unwrap_or(dir).join("work");
    let _ = std::fs::create_dir_all(&work);
    let partial = work.join(format!("{name}.ready.partial"));
    if std::fs::write(&partial, std::process::id().to_string()).is_ok() {
        let _ = std::fs::rename(&partial, work.join(format!("{name}.ready")));
    }
    let limit = std::fs::read_to_string(dir.join(format!("{name}.hold")))
        .ok()
        .and_then(|text| text.trim().parse::<u64>().ok())
        .unwrap_or(60);
    let began = std::time::Instant::now();
    let released = loop {
        if work.join("stop").exists() {
            break true;
        }
        if began.elapsed() >= std::time::Duration::from_secs(limit) {
            break false;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    };
    let said = if released {
        "released"
    } else {
        "at its own limit"
    };
    let _ = std::fs::write(dir.join(format!("{name}.ended")), said);
}

fn make_tree(world: &std::path::Path, target: &std::path::Path, tree: &str) -> String {
    let _ = std::fs::create_dir_all(target);
    let mut made = String::new();
    let mut modes = Vec::new();
    for line in tree.lines() {
        let mut fields = line.split('\t');
        let (Some(path), Some(kind), Some(mode)) = (fields.next(), fields.next(), fields.next())
        else {
            continue;
        };
        let at = target.join(path);
        if !inside(world, &at) {
            made.push_str(&format!(
                "{}\t(outside this world: not made)\n",
                at.display()
            ));
            continue;
        }
        if let Some(parent) = at.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let done = match kind {
            "dir" => std::fs::create_dir_all(&at),
            "hardlink" if inside(world, &world.join(mode.trim())) => {
                std::fs::hard_link(world.join(mode.trim()), &at)
            }
            "hardlink" => Err(std::io::Error::other(
                "the linked file is outside this world",
            )),
            _ => std::fs::write(&at, format!("restored {path}\n")),
        };
        made.push_str(&format!(
            "{}\t{kind}\t{}\t{}\n",
            at.display(),
            mode.trim(),
            if done.is_ok() { "made" } else { "not made" }
        ));
        if kind != "hardlink"
            && let Ok(mode) = u32::from_str_radix(mode.trim(), 8)
        {
            modes.push((at, kind == "dir", mode));
        }
    }
    // Deepest first, so a directory made read-only does not stop what is under it.
    modes.sort_by_key(|(at, _, _)| std::cmp::Reverse(at.components().count()));
    for (at, directory, mode) in modes {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = directory;
            let _ = std::fs::set_permissions(&at, std::fs::Permissions::from_mode(mode));
        }
        #[cfg(not(unix))]
        if !directory
            && mode & 0o200 == 0
            && let Ok(meta) = std::fs::metadata(&at)
        {
            let mut permissions = meta.permissions();
            permissions.set_readonly(true);
            let _ = std::fs::set_permissions(&at, permissions);
        }
    }
    made
}

fn append(file: PathBuf, text: &str) {
    if let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(file)
    {
        let _ = file.write_all(text.as_bytes());
    }
}

/// Answer as a picker would: see the module's description.
fn pick(dir: &std::path::Path, name: &str, answer: &str, nth: usize) -> ExitCode {
    use std::io::Read;
    let mut rows = String::new();
    let _ = std::io::stdin().read_to_string(&mut rows);
    let shown = |row: &str| {
        row.split_once('\t')
            .map_or("", |(_, shown)| shown)
            .to_string()
    };
    let mut offered = format!("-- call {}\n", nth + 1);
    for row in rows.lines() {
        offered.push_str(&shown(row));
        offered.push('\n');
    }
    append(dir.join(format!("{name}.offered")), &offered);
    if let Ok(steps) = std::fs::read_to_string(dir.join(format!("{name}.between")))
        && let Err(why) = between(dir, &steps)
    {
        eprintln!("{name} (stand-in): {why}");
        return ExitCode::from(99);
    }
    match answer {
        "!cancel" => return ExitCode::from(130),
        "!none" => return ExitCode::from(1),
        _ => {}
    }
    if let Some(text) = answer.strip_prefix("!print:") {
        println!("{}", text.replace("\\t", "\t").replace("\\n", "\n"));
        return ExitCode::SUCCESS;
    }
    let (key, answer) = match answer
        .strip_prefix("!key:")
        .and_then(|rest| rest.split_once(':'))
    {
        Some((key, text)) => (Some(key), text),
        None => (None, answer),
    };
    let Some(row) = rows.lines().find(|row| shown(row).contains(answer)) else {
        return ExitCode::from(1);
    };
    let args: Vec<String> = std::env::args().collect();
    if let Some(at) = args.iter().position(|arg| arg == "--preview")
        && let Some(command) = args.get(at + 1)
    {
        // fzf's `{1}`: the row's first field, quoted for the shell.
        let field = row.split('\t').next().unwrap_or_default();
        let command = command.replace("{1}", &quoted(field));
        let ran = shell(&command).output();
        let text = match ran {
            Ok(out) => format!(
                "-- call {}\n{}{}",
                nth + 1,
                String::from_utf8_lossy(&out.stdout).replace("\r\n", "\n"),
                String::from_utf8_lossy(&out.stderr).replace("\r\n", "\n")
            ),
            Err(error) => format!(
                "-- call {}\n(the preview command did not start: {error})\n",
                nth + 1
            ),
        };
        append(dir.join(format!("{name}.preview")), &text);
    }
    if let Some(key) = key {
        println!("{key}");
    }
    println!("{row}");
    ExitCode::SUCCESS
}

/// The steps of `<name>.between`, made to the world (the directory above `WSFAKE_DIR`)
/// once the rows are read and before the answer: what happens to a directory between the
/// list and the pick (`tests/resume_reference.rs`, natively; the Python's seam makes the
/// same steps after its picker answers). Each line is `step<TAB>path[<TAB>path]`, paths
/// under the world: `move-away a b`, `make-dir a`, `make-file a` (`a file` and a line ending
/// as the seam's text mode writes one), `make-link a b` (a link
/// at `a` to the directory `b`; Unix), `close a` (mode 000) and `unsearchable a` (mode
/// 600; Unix, never on a link: the old mode is written to `work/restore` for the test to
/// give back). A path outside the world, its links followed, refuses everything. What was
/// done is appended to `between.done`.
fn between(dir: &std::path::Path, steps: &str) -> Result<(), String> {
    let world = dir
        .parent()
        .ok_or("WSFAKE_DIR has no parent")?
        .to_path_buf();
    let real_world = world
        .canonicalize()
        .map_err(|error| format!("the world: {error}"))?;
    let at = |relative: &str| -> Result<std::path::PathBuf, String> {
        let path = world.join(relative);
        let plain = !relative.is_empty()
            && std::path::Path::new(relative)
                .components()
                .all(|part| matches!(part, std::path::Component::Normal(_)));
        // With links followed, as far as it is there.
        let mut real = path.clone();
        while !real.exists() {
            match real.parent() {
                Some(parent) => real = parent.to_path_buf(),
                None => break,
            }
        }
        let real = real.canonicalize().unwrap_or(real);
        if plain && real.starts_with(&real_world) {
            Ok(path)
        } else {
            Err(format!("{relative:?} is not inside the world"))
        }
    };
    let mut done = String::new();
    for line in steps.lines().filter(|line| !line.trim().is_empty()) {
        let step: Vec<&str> = line.split('\t').collect();
        let path = at(step.get(1).copied().unwrap_or_default())?;
        let other = || at(step.get(2).copied().unwrap_or_default());
        match step[0] {
            "move-away" => std::fs::rename(&path, other()?).map_err(|e| e.to_string())?,
            "make-dir" => std::fs::create_dir_all(&path).map_err(|e| e.to_string())?,
            "make-file" => {
                use std::io::Write;
                // As the Python's seam writes it, in text mode: `\r\n` on Windows.
                let line: &[u8] = if cfg!(windows) {
                    b"a file\r\n"
                } else {
                    b"a file\n"
                };
                std::fs::OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .open(&path)
                    .and_then(|mut file| file.write_all(line))
                    .map_err(|e| e.to_string())?;
            }
            #[cfg(unix)]
            "make-link" => {
                std::os::unix::fs::symlink(other()?, &path).map_err(|e| e.to_string())?
            }
            #[cfg(unix)]
            "close" | "unsearchable" => {
                use std::os::unix::fs::PermissionsExt;
                let meta = path.symlink_metadata().map_err(|e| e.to_string())?;
                if meta.file_type().is_symlink() {
                    return Err(format!("{:?} is a link", step[1]));
                }
                append(
                    world.join("work").join("restore"),
                    &format!("{}\t{:o}\n", step[1], meta.permissions().mode() & 0o7777),
                );
                let mode = if step[0] == "close" { 0o000 } else { 0o600 };
                std::fs::set_permissions(&path, std::fs::Permissions::from_mode(mode))
                    .map_err(|e| e.to_string())?;
            }
            other => return Err(format!("no step {other:?} here")),
        }
        done.push_str(line);
        done.push('\n');
    }
    append(dir.join("between.done"), &done);
    Ok(())
}

#[cfg(unix)]
fn quoted(field: &str) -> String {
    format!("'{}'", field.replace('\'', "'\\''"))
}

#[cfg(unix)]
fn shell(command: &str) -> std::process::Command {
    let mut shell = std::process::Command::new("/bin/sh");
    shell.arg("-c").arg(command);
    shell
}

#[cfg(windows)]
fn quoted(field: &str) -> String {
    format!("\"{}\"", field.replace('"', "\\\""))
}

#[cfg(windows)]
fn shell(command: &str) -> std::process::Command {
    use std::os::windows::process::CommandExt;
    let mut shell = std::process::Command::new("cmd");
    shell.raw_arg(format!("/S /C \"{command}\""));
    shell
}

#[cfg(not(windows))]
fn console(_: Vec<String>) -> ExitCode {
    eprintln!("wsconsole is for Windows");
    ExitCode::from(2)
}

#[cfg(windows)]
fn console(args: Vec<String>) -> ExitCode {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn SetConsoleCtrlHandler(handler: *const std::ffi::c_void, add: i32) -> i32;
        fn GenerateConsoleCtrlEvent(event: u32, group: u32) -> i32;
        fn GetConsoleWindow() -> *mut std::ffi::c_void;
        fn GetConsoleProcessList(list: *mut u32, count: u32) -> u32;
    }
    // Only in a console of its own with no window, which nothing but this helper and what
    // it starts is attached to: otherwise Ctrl-C would reach a console it does not own.
    // SAFETY: plain calls; the list is as long as said.
    let (window, attached) = unsafe {
        let mut list = [0u32; 64];
        let count = GetConsoleProcessList(list.as_mut_ptr(), list.len() as u32);
        (
            GetConsoleWindow(),
            list[..(count as usize).min(64)].to_vec(),
        )
    };
    if !window.is_null() || attached != [std::process::id()] {
        eprintln!(
            "wsconsole: not in a console of its own with no window ({} attached): refused",
            attached.len()
        );
        return ExitCode::from(97);
    }
    let [ready, seconds, dashes, program, rest @ ..] = args.as_slice() else {
        eprintln!("usage: wsconsole <ready-file> <seconds> -- <program> <args...>");
        return ExitCode::from(2);
    };
    if dashes != "--" {
        return ExitCode::from(2);
    }
    let limit = std::time::Duration::from_secs(seconds.parse().unwrap_or(30));
    let began = std::time::Instant::now();
    // SAFETY: a null handler with FALSE: Ctrl-C is processed again, and the program started
    // next inherits that, as one started at a person's console would have it.
    unsafe { SetConsoleCtrlHandler(std::ptr::null(), 0) };
    let mut child = match std::process::Command::new(program).args(rest).spawn() {
        Ok(child) => child,
        Err(error) => {
            eprintln!("wsconsole: {program}: {error}");
            return ExitCode::from(98);
        }
    };
    // SAFETY: a null handler with TRUE: this process ignores Ctrl-C from here on.
    unsafe { SetConsoleCtrlHandler(std::ptr::null(), 1) };
    while !std::path::Path::new(ready).exists() && began.elapsed() < limit {
        if matches!(child.try_wait(), Ok(Some(_))) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    std::thread::sleep(std::time::Duration::from_millis(200));
    // SAFETY: Ctrl-C to every process attached to this console (group 0).
    if unsafe { GenerateConsoleCtrlEvent(0, 0) } == 0 {
        eprintln!(
            "wsconsole: Ctrl-C could not be sent: {}",
            std::io::Error::last_os_error()
        );
    }
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                let code = status.code().unwrap_or(1);
                return match u8::try_from(code) {
                    Ok(code) => ExitCode::from(code),
                    Err(_) => std::process::exit(code),
                };
            }
            _ if began.elapsed() >= limit => {
                let _ = child.kill();
                let _ = child.wait();
                return ExitCode::from(99);
            }
            _ => std::thread::sleep(std::time::Duration::from_millis(20)),
        }
    }
}
