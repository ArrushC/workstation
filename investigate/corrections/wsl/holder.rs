//! holder <state directory> <a file to make when it is so> <milliseconds>: does what a `ws` does that replaces the
//! registry of the workspaces, up to the moment right after the rename, and stays there for so long. It has the lock and
//! the new file, as `ws` has them then. What the registry says does not change.
//! holder look <file>: whether this process finds the file.
use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::time::Duration;

fn main() {
    let words: Vec<_> = std::env::args_os().skip(1).collect();
    if words[0] == "look" {
        return println!("{}", if File::open(&words[1]).is_ok() { "finds it" } else { "finds NONE" });
    }
    let state = PathBuf::from(&words[0]);
    let time = words[2].to_str().unwrap().parse().unwrap();
    let lock = OpenOptions::new().read(true).write(true).open(state.join("workspaces.lock")).unwrap();
    lock.lock().unwrap();
    let registry = state.join("workspaces.json");
    let whole = std::fs::read(&registry).unwrap();
    let beside = state.join(format!(".workspaces.json.ws-tmp-{}", std::process::id()));
    let mut new = OpenOptions::new().write(true).create_new(true).open(&beside).unwrap();
    new.write_all(&whole).unwrap();
    new.sync_all().unwrap();
    std::fs::rename(&beside, &registry).unwrap();
    let mut other = std::process::Command::new("/proc/self/exe");
    let said = other.arg("look").arg(&registry).output().unwrap().stdout;
    print!("another process looks for the registry and {}", String::from_utf8_lossy(&said));
    std::fs::write(&words[1], "").unwrap();
    std::thread::sleep(Duration::from_millis(time));
    drop(new);
    drop(lock);
}
