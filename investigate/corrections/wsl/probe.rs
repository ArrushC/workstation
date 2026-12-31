//! probe <directory>: a new file is written there under another name and gets its own by a rename, as `ws` does it, once
//! for each way of holding it meanwhile. What the system says after each step is printed; nothing is expected here.
use std::fs::{File, OpenOptions};
use std::io::{Read, Write};
use std::os::fd::AsRawFd;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::Path;

const O_PATH: i32 = 0o10000000;
const WAYS: [&str; 5] = [
    "closed",
    "open-to-write",
    "open-to-read-and-write",
    "open-to-read",
    "held-as-a-path",
];

fn there(path: &Path) -> String {
    match std::fs::symlink_metadata(path) {
        Ok(is) => format!("yes ({} bytes, number {:x})", is.len(), is.ino()),
        Err(error) => format!("no ({error})"),
    }
}

fn read(path: &Path) -> String {
    let mut text = String::new();
    match File::open(path).and_then(|mut file| file.read_to_string(&mut text)) {
        Ok(_) => format!("{text:?}"),
        Err(error) => format!("not read ({error})"),
    }
}

fn names(dir: &Path) -> Vec<String> {
    let entries = std::fs::read_dir(dir).unwrap();
    let mut names: Vec<String> = entries.map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
    names.sort();
    names
}

fn main() {
    let mut words = std::env::args_os().skip(1);
    let dir = words.next().expect("the directory");
    // (Another process, which is asked whether it finds a file.)
    if dir == "look" {
        return println!("{}", there(Path::new(&words.next().expect("the file"))));
    }
    let dir = Path::new(&dir);
    for way in WAYS {
        for was_there in [false, true] {
            for is_looked_at in [true, false] {
                let case = format!("{way}{}{}", if was_there { "-over" } else { "" }, if is_looked_at { "" } else { "-unseen" });
                let at = dir.join(&case);
                std::fs::create_dir_all(&at).unwrap();
                let (from, to) = (at.join(".a.tmp"), at.join("a"));
                if was_there {
                    std::fs::write(&to, "before").unwrap();
                }
                if is_looked_at {
                    let _ = there(&to);
                }
                let mut options = OpenOptions::new();
                options.write(true).create_new(true).mode(0o600).read(way == "open-to-read-and-write");
                let mut file = options.open(&from).unwrap();
                file.write_all(b"new").unwrap();
                let _ = file.set_permissions(std::fs::Permissions::from_mode(0o600));
                file.sync_all().unwrap();
                let itself = format!("/proc/self/fd/{}", file.as_raw_fd());
                let held = match way {
                    "closed" => None,
                    "open-to-read" => Some(File::open(&from).unwrap()),
                    "held-as-a-path" => {
                        Some(OpenOptions::new().read(true).custom_flags(O_PATH).open(itself).unwrap())
                    }
                    _ => Some(file.try_clone().unwrap()),
                };
                drop(file);
                if is_looked_at {
                    let _ = there(&from);
                }
                let ended = std::fs::rename(&from, &to);
                println!("{case}: renamed: {ended:?}");
                if let Some(held) = &held {
                    let link = std::fs::read_link(format!("/proc/self/fd/{}", held.as_raw_fd()));
                    let is_its_own = link.as_ref().is_ok_and(|link| *link == to);
                    println!("  its name by the system is the new one: {is_its_own} ({link:?})");
                }
                println!("  while it is held: old name {}, new name {}, {}, all: {:?}", there(&from), there(&to), read(&to), names(&at));
                let mut other = std::process::Command::new("/proc/self/exe");
                let other = other.arg("look").arg(&to).output().unwrap();
                println!("  another process meanwhile: {}", String::from_utf8_lossy(&other.stdout).trim_end());
                drop(held);
                println!("  after that:       old name {}, new name {}, {}, all: {:?}", there(&from), there(&to), read(&to), names(&at));
            }
        }
    }
}
