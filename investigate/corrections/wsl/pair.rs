//! pair both <bin> <program> <world> <state directory> <seconds> <must: 0 or 1> <directory for the projects> <how many>
//!   Two `ws` at once, both of which write the registry all the time. One records so many directories in turn. The other one
//!   opens `omega` by its name, which only the registry knows, and in between as many directories of its own. After every one
//!   of them the registry is read, whatever `ws` said, and held to what has to be in it by then. (No directory is opened again
//!   within 2 seconds, as the registry has whole seconds: so an entry of the time before is never taken for the new one. Of
//!   `omega`, which is opened all the time, that is known to the second only.) `ws open` looks at every directory that the
//!   registry has: on a slow disk many of them make it so slow that the two seldom meet.
//! pair grab <bin> <program> <world> <state directory> <milliseconds> <what is expected: as-ever, waited, failed or any>
//!   One `ws` writes the registry, and this program has the new file open from before the rename, for so long.
//! pair killed <bin> <program> <world> <state directory> <milliseconds> <registry or index> <what is expected: kept, found or any>
//!   The same with the registry or the baseline index, and that `ws` is ended half a second after its new file was taken
//!   hold of, if it has not ended by itself. Then, while the file is held still, another `ws` has to change the same file, and a
//!   person asks for what is beside it to be put back. What is in the file once it is let go, and what in the copies?
//!   kept: a copy was there with all of it, the next `ws` did not begin anew, and named the copy; nothing is lost. found: the
//!   file was there all the time, and no copy. lost: it was not there, nor a copy, and the next `ws` began anew. any: it only
//!   says so.
//! pair ended <bin> <program> <world> <state directory> <seconds>
//!   One `ws` records directories all the time, and another one is ended at any moment of its work, again and again. After
//!   each time: is all that was recorded in the registry? It only says what it saw: between a rename and the copy there is
//!   a moment in which there is none yet.
//! Exit status: 1 where something is not as it has to be (with `must` 1), or not as expected.
//!
//! What has to be in the registry: the very text that `ws` writes, and nothing else around it; every entry that a `ws` said
//! it had recorded, by either of the two, each with its directory and with a time that is not older than that; the entry
//! just recorded with a time between the start and the end of that `ws`; no other entry (so never `omega-two`).
use std::collections::BTreeMap;
use std::fs::File;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// The time as `ws` writes it: UTC, to the second.
fn now() -> String {
    let s = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs();
    let (days, s) = ((s / 86400) as i64, s % 86400);
    // (Howard Hinnant's days to a date.)
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let (d, m) = (doy - (153 * mp + 2) / 5 + 1, if mp < 10 { mp + 3 } else { mp - 9 });
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}+00:00", s / 3600, s / 60 % 60, s % 60)
}

/// A registry: name, directory, time, in the file's order.
type Entries = Vec<(String, String, String)>;

/// The directory's name in the name of an entry, which is that and six digits of its path's sum.
fn short(name: &str) -> &str {
    match name.rsplit_once('-') {
        Some((short, sum)) if sum.len() == 6 && sum.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)) => short,
        _ => "(a name that ws does not give)",
    }
}

fn text_of(entries: &Entries) -> String {
    let one = |(name, path, opened): &(String, String, String)| {
        format!("  \"{name}\": {{\n   \"path\": \"{path}\",\n   \"opened\": \"{opened}\"\n  }}")
    };
    let all: Vec<String> = entries.iter().map(one).collect();
    format!("{{\n \"version\": 1,\n \"workspaces\": {{\n{}\n }}\n}}\n", all.join(",\n"))
}

/// The entries of a registry, or why it is none that `ws` wrote: written again they have to give the very same text.
fn entries_of(text: &str) -> Result<Entries, String> {
    let mut entries = Entries::new();
    let mut lines = text.lines().skip(3);
    while let Some(line) = lines.next() {
        let Some(name) = line.strip_prefix("  \"").and_then(|l| l.strip_suffix("\": {")) else { break };
        let mut value = |key: &str| {
            let line = lines.next().unwrap_or_default().trim_end_matches(',');
            let start = format!("   \"{key}\": \"");
            line.strip_prefix(&start).and_then(|l| l.strip_suffix('"')).map(str::to_string).ok_or(format!("{name} has no {key}"))
        };
        let (path, opened) = (value("path")?, value("opened")?);
        entries.push((name.to_string(), path, opened));
        lines.next();
    }
    if text_of(&entries) != text {
        return Err(format!("{} bytes that are not a registry as ws writes it", text.len()));
    }
    Ok(entries)
}

/// The registry, which may be looked for again for 3 seconds: in WSL 2, on a disk of Windows, it is not found while the
/// other `ws` replaces it. And whether it was found at once.
fn registry(state: &Path) -> Result<(String, bool), String> {
    let started = Instant::now();
    let mut at_once = true;
    loop {
        match std::fs::read_to_string(state.join("workspaces.json")) {
            Ok(text) => return Ok((text, at_once)),
            Err(error) if started.elapsed() > Duration::from_secs(3) => return Err(format!("the registry cannot be read: {error}")),
            Err(_) => at_once = false,
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn left_in(state: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(state).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
    names.sort();
    names.retain(|name| name != "workspaces.json" && name != "workspaces.lock");
    names
}

struct World {
    bin: PathBuf,
    program: String,
    world: PathBuf,
    state: PathBuf,
    projects: PathBuf,
}

struct Ended {
    code: i32,
    out: String,
    said: String,
    from: String,
    to: String,
    took: Duration,
}

impl Ended {
    /// Whether the directory that the shell is told to go to is `path`.
    fn hands_over(&self, path: &str) -> bool {
        self.out.lines().next() == Some(&format!("cd {path}"))
    }
}

impl World {
    fn new(words: &[String]) -> World {
        let world = World { bin: words[0].clone().into(), program: words[1].clone(), world: words[2].clone().into(), state: words[3].clone().into(), projects: Path::new(&words[2]).join("elsewhere") };
        std::fs::create_dir_all(&world.state).unwrap();
        world
    }

    fn at(&self, name: &str) -> String {
        self.projects.join(name).to_str().unwrap().to_string()
    }

    /// `ws open --cd -- <word>`, with nothing of this machine in its environment.
    fn command(&self, word: &str) -> Command {
        let (config, home) = (self.world.join("config"), self.world.join("home"));
        let mut run = Command::new(self.bin.join(&self.program));
        run.args(["open", "--cd", "--", word]).env_clear().env("PATH", &self.bin).env("HOME", &home).env("WS_REPO", home.join(".config/mise"));
        for name in ["WS_CONFIG_DIR", "XDG_STATE_HOME", "XDG_CONFIG_HOME", "XDG_DATA_HOME", "XDG_CACHE_HOME"] {
            run.env(name, &config);
        }
        run.env("WS_STATE_DIR", &self.state).env("TMPDIR", self.world.join("temp")).env("WSFAKE_DIR", self.world.join("fake")).env("WS_NONINTERACTIVE", "1");
        run.stdin(Stdio::null());
        run
    }

    fn open(&self, word: &str) -> Ended {
        let mut run = self.command(word);
        let (from, started) = (now(), Instant::now());
        let ended = run.output().unwrap();
        let text = |bytes: &[u8]| String::from_utf8_lossy(bytes).trim_end().to_string();
        Ended { code: ended.status.code().unwrap_or(-1), out: text(&ended.stdout), said: text(&ended.stderr), from, to: now(), took: started.elapsed() }
    }
}

/// What is wrong with a registry `text`, where `known` was recorded before it was read, and `name` just now by `ended`.
fn wrong_with(text: &str, known: &BTreeMap<String, String>, world: &World, all: &[String], just: Option<(&str, &Ended)>) -> Vec<String> {
    let entries = match entries_of(text) {
        Ok(entries) => entries,
        Err(why) => return vec![why],
    };
    let mut wrong = Vec::new();
    for (n, (name, path, _)) in entries.iter().enumerate() {
        let is_known = all.iter().any(|known| known == short(name));
        if !is_known || *path != world.at(short(name)) || entries[..n].iter().any(|(other, ..)| short(other) == short(name)) {
            wrong.push(format!("an entry that nobody recorded: {name} {path}"));
        }
    }
    let opened = |name: &str| entries.iter().find(|(n, ..)| short(n) == name).map(|(_, _, opened)| opened.clone());
    for (name, was) in known {
        match opened(name) {
            None => wrong.push(format!("the entry of {name} is lost")),
            Some(is) if is < *was => wrong.push(format!("the entry of {name} is the one of {is} again, and it was recorded at {was}")),
            Some(_) => {}
        }
    }
    if let Some((name, ended)) = just
        && !opened(name).is_some_and(|is| ended.from <= is && is <= ended.to)
    {
        wrong.push(format!("the entry of {name} was not recorded between {} and {}: {:?}", ended.from, ended.to, opened(name)));
    }
    wrong
}

#[derive(Default)]
struct Told {
    tried: u32,
    recorded: u32,
    failed: u32,
    was_recorded: u32,
    whole_copies: u32,
    not_at_once: u32,
    other: u32,
    wrong: Vec<String>,
    failures: Vec<String>,
}

fn both(words: &[String]) -> bool {
    let world = World { projects: words[6].clone().into(), ..World::new(words) };
    let (time, must) = (Duration::from_secs(words[4].parse().unwrap()), words[5] == "1");
    let pool: usize = words[7].parse().unwrap();
    let mut all = vec!["omega".to_string()];
    for n in 0..pool {
        all.extend([format!("one-{n:02}"), format!("two-{n:02}")]);
    }
    for name in &all {
        std::fs::create_dir_all(Path::new(&world.at(name)).join(".git")).unwrap();
    }
    // (By name `omega` is known only once it is recorded.)
    let first = world.open(&world.at("omega"));
    assert!(first.code == 0 && first.hands_over(&world.at("omega")), "{} {}", first.out, first.said);
    let known = Mutex::new(BTreeMap::from([("omega".to_string(), first.from.clone())]));
    let stop = AtomicBool::new(false);
    let aside = world.world.join(format!("aside-{}", world.state.file_name().unwrap().to_str().unwrap()));
    std::fs::create_dir_all(&aside).unwrap();
    let one = |who: &str| {
        let mut told = Told::default();
        let mut last = BTreeMap::new();
        while !stop.load(Ordering::Relaxed) {
            let n = told.tried as usize;
            told.tried += 1;
            let (name, word) = match who {
                "two" if n.is_multiple_of(2) => ("omega".to_string(), "omega".to_string()),
                "two" => (format!("two-{:02}", n / 2 % pool), world.at(&format!("two-{:02}", n / 2 % pool))),
                _ => (format!("one-{:02}", n % pool), world.at(&format!("one-{:02}", n % pool))),
            };
            if name != "omega"
                && let Some(before) = last.insert(name.clone(), Instant::now())
            {
                let since: Duration = before.elapsed();
                std::thread::sleep(Duration::from_secs(2).saturating_sub(since));
                last.insert(name.clone(), Instant::now());
            }
            let ended = world.open(&word);
            if format!("{}{}", ended.out, ended.said).contains("omega-two") {
                told.other += 1;
            }
            let mut before = known.lock().unwrap().clone();
            let (text, at_once) = match registry(&world.state) {
                Ok(read) => read,
                Err(why) => {
                    told.wrong.push(format!("after {name}: {why}"));
                    continue;
                }
            };
            told.not_at_once += u32::from(!at_once);
            if ended.code == 0 {
                told.recorded += 1;
                if !ended.hands_over(&world.at(&name)) {
                    told.wrong.push(format!("{name}: it handed over {:?}", ended.out));
                }
                let wrong = wrong_with(&text, &before, &world, &all, Some((&name, &ended)));
                told.wrong.extend(wrong.into_iter().map(|why| format!("after {name} was opened: {why}")));
                before.insert(name.clone(), ended.from.clone());
            } else {
                // Called a failure. Was it one? And is what it kept whole, and the one it says?
                told.failed += 1;
                let is_there = wrong_with(&text, &before, &world, &all, Some((&name, &ended)));
                told.wrong.extend(wrong_with(&text, &before, &world, &all, None).into_iter().map(|why| format!("after {name} failed: {why}")));
                let is_recorded = is_there.is_empty();
                told.was_recorded += u32::from(is_recorded);
                let kept = ended.said.split_once("is kept: ").map(|(_, rest)| rest.split(". Nothing").next().unwrap_or(rest).to_string());
                let copy = kept.as_ref().map(|path| std::fs::read_to_string(path).map_err(|error| error.to_string()));
                let is_whole = matches!(&copy, Some(Ok(text)) if wrong_with(text, &before, &world, &all, Some((&name, &ended))).is_empty());
                told.whole_copies += u32::from(is_whole);
                told.failures.push(format!(
                    "{name}: exit {}: {} | the registry has the entry: {is_recorded}; the copy is whole and has it: {is_whole}",
                    ended.code,
                    ended.said.replace(world.state.to_str().unwrap(), "<state>")
                ));
                if let Some(path) = kept {
                    let _ = std::fs::rename(&path, aside.join(Path::new(&path).file_name().unwrap()));
                }
                if is_recorded {
                    before.insert(name.clone(), ended.from.clone());
                }
            }
            if let Some(is) = before.remove(&name) {
                known.lock().unwrap().insert(name, is);
            }
        }
        told
    };
    let (one, two) = std::thread::scope(|scope| {
        let (first, second) = (scope.spawn(|| one("one")), scope.spawn(|| one("two")));
        std::thread::sleep(time);
        stop.store(true, Ordering::Relaxed);
        (first.join().unwrap(), second.join().unwrap())
    });
    // Both have ended. The registry holds every entry, and nothing else is there.
    let known = known.into_inner().unwrap();
    let (text, _) = registry(&world.state).unwrap();
    let mut wrong = wrong_with(&text, &known, &world, &all, None);
    let there = entries_of(&text).map_or(0, |entries| entries.len());
    if there != known.len() {
        wrong.push(format!("{there} entries, and {} were recorded", known.len()));
    }
    let left = left_in(&world.state);
    if !left.is_empty() {
        wrong.push(format!("left beside it: {}", left.join(" ")));
    }
    let sum = |f: fn(&Told) -> u32| f(&one) + f(&two);
    let (failed, other) = (sum(|t| t.failed), sum(|t| t.other));
    for (who, told) in [("one", &one), ("two", &two)] {
        for line in told.failures.iter().take(4) {
            println!("  {who}: called a failure: {line}");
        }
        wrong.extend(told.wrong.iter().map(|why| format!("{who}: {why}")));
    }
    for line in wrong.iter().take(12) {
        println!("  WRONG: {line}");
    }
    let is_good = failed == 0 && other == 0 && wrong.is_empty();
    println!(
        "{} {}: {} opened, {} with exit 0 and its entry read in the registry ({} + {}), {failed} called a failure (the entry was in the registry all the same: {}; the copy kept is whole: {}), {other} times the other project; \
         {} registries read, not found at once {} times; at the end {there} entries of {}, {} files left; wrong: {}",
        if must { ["FAIL", "PASS"][usize::from(is_good)] } else { "    " },
        world.program,
        sum(|t| t.tried),
        sum(|t| t.recorded),
        one.recorded,
        two.recorded,
        sum(|t| t.was_recorded),
        sum(|t| t.whole_copies),
        sum(|t| t.tried) + 1,
        sum(|t| t.not_at_once),
        known.len(),
        left.len(),
        wrong.len(),
    );
    is_good || !must
}

fn grab(words: &[String]) -> bool {
    let world = World::new(words);
    let (held, expected) = (Duration::from_millis(words[4].parse().unwrap()), words[5].as_str());
    let names = ["omega".to_string(), "grabbed".to_string()];
    for name in &names {
        std::fs::create_dir_all(Path::new(&world.at(name)).join(".git")).unwrap();
    }
    let first = world.open(&world.at("omega"));
    assert_eq!(first.code, 0, "{}", first.said);
    // (The new file is there for a moment only: it is tried until it was caught.)
    for round in 1..=60 {
        let known = BTreeMap::from([("omega".to_string(), first.from.clone())]);
        let stop = AtomicBool::new(false);
        let (ended, caught) = std::thread::scope(|scope| {
            let other = scope.spawn(|| {
                while !stop.load(Ordering::Relaxed) {
                    for name in std::fs::read_dir(&world.state).unwrap().flatten().map(|e| e.file_name()) {
                        if name.to_string_lossy().starts_with(".workspaces.json.ws-tmp-")
                            && let Ok(file) = File::open(world.state.join(&name))
                        {
                            std::thread::sleep(held);
                            drop(file);
                            return true;
                        }
                    }
                }
                false
            });
            let ended = world.open(&world.at("grabbed"));
            stop.store(true, Ordering::Relaxed);
            // (What is there while it is held still.)
            let meanwhile = world.state.join("workspaces.json").symlink_metadata().is_ok();
            ((ended, meanwhile), other.join().unwrap())
        });
        if !caught {
            continue;
        }
        let (ended, meanwhile) = ended;
        let (text, _) = registry(&world.state).unwrap();
        let mut wrong = wrong_with(&text, &known, &world, &names, Some(("grabbed", &ended)));
        let left = left_in(&world.state);
        let kept: Vec<bool> = left.iter().map(|name| std::fs::read_to_string(world.state.join(name)).is_ok_and(|copy| copy == text)).collect();
        let ms = ended.took.as_millis();
        let what = match ended.code {
            0 if ended.took < held => "as-ever",
            0 => "waited",
            _ => "failed",
        };
        if (what == "failed") != (kept == [true]) || (what != "failed" && !left.is_empty()) || (ended.code == 0 && !ended.hands_over(&world.at("grabbed"))) {
            wrong.push(format!("beside it: {left:?}, the same bytes as in the registry: {kept:?}"));
        }
        if what == "failed" && !(ended.said.contains("it is not there now") && ended.said.contains(", and what was to replace it is kept: ")) {
            wrong.push("the failure does not say what is there".into());
        }
        let is_good = wrong.is_empty() && (expected == "any" || expected == what);
        println!(
            "{} {}: held for {} ms from before the rename (caught in round {round}): exit {} after {ms} ms ({what}, expected: {expected}); found right after it ended: {meanwhile}; \
             the registry has the entry once it was let go: {}; {} copies kept, each with the same bytes: {}{}{}",
            ["FAIL", "PASS"][usize::from(is_good)],
            world.program,
            held.as_millis(),
            ended.code,
            wrong_with(&text, &known, &world, &names, Some(("grabbed", &ended))).is_empty(),
            left.len(),
            kept.iter().all(|same| *same),
            if ended.said.is_empty() { String::new() } else { format!("\n       | {}", ended.said.replace(world.state.to_str().unwrap(), "<state>")) },
            if wrong.is_empty() { String::new() } else { format!("\n       WRONG: {}", wrong.join("; ")) },
        );
        return is_good;
    }
    println!("FAIL {}: the new file was never caught", world.program);
    false
}

/// The registry or the baseline index, of which `names` were recorded.
struct Kind {
    dir: PathBuf,
    file: &'static str,
    is_index: bool,
}

impl Kind {
    fn new(world: &World, what: &str) -> Kind {
        match what {
            "index" => Kind { dir: world.state.join("dotfiles"), file: "baseline.json", is_index: true },
            _ => Kind { dir: world.state.clone(), file: "workspaces.json", is_index: false },
        }
    }

    /// A `ws` that records `name` there.
    fn record(&self, world: &World, name: &str) -> Command {
        if !self.is_index {
            return world.command(&world.at(name));
        }
        // (A dotfile that is the same here and in the checkout: a hook after an apply records it.)
        for dir in ["home/d", "home/.config/mise/dotfiles/d"] {
            std::fs::create_dir_all(world.world.join(dir)).unwrap();
            std::fs::write(world.world.join(dir).join(name), format!("what {name} holds\n")).unwrap();
        }
        let mut run = world.command("");
        let mut other = Command::new(run.get_program());
        other.args(["baseline", "record"]).env_clear().stdin(Stdio::null());
        for (key, value) in run.get_envs() {
            other.env(key, value.unwrap());
        }
        run = other;
        run
    }

    /// Which of `names` are in `text` with all that belongs to them, or why that is no such file.
    fn holds(&self, world: &World, text: &str, names: &[&str]) -> Result<Vec<String>, String> {
        if !self.is_index {
            let entries = entries_of(text)?;
            let is_there = |name: &str| entries.iter().any(|(n, path, _)| short(n) == name && *path == world.at(name));
            return Ok(names.iter().filter(|name| is_there(name)).map(|name| name.to_string()).collect());
        }
        if !text.ends_with("}\n") && !text.ends_with('}') {
            return Err(format!("{} bytes that do not end as an index", text.len()));
        }
        // (An entry names the content that was stored by its sum: that has to be there, and be what the dotfile holds.)
        let stored = |name: &str| {
            let (_, rest) = text.split_once(&format!("d/{name}\": {{"))?;
            let entry = rest.split('}').next()?;
            let sum = entry.split_once("\"sha256\": \"")?.1.split('"').next()?;
            std::fs::read_to_string(self.dir.join("blobs").join(sum)).ok()
        };
        let is_there = |name: &str| stored(name).is_some_and(|holds| holds == format!("what {name} holds\n"));
        Ok(names.iter().filter(|name| is_there(name)).map(|name| name.to_string()).collect())
    }

    /// The files beside it that were to replace it.
    fn beside(&self) -> Vec<String> {
        let start = format!(".{}.ws-tmp-", self.file);
        let names = std::fs::read_dir(&self.dir).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned());
        names.filter(|name| name.starts_with(&start)).collect()
    }
}

fn killed(words: &[String]) -> bool {
    let world = World::new(words);
    let held = Duration::from_millis(words[4].parse().unwrap());
    let (kind, expected) = (Kind::new(&world, &words[5]), words[6].as_str());
    let before = ["older-1", "older-2", "older-3"];
    let all = ["older-1", "older-2", "older-3", "grabbed"];
    for name in all.iter().chain(&["next", "after"]) {
        std::fs::create_dir_all(Path::new(&world.at(name)).join(".git")).unwrap();
    }
    for name in before {
        let ended = kind.record(&world, name).output().unwrap();
        assert!(ended.status.success(), "{}", String::from_utf8_lossy(&ended.stderr));
    }
    if kind.is_index {
        // (From now on they are not the same here and in the checkout: what was the same once is known from the index
        // alone, and no later record can make up for it.)
        for name in before {
            std::fs::write(world.world.join("home/d").join(name), "changed here\n").unwrap();
        }
    }
    let clean = |text: &str| text.trim_end().replace(world.state.to_str().unwrap(), "<state>");
    let file = kind.dir.join(kind.file);
    for round in 1..=60 {
        let stop = AtomicBool::new(false);
        let (send, caught) = std::sync::mpsc::channel();
        // (For another round there has to be something to record once more.)
        let first = if kind.is_index { format!("grabbed-{round}") } else { "grabbed".to_string() };
        let all: Vec<&str> = before.iter().copied().chain([first.as_str()]).collect();
        let mut one = kind.record(&world, &first);
        let seen = std::thread::scope(|scope| {
            scope.spawn(|| {
                while !stop.load(Ordering::Relaxed) {
                    for name in kind.beside() {
                        if let Ok(file) = File::open(kind.dir.join(&name)) {
                            send.send(()).unwrap();
                            std::thread::sleep(held);
                            drop(file);
                            return;
                        }
                    }
                }
            });
            // (This very process was started here, and only it is ended.)
            let mut one = one.stdout(Stdio::null()).stderr(Stdio::piped()).spawn().unwrap();
            let started = Instant::now();
            let is_caught = loop {
                if caught.try_recv().is_ok() {
                    break true;
                }
                if one.try_wait().unwrap().is_some() && started.elapsed() > Duration::from_millis(200) {
                    break caught.try_recv().is_ok();
                }
                std::thread::sleep(Duration::from_millis(1));
            };
            if !is_caught {
                stop.store(true, Ordering::Relaxed);
                one.wait().unwrap();
                return None;
            }
            std::thread::sleep(Duration::from_millis(500));
            let by_itself = one.try_wait().unwrap();
            let _ = one.kill();
            let ended = one.wait_with_output().unwrap();
            let is_found = file.symlink_metadata().is_ok();
            let copies: Vec<(String, String)> = kind.beside().into_iter().map(|name| (name.clone(), std::fs::read_to_string(kind.dir.join(&name)).unwrap_or_default())).collect();
            let next = kind.record(&world, "next").output().unwrap();
            let next_said = String::from_utf8_lossy(&next.stderr).into_owned();
            // (As a person would who reads that: the command is the one that is named there.)
            let sum = next_said.split_once("ws baseline put-back ").map(|(_, rest)| rest.chars().take_while(char::is_ascii_hexdigit).collect::<String>());
            let back = sum.map(|sum| {
                let like = world.command("");
                let mut run = Command::new(like.get_program());
                run.args(["baseline", "put-back", &sum]).env_clear().stdin(Stdio::null());
                for (key, value) in like.get_envs() {
                    run.env(key, value.unwrap());
                }
                let ended = run.output().unwrap();
                format!("exit {}: {}", ended.status.code().unwrap_or(-1), clean(&format!("{}{}", String::from_utf8_lossy(&ended.stdout), String::from_utf8_lossy(&ended.stderr))))
            });
            Some((by_itself, String::from_utf8_lossy(&ended.stderr).into_owned(), is_found, copies, next.status.code().unwrap_or(-1), next_said, back))
        });
        let Some((by_itself, first_said, is_found, copies, next_code, next_said, back)) = seen else { continue };
        // (It is let go of by now.)
        let started = Instant::now();
        let text = loop {
            match std::fs::read_to_string(&file) {
                Ok(text) => break text,
                Err(_) if started.elapsed() < Duration::from_secs(5) => std::thread::sleep(Duration::from_millis(5)),
                Err(error) => break format!("(it is not there: {error})"),
            }
        };
        let there = kind.holds(&world, &text, &all);
        let whole: Vec<bool> = copies.iter().map(|(_, text)| kind.holds(&world, text, &all).is_ok_and(|has| has.len() == all.len())).collect();
        // (And afterwards all goes on: one more is recorded, and nothing of before is lost by that either.)
        let after = kind.record(&world, "after").output().unwrap();
        let with_after: Vec<&str> = all.iter().copied().chain(["after"]).collect();
        let at_last = std::fs::read_to_string(&file).map_err(|error| error.to_string()).and_then(|text| kind.holds(&world, &text, &with_after));
        let has_all = |found: &Result<Vec<String>, String>, n: usize| found.as_ref().is_ok_and(|has| has.len() == n);
        let names_it = copies.iter().all(|(name, _)| next_said.contains(name.as_str()));
        let is_kept = by_itself.is_none() && !is_found && whole == [true] && names_it && (kind.is_index || next_code != 0);
        let is_there = is_found && copies.is_empty() && next_code == 0;
        let nothing_lost = has_all(&there, all.len()) && has_all(&at_last, with_after.len());
        let is_good = match expected {
            "kept" => is_kept && nothing_lost,
            "found" => is_there && nothing_lost,
            "lost" => by_itself.is_none() && !is_found && copies.is_empty() && next_code == 0 && !nothing_lost,
            _ => true,
        };
        println!(
            "{} {}, {}: held for {} ms (caught in round {round}). The first ws: {}. Then the file was {}, and beside it: {} copies, whole and with all {} entries: {whole:?}. The next ws: exit {next_code}{}",
            if expected == "any" { "    " } else { ["FAIL", "PASS"][usize::from(is_good)] },
            world.program,
            words[5],
            held.as_millis(),
            by_itself.map_or("still at it, and killed".to_string(), |s| format!("ended by itself with {}: {}", s.code().unwrap_or(-1), clean(&first_said))),
            if is_found { "found" } else { "not found" },
            copies.len(),
            all.len(),
            if next_said.is_empty() { String::new() } else { format!("\n       | {}", clean(&next_said).replace('\n', "\n       | ")) },
        );
        if let Some(back) = back {
            println!("       put back while it is held still: {}", back.replace('\n', "\n       | "));
        }
        let kept = there.as_ref().map_or(0, |has| has.iter().filter(|name| before.contains(&name.as_str())).count());
        println!(
            "       {} once it was let go: {kept} of the 3 entries of before are in the file, and {there:?}; after one more was recorded (exit {}): {at_last:?}; beside it: {} copies",
            if kept == 3 { "NOTHING LOST:" } else { "ENTRIES LOST:" },
            after.status.code().unwrap_or(-1),
            kind.beside().len()
        );
        return is_good;
    }
    println!("FAIL {}: the new file was never caught", world.program);
    false
}

fn ended(words: &[String]) -> bool {
    let world = World::new(words);
    let seconds = Duration::from_secs(words[4].parse().unwrap());
    let ours: Vec<String> = (0..8).map(|n| format!("ended-{n}")).collect();
    let others: Vec<String> = (0..8).map(|n| format!("other-{n}")).collect();
    for name in ours.iter().chain(&others) {
        std::fs::create_dir_all(Path::new(&world.at(name)).join(".git")).unwrap();
    }
    // (The directories that a `ws` said it had recorded, and when: an entry of them has to be there from then on.)
    let known: Mutex<BTreeMap<String, String>> = Mutex::new(BTreeMap::new());
    let stop = AtomicBool::new(false);
    let refused: Mutex<Vec<String>> = Mutex::new(Vec::new());
    let clean = |text: &str| text.trim_end().replace(world.state.to_str().unwrap(), "<state>");
    let (mut tried, mut killed, mut not_at_once, mut with_copy, mut anew, mut lost, mut put_back) = (0, 0, 0, 0, 0, 0, 0);
    let mut lines = Vec::new();
    std::thread::scope(|scope| {
        scope.spawn(|| {
            for name in others.iter().cycle() {
                if stop.load(Ordering::Relaxed) {
                    break;
                }
                let ended = world.open(&world.at(name));
                if ended.code == 0 {
                    known.lock().unwrap().insert(name.clone(), ended.from);
                } else {
                    refused.lock().unwrap().push(clean(&ended.said));
                }
            }
        });
        let started = Instant::now();
        let mut random = 20_270_101_u64;
        for name in ours.iter().cycle() {
            if started.elapsed() > seconds {
                break;
            }
            tried += 1;
            random = random.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            let (from, before) = (now(), known.lock().unwrap().clone());
            // (This very process was started here, and only it is ended.)
            let mut one = world.command(&world.at(name)).stdout(Stdio::null()).stderr(Stdio::null()).spawn().unwrap();
            std::thread::sleep(Duration::from_micros((random >> 33) % 160_000));
            let by_itself = one.try_wait().unwrap();
            let _ = one.kill();
            one.wait().unwrap();
            killed += u32::from(by_itself.is_none());
            if by_itself.is_some_and(|status| status.success()) {
                known.lock().unwrap().insert(name.clone(), from);
            }
            let is_there = world.state.join("workspaces.json").symlink_metadata().is_ok();
            let copies = || left_in(&world.state).into_iter().filter(|name| name.starts_with(".workspaces.json.ws-tmp-")).count();
            not_at_once += u32::from(!is_there);
            with_copy += u32::from(!is_there && copies() > 0);
            let text = registry(&world.state).map(|(text, _)| text);
            let Ok(text) = text else {
                if !before.is_empty() {
                    // (It does not come up by itself: as a person would, who is told how to put the copy back.)
                    let said = world.open(&world.at(name)).said;
                    let sum = said.split_once("ws baseline put-back ").map(|(_, rest)| rest.chars().take_while(char::is_ascii_hexdigit).collect::<String>());
                    lines.push(format!("the registry was gone for 3 seconds: {}", clean(&said)));
                    if let Some(sum) = sum {
                        let like = world.command("");
                        let mut run = Command::new(like.get_program());
                        run.args(["baseline", "put-back", &sum]).env_clear().stdin(Stdio::null());
                        for (key, value) in like.get_envs() {
                            run.env(key, value.unwrap());
                        }
                        put_back += u32::from(run.output().unwrap().status.success());
                    }
                }
                continue;
            };
            match entries_of(&text) {
                Err(why) => {
                    lost += 1;
                    lines.push(why);
                }
                Ok(entries) => {
                    let gone: Vec<&String> = before.keys().filter(|name| !entries.iter().any(|(n, path, _)| short(n) == **name && *path == world.at(name))).collect();
                    if !gone.is_empty() {
                        lost += gone.len();
                        anew += 1;
                        lines.push(format!("{} of {} entries of before are not in the registry ({} are): {gone:?}", gone.len(), before.len(), entries.len()));
                        known.lock().unwrap().retain(|name, _| !gone.contains(&name));
                    }
                }
            }
        }
        stop.store(true, Ordering::Relaxed);
    });
    let refused = refused.into_inner().unwrap();
    for line in lines.iter().take(8) {
        println!("  {line}");
    }
    for line in refused.iter().take(4) {
        println!("  the other one was refused: {line}");
    }
    let left = left_in(&world.state);
    println!(
        "     {}: {tried} started, {killed} of them ended by us; the registry was not found right after it {not_at_once} times, {with_copy} of them with a file beside it; \
         {lost} entries lost in {anew} times; put back {put_back} times; the other ws was refused {} times; {} files left beside it at the end; {} directories known to be recorded",
        world.program,
        refused.len(),
        left.len(),
        known.lock().unwrap().len(),
    );
    true
}

fn main() {
    let words: Vec<String> = std::env::args().skip(1).collect();
    let is_good = match words[0].as_str() {
        "both" => both(&words[1..]),
        "grab" => grab(&words[1..]),
        "killed" => killed(&words[1..]),
        "ended" => ended(&words[1..]),
        other => panic!("{other}?"),
    };
    std::process::exit(i32::from(!is_good));
}
