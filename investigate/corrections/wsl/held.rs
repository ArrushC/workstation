//! held <directory>: a file is replaced there as `ws` does it (a new one is written, renamed over it, looked for, and let
//! go), while another process holds one of the two open to read, for half a second. When is the file found under its name?
//! What is seen is printed; nothing is expected here.
//! And where it is not found: does an empty file beside it, as `ws` makes one, take its place under that name? Is it found
//! by the name that it had before, and what becomes of it if it is removed by that one?
//! held hold <file> <milliseconds>: that other process.
use std::fs::{File, OpenOptions};
use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

const HELD: u64 = 500;

fn is_gone(path: &Path) -> bool {
    path.symlink_metadata().is_err()
}

/// Another process that has `path` open, once it says so.
fn hold(path: &Path) -> (Child, String) {
    let mut other = Command::new("/proc/self/exe");
    other.arg("hold").arg(path).arg(HELD.to_string()).stdout(Stdio::piped());
    let mut other = other.spawn().unwrap();
    let mut said = String::new();
    BufReader::new(other.stdout.as_mut().unwrap()).read_line(&mut said).unwrap();
    (other, said.trim_end().to_string())
}

/// The new file is held by another process from before its rename, and may not be found because of that. Is it found by the
/// name that it had before, and is it gone for good if it is removed by that one?
fn by_its_first_name(dir: &Path) {
    use std::os::unix::fs::MetadataExt;
    for round in 0..3 {
        let at = dir.join(format!("first-{round}"));
        std::fs::create_dir_all(&at).unwrap();
        let (from, to) = (at.join(".a.ws-tmp-4711"), at.join("a"));
        std::fs::write(&to, "before").unwrap();
        std::fs::write(&from, "the new one").unwrap();
        let made = from.symlink_metadata().unwrap().ino();
        let (mut other, said) = hold(&from);
        let ended = std::fs::rename(&from, &to);
        let is_away = is_gone(&to);
        let first = from.symlink_metadata().map(|is| is.ino() == made).map_err(|error| error.kind());
        let mut listed: Vec<_> = std::fs::read_dir(&at).unwrap().map(|it| it.unwrap().file_name()).collect();
        listed.sort();
        let removed = std::fs::remove_file(&from).map_err(|error| error.kind());
        other.wait().unwrap();
        let after = std::fs::read_to_string(&to).map_err(|error| error.kind());
        println!(
            "by its first name ({said}): renamed {ended:?}, then {} under the final one; in a listing: {listed:?}; by the first one it is \
             found, and is that very file: {first:?}; removed by it: {removed:?}; once it is let go the final name has {after:?}",
            if is_away { "NOT found" } else { "found" },
        );
    }
}

/// The new file is held by another process from before its rename, and may not be found because of that. An empty file is
/// made beside it then: with the name that the new one had until its rename, or with one that no file had. What has the
/// final name then, and once the other process has let go?
fn signs(dir: &Path) {
    for name in [".a.ws-tmp-4711", ".a.ws-tmp-0"] {
        for round in 0..3 {
            let at = dir.join(format!("sign{name}-{round}"));
            std::fs::create_dir_all(&at).unwrap();
            let (from, to) = (at.join(".a.ws-tmp-4711"), at.join("a"));
            std::fs::write(&to, "before").unwrap();
            std::fs::write(&from, "the new one").unwrap();
            let (mut other, said) = hold(&from);
            let ended = std::fs::rename(&from, &to);
            let is_away = is_gone(&to);
            let made = OpenOptions::new().write(true).create_new(true).open(at.join(name)).map(drop);
            let seen = || match std::fs::read_to_string(&to) {
                Ok(holds) => format!("{holds:?}"),
                Err(error) => format!("{:?}", error.kind()),
            };
            let meanwhile = seen();
            other.wait().unwrap();
            let after = seen();
            let sign = std::fs::read_to_string(at.join(name)).map(|holds| holds.len());
            println!(
                "an empty file {name} ({said}): renamed {ended:?}, then {}; made: {made:?}; under the final name meanwhile {meanwhile}, \
                 and once it is let go {after}; the empty file has {sign:?} bytes",
                if is_away { "NOT found" } else { "found" },
            );
        }
    }
}

fn main() {
    let words: Vec<_> = std::env::args_os().skip(1).collect();
    if words[0] == "hold" {
        let file = File::open(&words[1]);
        println!("{}", if file.is_ok() { "has it open" } else { "does NOT find it" });
        std::thread::sleep(Duration::from_millis(words[2].to_str().unwrap().parse().unwrap()));
        return;
    }
    let dir = Path::new(&words[0]);
    by_its_first_name(dir);
    signs(dir);
    for case in ["nobody", "the old one, from before", "the new one, from before the rename", "the new one, once it was let go"] {
        for round in 0..3 {
            let at = dir.join(format!("{}-{round}", case.replace([' ', ','], "-")));
            std::fs::create_dir_all(&at).unwrap();
            let (from, to) = (at.join(".a.tmp"), at.join("a"));
            std::fs::write(&to, "before").unwrap();
            let mut new = OpenOptions::new().write(true).create_new(true).open(&from).unwrap();
            new.write_all(b"new").unwrap();
            new.sync_all().unwrap();
            let mut other = match case {
                "the old one, from before" => Some(hold(&to)),
                "the new one, from before the rename" => Some(hold(&from)),
                _ => None,
            };
            let ended = std::fs::rename(&from, &to);
            let is_away_while_ours = is_gone(&to);
            drop(new);
            let let_go = Instant::now();
            if case.ends_with("let go") {
                other = Some(hold(&to));
            }
            let is_away_then = is_gone(&to);
            while is_gone(&to) && let_go.elapsed() < Duration::from_secs(5) {
                std::thread::sleep(Duration::from_millis(1));
            }
            let found = let_go.elapsed().as_millis();
            let said = other.as_ref().map_or("-", |(_, said)| said);
            println!(
                "held by another process: {case} ({said}): renamed {ended:?}; while it is ours: {}; let go by us: {}, found after {found} ms: {:?}",
                if is_away_while_ours { "NOT found" } else { "found" },
                if is_away_then { "NOT found" } else { "found" },
                std::fs::read_to_string(&to),
            );
            if let Some((mut other, _)) = other {
                other.wait().unwrap();
            }
        }
    }
}
