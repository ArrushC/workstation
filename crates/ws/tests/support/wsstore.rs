//! Drives the baseline store and backup sets from their own process, for tests that make
//! several processes meet on one state directory (tests/store_processes.rs). Not part of ws.
//!
//!   wsstore <store root> <home> hold                       take the lock, print "held", release on a line of stdin
//!   wsstore <store root> <home> save <timeout ms> <key> <content> <entry>
//!                                                           print "saved", "not saved" or "read-only"
//!   wsstore <store root> <home> writer <who> <count>       <count> saves of "<who>-<i>" = "<who> <i>"
//!   wsstore <store root> <home> dump                       print "key=<content as lossy text>" per key, sorted
//!   wsstore <store root> <home> backup <reason> <path> <content>
//!                                                           print the set's directory
//!
//! And the workspace registry's writer, from its own process (tests/registry.rs). The
//! first two arguments are then the registry's file and `-`:
//!
//!   wsstore <registry file> - registry <session> <path>   record it; "recorded", or the
//!                                                           refusal on stderr and exit 1
//!
//! And the workspace registry's lock (`ws::workspace::lock`, stage 2.6d), held by a process of
//! a test's own:
//!
//!   wsstore registry-hold <state dir>                     take the lock as `ws` does, print
//!                                                           "held", and keep it until standard
//!                                                           input closes (then exit 0); a lock
//!                                                           that cannot be taken: the refusal on
//!                                                           stderr and exit 1
//!   wsstore registry-hold <state dir> <child dir>         the same, and while it holds the lock
//!                                                           it starts `registry-child` (below)
//!                                                           and says "held" only once the child
//!                                                           has said it is there; the child is
//!                                                           not waited for
//!   wsstore registry-child <lock file> <child dir>        a child of a holder: writes
//!                                                           <child dir>/child-ready (Linux: the
//!                                                           number of its own descriptors that
//!                                                           are the lock file, "descriptors: <n>";
//!                                                           elsewhere "descriptors: unknown"),
//!                                                           then waits for <child dir>/go (every
//!                                                           10 ms, at most 30 s), writes
//!                                                           <child dir>/child-done and exits 0
//!
//! A holder is ended by closing its input, or through its own `Child` handle; a child ends on
//! `go`, or by itself after 30 s. Nothing here signals a process.

use std::io::{BufRead, Read, Write};
use std::path::Path;
use std::process::{ExitCode, Stdio};
use std::time::{Duration, Instant};

use ws::dotfiles::backup::BackupSet;
use ws::dotfiles::store::Store;

/// `wsstore registry-hold <state dir> [<child dir>]`.
fn registry_hold(state: &Path, child: Option<&Path>) -> ExitCode {
    let guard = match ws::workspace::lock::take(state) {
        Ok(guard) => guard,
        Err(why) => {
            eprintln!("{why}");
            return ExitCode::FAILURE;
        }
    };
    if let Some(dir) = child {
        let started = std::process::Command::new(std::env::current_exe().expect("this program"))
            .arg("registry-child")
            .arg(guard.lock_file())
            .arg(dir)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .spawn();
        if let Err(error) = started {
            eprintln!("the child could not be started: {error}");
            return ExitCode::FAILURE;
        }
        let deadline = Instant::now() + Duration::from_secs(30);
        while !dir.join("child-ready").exists() {
            if Instant::now() > deadline {
                eprintln!("the child did not say it was there in 30 s");
                return ExitCode::FAILURE;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }
    println!("held");
    std::io::stdout().flush().unwrap();
    let mut rest = Vec::new();
    let _ = std::io::stdin().lock().read_to_end(&mut rest);
    drop(guard);
    ExitCode::SUCCESS
}

/// `wsstore registry-child <lock file> <child dir>`.
fn registry_child(lock: &Path, dir: &Path) -> ExitCode {
    #[cfg(target_os = "linux")]
    let descriptors = {
        use std::os::unix::fs::MetadataExt;
        let lock = std::fs::symlink_metadata(lock).expect("the lock file");
        let mut same = 0;
        for entry in std::fs::read_dir("/proc/self/fd")
            .expect("this process's descriptors")
            .flatten()
        {
            // (Followed: what the descriptor is open on.)
            if let Ok(meta) = std::fs::metadata(entry.path())
                && meta.dev() == lock.dev()
                && meta.ino() == lock.ino()
            {
                same += 1;
            }
        }
        same.to_string()
    };
    #[cfg(not(target_os = "linux"))]
    let descriptors = {
        let _ = lock;
        "unknown".to_string()
    };
    // Written whole before it is there: a reader that sees `child-ready` sees all of it.
    std::fs::write(
        dir.join("child-ready.tmp"),
        format!("descriptors: {descriptors}\n"),
    )
    .expect("child-ready");
    std::fs::rename(dir.join("child-ready.tmp"), dir.join("child-ready")).expect("child-ready");
    let deadline = Instant::now() + Duration::from_secs(30);
    while !dir.join("go").exists() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(10));
    }
    std::fs::write(dir.join("child-done"), b"").expect("child-done");
    ExitCode::SUCCESS
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.as_slice() {
        [command, state] if command == "registry-hold" => {
            return registry_hold(Path::new(state), None);
        }
        [command, state, child] if command == "registry-hold" => {
            return registry_hold(Path::new(state), Some(Path::new(child)));
        }
        [command, lock, dir] if command == "registry-child" => {
            return registry_child(Path::new(lock), Path::new(dir));
        }
        _ => {}
    }
    let [root, home, command, rest @ ..] = args.as_slice() else {
        eprintln!("usage: wsstore <store root> <home> <command> ...");
        return ExitCode::from(2);
    };
    let root = Path::new(root);
    if let ("registry", [session, path]) = (command.as_str(), rest) {
        let recorded = ws::workspace::registry::record_at(
            root,
            session,
            path,
            "2026-12-11T09:08:07+00:00",
            &|_| Ok(()),
            &mut |_| {},
        );
        return match recorded {
            Ok(()) => {
                println!("recorded");
                ExitCode::SUCCESS
            }
            Err(why) => {
                eprintln!("{why}");
                ExitCode::FAILURE
            }
        };
    }
    match (command.as_str(), rest) {
        ("hold", []) => {
            let store = Store::open(root, home);
            let _lock = store.lock().expect("lock");
            println!("held");
            std::io::stdout().flush().unwrap();
            let mut line = String::new();
            let _ = std::io::stdin().lock().read_line(&mut line);
        }
        ("save", [timeout, key, content, entry]) => {
            let timeout = Duration::from_millis(timeout.parse().expect("timeout ms"));
            let mut store = Store::open_waiting(root, home, timeout);
            if store.read_only() {
                println!("read-only");
                return ExitCode::SUCCESS;
            }
            store.record(key, content.as_bytes(), entry, "t");
            let saved = store.save();
            println!("{}", if saved { "saved" } else { "not saved" });
            // "not saved" must leave the change pending, never drop it.
            if !saved && !store.dirty() {
                return ExitCode::from(3);
            }
        }
        ("writer", [who, count]) => {
            for i in 0..count.parse::<u32>().expect("count") {
                let mut store = Store::open(root, home);
                store.record(
                    &format!("{who}-{i}"),
                    format!("{who} {i}").as_bytes(),
                    "~/x",
                    "t",
                );
                if !store.save() {
                    return ExitCode::FAILURE;
                }
            }
        }
        ("dump", []) => {
            let store = Store::open(root, home);
            let mut keys: Vec<String> = store.keys().map(str::to_string).collect();
            keys.sort();
            for key in keys {
                match store.content(&key) {
                    Some(data) => println!("{key}={}", String::from_utf8_lossy(&data)),
                    None => println!("{key}!no content"),
                }
            }
        }
        ("backup", [reason, path, content]) => {
            let home = Path::new(home);
            let mut set = BackupSet::new(root, reason, &home.join(".config").join("mise"), home);
            set.save(Path::new(path), Some(content.as_bytes()), "t")
                .expect("save");
            println!("{}", set.dir().unwrap().display());
        }
        _ => {
            eprintln!("wsstore: unknown command");
            return ExitCode::from(2);
        }
    }
    ExitCode::SUCCESS
}
