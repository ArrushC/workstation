//! Drives the baseline store and backup sets from their own process, for tests that make
//! this implementation and the Python one meet on one state directory. Not part of ws.
//!
//! A store root of `-` means "this host's": the state directory and home from the environment,
//! as ws itself finds them.
//!
//!   wsstore <store root> <home> hold                       take the lock, print "held", release on a line of stdin
//!   wsstore <store root> <home> save <timeout ms> <key> <content> <entry>
//!                                                           print "saved", "not saved" or "read-only"
//!   wsstore <store root> <home> save-hex <key> <hex bytes> <entry>
//!   wsstore <store root> <home> writer <who> <count>       <count> saves of "<who>-<i>" = "<who> <i>"
//!   wsstore <store root> <home> dump                       print "key=<content as lossy text>" per key, sorted
//!   wsstore <store root> <home> backup <reason> <path> <content>
//!                                                           print the set's directory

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
    let default = root == "-";
    let root = Path::new(root);
    let open = |timeout: Duration| {
        if default {
            Store::open_default().expect("the default store")
        } else {
            Store::open_waiting(root, home, timeout)
        }
    };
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
            let mut store = open(timeout);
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
        ("save-hex", [key, hex, entry]) => {
            let bytes: Vec<u8> = (0..hex.len())
                .step_by(2)
                .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).expect("hex"))
                .collect();
            let mut store = open(Duration::from_secs(5));
            store.record(key, &bytes, entry, "t");
            if !store.save() {
                return ExitCode::FAILURE;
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
