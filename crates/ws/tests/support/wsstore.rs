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

use std::io::{BufRead, Write};
use std::path::Path;
use std::process::ExitCode;
use std::time::Duration;

use ws::dotfiles::backup::BackupSet;
use ws::dotfiles::store::Store;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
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
