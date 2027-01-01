//! The index of the dotfile baselines when its replacement was interrupted (0.3.1; the plan of the
//! registry correction): what E0 to E6 are for it, that no command changes a managed dotfile, its
//! source, the index or a stored content until a person has decided (also one from a session that
//! was open before, and also with `WS_BACKED_UP` and `WS_NO_BACKUP`), and the recovery.
//!
//! How a replacement is interrupted is in `interrupted.rs`. Where something has to happen while a
//! command runs, a stand-in does it at that moment (`between`, `between-at` in `support/wsfake.rs`):
//! the picker before it answers, or the program that a debug build runs once a backup is written
//! (`WS_DEBUG_RUN_AFTER_BACKUP`).

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::Duration;

#[path = "support/left.rs"]
mod left;
#[path = "support/worlds.rs"]
mod worlds;

use left::{Ended, all_of, left_for, recover, shells, the_command, what_is};
use worlds::World;
use ws::dotfiles::store::{IndexState, Store, sha};

const INDEX: &str = "baseline.json";
/// The index moved to the name of one that was to replace it.
const INTERRUPT: &str =
    "move-away\tstate/dotfiles/baseline.json\tstate/dotfiles/.baseline.json.ws-tmp-77\n";
/// The files that `agreed` records.
const RECORDED: [&str; 5] = [".both", ".new", ".rc", ".two", ".zshrc"];
const LOST: [&str; 2] = ["gone", "killed"];
/// `WS_BACKED_UP` and `WS_NO_BACKUP`, apart and together.
const OVERRIDES: [&[(&str, &str)]; 4] = [
    &[],
    &[("WS_BACKED_UP", "1")],
    &[("WS_NO_BACKUP", "1")],
    &[("WS_BACKED_UP", "1"), ("WS_NO_BACKUP", "1")],
];

/// What mise prints for the template: one line that the live file has and the repo's lacks.
const TEMPLATE_DIFF: &str =
    "--- ~/.zshrc\n+++ dotfiles/zshrc.tera\n@@ -1,3 +1,2 @@\n # me\n alias a=b\n-alias local=1\n";

struct Place {
    world: World,
    trap: PathBuf,
    /// A directory to add to `PATH`, where the machine's git is not linked into the world.
    git: Option<PathBuf>,
}

/// The one real program here: git, which merges (`git merge-file`). On Unix a link to it in the
/// world; on Windows, where it needs what lies beside it, its own directory.
fn real_git(world: &World) -> Option<PathBuf> {
    let name = format!("git{}", std::env::consts::EXE_SUFFIX);
    let path = std::env::var_os("PATH").unwrap_or_default();
    let dir = std::env::split_paths(&path)
        .find(|dir| dir.join(&name).is_file())
        .expect("git, for the merge");
    #[cfg(unix)]
    {
        let real = dir.join(&name).canonicalize().unwrap();
        std::os::unix::fs::symlink(real, world.root.join("bin").join(&name)).unwrap();
        None
    }
    #[cfg(windows)]
    {
        let _ = world;
        Some(dir)
    }
}

/// Five managed files (`FILES`, and a template) that agree with the repo and are recorded, and two edits that mise lists.
fn agreed(case: &str) -> Place {
    let world = World::build("index", case, &|world: &World| {
        world.write("only-world-path", "");
        for (source, live, text) in FILES {
            world.write(&format!("home/.config/mise/{source}"), text);
            world.write(&format!("home/{live}"), text);
        }
        world.write(
            "home/.config/mise/dotfiles/zshrc.tera",
            "# {{ vars.name }}\nalias a=b\n",
        );
        world.write("home/.zshrc", "# me\nalias a=b\n");
        world.write("home/.bashrc", "# mine\n");
        world.write("home/.profile", "# mine too\n");
        world.write("fake/diff.txt", TEMPLATE_DIFF);
        world.stand_in("ws-test-editor");
        world.stand_in("meanwhile");
    });
    let trap = world.stand_in("python-trap");
    let git = real_git(&world);
    let place = Place { world, trap, git };
    place.mise_says("applied");
    let ended = place.ws(&["baseline", "record"], &[]);
    assert!(ended.ok() && place.index().is_file(), "{ended:?}");
    place
}

const FILES: [(&str, &str, &str); 4] = [
    ("dotfiles/rc", ".rc", "one\n"),
    ("dotfiles/two", ".two", "two\n"),
    ("dotfiles/both", ".both", "a\nb\nc\nd\ne\n"),
    ("dotfiles/new", ".new", "new\n"),
];

/// `agreed`, and then one file edited here, one changed in the repo and here, and a template whose
/// live file has a line more.
fn edited(case: &str) -> Place {
    let place = agreed(case);
    place.world.write("home/.rc", "one\nlocal\n");
    place.world.write("home/.both", "A\nb\nc\nd\ne\n");
    place
        .world
        .write("home/.config/mise/dotfiles/both", "a\nb\nc\nd\nE\n");
    place
        .world
        .write("home/.zshrc", "# me\nalias a=b\nalias local=1\n");
    place.mise_says("differs");
    place
}

impl Place {
    fn dotfiles(&self) -> PathBuf {
        self.world.root.join("state").join("dotfiles")
    }

    fn index(&self) -> PathBuf {
        self.dotfiles().join(INDEX)
    }

    fn home(&self) -> String {
        self.world.home().to_str().unwrap().to_string()
    }

    fn mise_says(&self, state: &str) {
        let checkout = self.world.checkout();
        let config = checkout.join("config.toml");
        let entry = |source: &str, live: &str, mode: &str| {
            let source = checkout.join(source);
            serde_json::json!({
                "target": format!("~/{live}"), "source": source, "mode": mode, "state": state,
                "origin": {"config": config, "config_root": self.world.home(), "source": source},
            })
        };
        let mut files: Vec<_> = FILES
            .iter()
            .map(|(from, to, _)| entry(from, to, "copy"))
            .collect();
        files.push(entry("dotfiles/zshrc.tera", ".zshrc", "template"));
        let edit = |path: &str, kind: &str| {
            serde_json::json!({
                "path": path, "edit": kind, "state": "missing", "origin": {"config": config},
            })
        };
        let edits = [edit("~/.bashrc", "line"), edit("~/.profile", "block")];
        let said = serde_json::json!({"files": files, "edits": edits, "history": {}});
        self.world.write("fake/status.json", &said.to_string());
        self.world
            .write("home/.config/mise/config.toml", "[dotfiles]\n");
        self.world.write(
            "fake/mise.rules",
            "dot status --json\tstatus.json\t0\ndot diff\tdiff.txt\t0\n",
        );
    }

    fn command(&self, args: &[&str], more: &[(&str, &str)]) -> std::process::Command {
        let words: Vec<OsString> = args.iter().map(OsString::from).collect();
        let ws = Path::new(worlds::WS);
        let mut command = self.world.released_command(ws, &self.trap, "zsh", &words);
        for name in ["WS_BACKED_UP", "WS_NO_BACKUP", "WS_EDITOR"] {
            command.env_remove(name);
        }
        if let Some(git) = &self.git {
            let path = [self.world.root.join("bin"), git.clone()];
            command.env("PATH", std::env::join_paths(path).unwrap());
        }
        for (name, value) in more {
            command.env(name, value);
        }
        command
    }

    fn ws(&self, args: &[&str], more: &[(&str, &str)]) -> Ended {
        left::start(self.command(args, more), "").finish()
    }

    /// `ws reconcile` with a person at it: the picker chooses `pick`, and `typed` is what is typed.
    fn session(&self, pick: &str, typed: &str, more: &[(&str, &str)]) -> Ended {
        self.world.person(&[pick], typed);
        left::start(self.command(&["reconcile"], more), typed).finish()
    }

    /// The index is gone, and what was to replace it lies beside it.
    fn interrupt(&self) -> PathBuf {
        let left = self.dotfiles().join(".baseline.json.ws-tmp-77");
        std::fs::rename(self.index(), &left).unwrap();
        left
    }

    /// Everything that no command may change now: the home (the checkout is in it), the stored
    /// contents, and which indexes there are.
    fn everything(&self) -> BTreeMap<PathBuf, String> {
        let mut all = all_of(&self.world.home());
        all.extend(all_of(&self.dotfiles()));
        all.retain(|path, _| !path.starts_with(self.dotfiles().join("backups")));
        all
    }

    /// One managed file that has nothing to do with anything here is enough for the check of an apply not to run: there
    /// is a directory in its place. What mise manages is known all the same.
    fn cannot_be_checked(&self) {
        let at = self.world.home().join(".two");
        std::fs::remove_file(&at).unwrap();
        std::fs::create_dir(&at).unwrap();
    }

    /// The calls to mise that would change something.
    fn changes_by_mise(&self) -> Vec<String> {
        let calls = std::fs::read_to_string(self.world.root.join("fake/mise.calls"));
        let calls = calls.unwrap_or_default().replace('\t', " ");
        let changing = [
            "dot apply",
            "dot add",
            "dot edit",
            "bootstrap",
            "run update",
        ];
        calls
            .lines()
            .filter(|line| changing.iter().any(|what| line.contains(what)))
            .map(str::to_string)
            .collect()
    }

    /// How many times mise was asked `what`.
    fn asked(&self, what: &str) -> usize {
        let calls = std::fs::read_to_string(self.world.root.join("fake/mise.calls"));
        let calls = calls.unwrap_or_default().replace('\t', " ");
        calls.lines().filter(|line| line.contains(what)).count()
    }

    fn was_started(&self, name: &str) -> bool {
        self.world
            .root
            .join("fake")
            .join(format!("{name}.calls"))
            .exists()
    }

    fn blobs(&self) -> Vec<String> {
        let blobs = std::fs::read_dir(self.dotfiles().join("blobs")).unwrap();
        let mut names: Vec<String> = blobs
            .map(|entry| entry.unwrap().file_name().to_str().unwrap().to_string())
            .collect();
        names.sort();
        names
    }
}

fn records(index: &Path) -> Vec<String> {
    let doc: serde_json::Value = serde_json::from_slice(&std::fs::read(index).unwrap()).unwrap();
    let mut keys: Vec<String> = doc["files"].as_object().unwrap().keys().cloned().collect();
    keys.sort();
    keys
}

fn says_interrupted(ended: &Ended, left: &Path) {
    assert!(ended.err.contains("of the baseline index"), "{ended:?}");
    assert!(ended.err.contains(&left.display().to_string()), "{ended:?}");
}

// --- E2 to E6 ---------------------------------------------------------------------------------

/// E2, for the index: the old one stays, and no other file is left. The hook after an apply ends
/// with 0 whatever happens.
#[test]
fn e2_the_replacement_fails_and_the_old_index_stays() {
    let place = agreed("e2");
    place.world.write("home/.new", "newer\n");
    place
        .world
        .write("home/.config/mise/dotfiles/new", "newer\n");
    let before = what_is(&place.index());
    let refused = [("WS_DEBUG_REPLACE", "refused:baseline.json")];
    let ended = place.ws(&["baseline", "record"], &refused);
    assert_eq!(ended.code, Some(0), "{ended:?}");
    assert!(ended.err.contains("baselines not saved"), "{ended:?}");
    assert_eq!(what_is(&place.index()), before);
    assert_eq!(left_for(&place.dotfiles(), INDEX), Vec::<PathBuf>::new());
}

/// A writer whose replacement leaves the name gone for a moment, and what `baseline status` said in
/// that moment.
fn while_it_is_gone(case: &str) -> (Place, Ended, Ended) {
    let place = agreed(case);
    place.world.write("home/.new", "newer\n");
    place
        .world
        .write("home/.config/mise/dotfiles/new", "newer\n");
    let late = [("WS_DEBUG_REPLACE", "late:baseline.json")];
    let mut writer = left::start(place.command(&["baseline", "record"], &late), "");
    while place.index().exists() {
        assert!(writer.child.try_wait().unwrap().is_none(), "nothing went");
        std::thread::sleep(Duration::from_micros(200));
    }
    let reader = place.ws(&["baseline", "status"], &[]);
    (place, writer.finish(), reader)
}

/// E3: the writer ends well.
#[test]
fn e3_the_index_is_gone_for_a_moment() {
    let (place, writer, _) = while_it_is_gone("e3");
    assert!(writer.ok() && writer.err.is_empty(), "{writer:?}");
    assert_eq!(records(&place.index()), RECORDED);
    assert_eq!(left_for(&place.dotfiles(), INDEX), Vec::<PathBuf>::new());
}

/// A reader in that moment waits for the writer, and says and shows what it always does.
#[test]
fn a_reader_while_the_index_is_gone_for_a_moment() {
    let (_place, _, reader) = while_it_is_gone("e3-reader");
    assert_eq!(reader.err, "", "{reader:?}");
    assert!(reader.out.contains("5 file(s) recorded"), "{reader:?}");
}

/// E4 and E5: the new index is kept, with every record; the next `record` begins no other, and no
/// stored content is removed.
#[test]
fn e4_e5_the_new_index_is_kept_and_no_other_is_begun() {
    let mut wrong = Vec::new();
    for how in LOST {
        let held = std::panic::catch_unwind(|| {
            let place = agreed(&format!("e4-{how}"));
            place.world.write("home/.new", "newer\n");
            place
                .world
                .write("home/.config/mise/dotfiles/new", "newer\n");
            let how_so = format!("{how}:{INDEX}");
            let first = place.ws(&["baseline", "record"], &[("WS_DEBUG_REPLACE", &how_so)]);
            assert!(!place.index().exists(), "{first:?}");
            // (The next one, first: it must begin no other index, whatever became of this one.)
            let blobs = place.blobs();
            place.world.write("home/.two", "two, edited\n");
            let next = place.ws(&["baseline", "record"], &[]);
            assert_eq!(next.code, Some(0), "{next:?}");
            assert!(!place.index().exists(), "another index was begun: {next:?}");
            assert_eq!(
                place.blobs(),
                blobs,
                "a stored content was removed: {next:?}"
            );
            assert!(next.err.contains("nothing was recorded"), "{next:?}");
            let left = left_for(&place.dotfiles(), INDEX);
            assert_eq!(left.len(), 1, "the new index is lost: {first:?}");
            says_interrupted(&next, &left[0]);
            assert_eq!(records(&left[0]), RECORDED);
            if how == "gone" {
                assert_eq!(first.code, Some(0), "{first:?}");
                let kept = format!("what was to replace it is kept: {}", left[0].display());
                assert!(first.err.contains(&kept), "{first:?}");
            }
        });
        if held.is_err() {
            wrong.push(how);
        }
    }
    assert!(wrong.is_empty(), "these do not hold: {wrong:?}");
}

/// E6: what only looks goes on, with the status it had, and says so.
#[test]
fn e6_what_only_looks_goes_on_and_says_so() {
    let place = edited("e6");
    let looks: [&[&str]; 7] = [
        &["baseline", "status"],
        &["reconcile", "--list"],
        &["reconcile", "--json"],
        &["reconcile", "--backups"],
        &["reconcile"],
        &["status"],
        &["diff"],
    ];
    let whole = looks.map(|args| place.ws(args, &[]));
    let left = place.interrupt();
    let before = place.everything();
    for (args, whole) in looks.iter().zip(whole) {
        let ended = place.ws(args, &[]);
        assert_eq!(ended.code, whole.code, "{args:?}: {ended:?}");
        // (`status` and `diff` are mise's own.)
        if ["baseline", "reconcile"].contains(&args[0]) {
            says_interrupted(&ended, &left);
        }
        assert!(
            !ended.out.is_empty() || whole.out.is_empty(),
            "{args:?}: {ended:?}"
        );
    }
    assert_eq!(place.everything(), before);
    assert_eq!(place.changes_by_mise(), Vec::<String>::new());
}

/// A new host has neither: nothing is said, and the first record makes the index.
#[test]
fn a_new_host_is_as_before() {
    let place = agreed("new");
    std::fs::remove_dir_all(place.dotfiles()).unwrap();
    let ended = place.ws(&["baseline", "status"], &[]);
    assert_eq!((ended.code, ended.err.as_str()), (Some(0), ""), "{ended:?}");
    let ended = place.ws(&["baseline", "record"], &[]);
    assert_eq!((ended.code, ended.err.as_str()), (Some(0), ""), "{ended:?}");
    assert_eq!(records(&place.index()), RECORDED);
}

// --- C2: nothing is changed until a person has decided --------------------------------------------

/// The hook before an apply stops it, with either variable or both. Beside an index that is there
/// each of them does what it always did.
#[test]
fn the_hook_before_an_apply_stops_it_whatever_is_set() {
    let place = edited("snapshot");
    let healthy = OVERRIDES.map(|more| {
        let ended = place.ws(&["baseline", "snapshot"], more);
        assert_eq!(ended.code, Some(0), "{more:?}: {ended:?}");
        assert_eq!(ended.err, "", "{more:?}");
        ended.out
    });
    assert!(healthy[0].contains("backed up") && healthy[2].contains("backed up"));
    assert_eq!((healthy[1].as_str(), healthy[3].as_str()), ("", ""));
    let left = place.interrupt();
    let before = place.everything();
    let mut wrong = Vec::new();
    for more in OVERRIDES {
        let ended = place.ws(&["baseline", "snapshot"], more);
        let is_said = ended.err.contains("PRE-APPLY CHECK FAILED")
            && ended.err.contains(&left.display().to_string());
        if ended.code != Some(3) || !is_said {
            println!("{more:?}: {ended:?}");
            wrong.push(more);
        }
    }
    assert!(wrong.is_empty(), "these let the apply go ahead: {wrong:?}");
    assert_eq!(place.everything(), before);
}

/// The same through the hook as mise starts it, which is how `ws update` and every other apply
/// reach it: the wrapper as it is released, with a mise that says where the pinned `ws` is.
#[test]
fn the_released_hook_wrapper_stops_the_apply() {
    let place = edited("wrapper");
    let pinned = place.world.root.join("pinned");
    std::fs::create_dir(&pinned).unwrap();
    let ws = pinned.join(if cfg!(windows) { "ws.exe" } else { "ws" });
    std::fs::copy(worlds::WS, &ws).unwrap();
    place
        .world
        .write("fake/where.txt", &format!("{}\n", pinned.display()));
    place.world.write(
        "fake/mise.rules",
        "where github:ArrushC/workstation\twhere.txt\t0\ndot status --json\tstatus.json\t0\n",
    );
    let hooks = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("src")
        .join("hooks");
    let hook = |more: &[(&str, &str)]| {
        let given = place.command(&["baseline", "snapshot"], more);
        let mut command = std::process::Command::new(shells().last().unwrap());
        if cfg!(windows) {
            command.args([
                "-NoProfile",
                "-NonInteractive",
                "-ExecutionPolicy",
                "Bypass",
                "-File",
            ]);
            command.arg(hooks.join("ws-dotfiles-snapshot.ps1"));
        } else {
            command = std::process::Command::new("/bin/bash");
            command.arg(hooks.join("dotfiles-snapshot"));
        }
        command.current_dir(given.get_current_dir().unwrap());
        for (name, value) in given.get_envs() {
            match value {
                Some(value) => command.env(name, value),
                None => command.env_remove(name),
            };
        }
        left::start(command, "").finish()
    };
    for more in OVERRIDES {
        let ended = hook(more);
        assert_eq!(
            ended.code,
            Some(0),
            "beside a whole index: {more:?}: {ended:?}"
        );
    }
    place.interrupt();
    let mut wrong = Vec::new();
    for more in OVERRIDES {
        let ended = hook(more);
        if ended.code != Some(3) {
            println!("{more:?}: {ended:?}");
            wrong.push(more);
        }
    }
    assert!(wrong.is_empty(), "these let the apply go ahead: {wrong:?}");
}

/// `ws apply` stops before mise is started, whatever is set.
#[test]
fn an_apply_stops_whatever_is_set() {
    let place = agreed("apply");
    for (n, more) in OVERRIDES.iter().enumerate() {
        let ended = place.ws(&["apply"], more);
        assert!(ended.ok(), "beside a whole index: {ended:?}");
        assert_eq!(place.changes_by_mise().len(), n + 1);
    }
    let left = place.interrupt();
    let before = (place.everything(), place.changes_by_mise());
    let mut wrong = Vec::new();
    for more in OVERRIDES {
        let ended = place.ws(&["apply"], more);
        let is_said = ended.err.contains(&left.display().to_string())
            && ended.err.contains("nothing applied");
        if ended.code != Some(1) || !is_said {
            println!("{more:?}: {ended:?}");
            wrong.push(more);
        }
    }
    assert!(wrong.is_empty(), "these went ahead: {wrong:?}");
    assert_eq!((place.everything(), place.changes_by_mise()), before);
}

/// Nor where its own check cannot run (then `WS_NO_BACKUP=1` lets an apply go ahead, as a rule), and
/// not where the index goes only after `ws apply` has begun: it looks again right before mise is
/// started.
#[test]
fn an_apply_stops_where_its_check_says_nothing_and_where_the_index_goes_later() {
    let no_backup = [("WS_NO_BACKUP", "1")];
    let place = agreed("apply-blind");
    place.cannot_be_checked();
    let ended = place.ws(&["apply"], &no_backup);
    assert!(ended.ok(), "as a rule it goes ahead: {ended:?}");
    assert_eq!(place.changes_by_mise().len(), 1);
    let left = place.interrupt();
    let asked = place.asked("dot status");
    for more in OVERRIDES {
        let ended = place.ws(&["apply"], more);
        assert_eq!(ended.code, Some(1), "{more:?}: {ended:?}");
        says_interrupted(&ended, &left);
        assert_eq!(place.changes_by_mise().len(), 1, "{more:?}: it was applied");
        // (Before anything is asked, and with no word of a check that could be done without.)
        assert_eq!(place.asked("dot status"), asked, "{more:?}: {ended:?}");
        assert!(!ended.err.contains("WS_NO_BACKUP=1"), "{more:?}: {ended:?}");
    }

    // (And both at once: mise gives no answer, and the index is interrupted. That is said first and by itself. Once it is
    // put back, the other one is still there, and neither was a way past the other.)
    place.world.write("fake/status.json", "no answer");
    for is_back in [false, true] {
        if is_back {
            std::fs::rename(&left, place.index()).unwrap();
        }
        for more in OVERRIDES {
            for (args, code) in [(&["baseline", "snapshot"][..], 3), (&["apply"], 1)] {
                let ended = place.ws(args, more);
                assert_eq!(ended.code, Some(code), "{more:?}: {ended:?}");
                assert_eq!(ended.err.contains(UNKNOWN), is_back, "{more:?}: {ended:?}");
                if !is_back {
                    says_interrupted(&ended, &left);
                }
            }
        }
        assert_eq!(place.changes_by_mise().len(), 1, "it was applied");
    }

    for more in OVERRIDES {
        let place = agreed("apply-later");
        place.world.write("fake/mise.between", INTERRUPT);
        let nth = format!("dot status\t{}\n", place.asked("dot status") + 1);
        place.world.write("fake/mise.between-at", &nth);
        place.world.write(
            "fake/mise.between-count",
            &place.asked("dot status").to_string(),
        );
        let ended = place.ws(&["apply"], more);
        assert!(!place.index().exists(), "not interrupted: {ended:?}");
        assert_eq!(ended.code, Some(1), "{more:?}: {ended:?}");
        assert!(ended.err.contains("nothing applied"), "{ended:?}");
        assert_eq!(place.changes_by_mise(), Vec::<String>::new(), "{more:?}");
    }

    // (So it is where the check cannot run, and the index goes while the sources are looked at.)
    let place = agreed("apply-blind-later");
    place.cannot_be_checked();
    while_mise_answers(&place, &[(STATUS, 2, INTERRUPT)]);
    let ended = place.ws(&["apply"], &no_backup);
    assert!(!place.index().exists(), "not interrupted: {ended:?}");
    assert_eq!(ended.code, Some(1), "{ended:?}");
    assert!(ended.err.contains("nothing applied"), "{ended:?}");
    assert_eq!(place.changes_by_mise(), Vec::<String>::new());
}

/// Beside a damaged index each variable does what it did: with one nothing is backed up, and
/// the other lets the apply go ahead after a backup. (That it is damaged is said by both.)
#[test]
fn beside_a_damaged_index_the_two_variables_are_as_before() {
    let place = edited("damaged");
    std::fs::write(place.index(), b"{").unwrap();
    for more in [OVERRIDES[1], OVERRIDES[3]] {
        let ended = place.ws(&["baseline", "snapshot"], more);
        let said = (ended.code, ended.out.as_str(), ended.err.lines().count());
        assert_eq!(said, (Some(0), "", 1), "{more:?}: {ended:?}");
        assert!(ended.err.contains("can't be used"), "{more:?}: {ended:?}");
    }
    for more in [OVERRIDES[0], OVERRIDES[2]] {
        let ended = place.ws(&["baseline", "snapshot"], more);
        assert_eq!(ended.code, Some(0), "{more:?}: {ended:?}");
        assert!(ended.out.contains("backed up"), "{more:?}: {ended:?}");
        assert!(ended.err.contains("can't be used"), "{more:?}: {ended:?}");
    }
    let ended = place.ws(&["record"], &[]);
    assert_eq!((ended.code, ended.err.as_str()), (Some(0), ""), "{ended:?}");
}

/// `ws record` and `ws edit` are mise's own commands that write in the checkout: neither is started.
/// Their help is, and the preview, which writes nothing; and beside a whole index each is started as
/// before. (A word after `--` is a file's name, whatever it looks like.)
#[test]
fn record_and_edit_are_not_started() {
    let place = edited("record");
    let changing: [&[&str]; 4] = [
        &["record"],
        &["record", "--", "--dry-run"],
        &["edit", "~/.rc"],
        &["edit", "--apply", "~/.rc"],
    ];
    for (n, args) in changing.iter().enumerate() {
        let ended = place.ws(args, &[]);
        assert_eq!(
            (ended.code, ended.err.as_str()),
            (Some(0), ""),
            "{args:?}: {ended:?}"
        );
        assert_eq!(place.changes_by_mise().len(), n + 1, "{args:?}");
    }
    let left = place.interrupt();
    let (everything, before) = (place.everything(), place.changes_by_mise());
    let mut wrong = Vec::new();
    for args in changing {
        for more in OVERRIDES {
            let ended = place.ws(args, more);
            let is_said = ended.err.contains(&left.display().to_string())
                && ended.err.contains("nothing was changed");
            if ended.code != Some(1) || !is_said || place.changes_by_mise() != before {
                println!("{args:?} {more:?}: {ended:?}");
                wrong.push(args);
            }
        }
    }
    assert!(wrong.is_empty(), "these went ahead: {wrong:?}");
    for args in [
        &["record", "--help"][..],
        &["record", "--dry-run"],
        &["record", "-n"],
        &["edit", "-h"],
    ] {
        let ended = place.ws(args, &[]);
        assert_eq!(
            (ended.code, ended.err.as_str()),
            (Some(0), ""),
            "{args:?}: {ended:?}"
        );
    }
    assert_eq!(place.everything(), everything);
}

/// `ws update` begins as before: what it pulls is not for the index to decide. Its apply is stopped
/// by the hook (`the_released_hook_wrapper_stops_the_apply`).
#[test]
fn an_update_begins_as_before() {
    let place = agreed("update");
    place.interrupt();
    let ended = place.ws(&["update"], &[]);
    assert_eq!((ended.code, ended.err.as_str()), (Some(0), ""), "{ended:?}");
    assert_eq!(place.changes_by_mise().len(), 1);
}

/// `ws reconcile` with something to do refuses before it asks, and with a person at it before the
/// picker.
#[test]
fn a_reconcile_refuses() {
    let place = edited("reconcile");
    let left = place.interrupt();
    let before = place.everything();
    let mut wrong = Vec::new();
    for args in [
        &["reconcile", "--record", "~/.rc", "--yes"][..],
        &["reconcile", "--apply", "~/.rc", "--yes"],
        &["reconcile", "--apply", "~/.zshrc", "--yes"],
        &["reconcile", "--merge", "~/.both", "--yes"],
    ] {
        let ended = place.ws(args, &[]);
        let is_said = ended.err.contains(&left.display().to_string())
            && ended.err.contains("nothing was changed");
        if ended.code == Some(0) || !is_said || place.everything() != before {
            println!("{args:?}: {ended:?}");
            wrong.push(args.join(" "));
        }
    }
    let ended = place.session("~/.rc", "", &[]);
    if ended.code == Some(0) || place.was_started("fzf") {
        println!("with a person at it: {ended:?}");
        wrong.push("with a person at it".to_string());
    }
    assert!(wrong.is_empty(), "these went ahead: {wrong:?}");
    assert_eq!(place.everything(), before);
    assert_eq!(place.changes_by_mise(), Vec::<String>::new());
}

/// Each way in which an open session changes something, or opens an editor for it: the row that is
/// picked, and what is typed.
const FROM_A_SESSION: [(&str, &str, &str); 10] = [
    ("record a file", "!key:alt-r:~/.rc", "y\n\n"),
    ("apply a file", "!key:alt-a:~/.rc", "y\n\n"),
    ("merge a file", "!key:alt-m:~/.both", "y\n\n"),
    ("apply a template", "!key:alt-a:~/.zshrc", "y\n\n"),
    ("edit a file", "!key:alt-e:~/.rc", ""),
    ("edit a template", "!key:alt-e:~/.zshrc", ""),
    ("apply a line", "!key::~/.bashrc", "a\n"),
    ("apply a block", "!key::~/.profile", "a\n"),
    ("edit a line's declaration", "!key::~/.bashrc", "e\n"),
    ("edit a block's declaration", "!key::~/.profile", "e\n"),
];

/// Whether anything was changed or could be: the files, mise asked to change one, an editor.
fn acted(place: &Place, before: &BTreeMap<PathBuf, String>) -> bool {
    let files = |all: &BTreeMap<PathBuf, String>| -> BTreeMap<PathBuf, String> {
        let home = place.world.home();
        let of_home = all.iter().filter(|(path, _)| path.starts_with(&home));
        of_home
            .map(|(path, what)| (path.clone(), what.clone()))
            .collect()
    };
    files(&place.everything()) != files(before)
        || !place.changes_by_mise().is_empty()
        || place.was_started("ws-test-editor")
}

fn session(
    case: &str,
    what: &str,
    pick: &str,
    typed: &str,
    more: &[(&str, &str)],
    steps: Option<&str>,
) -> (Place, Ended, bool) {
    let place = edited(&format!("{case}-{}", what.replace([' ', '\''], "-")));
    if let Some(who) = steps {
        place.world.write(&format!("fake/{who}.between"), INTERRUPT);
        if who == "meanwhile" {
            place.world.write("fake/meanwhile.between-at", "\t1\n");
        }
    }
    let before = place.everything();
    let ended = place.session(pick, typed, more);
    let acted = acted(&place, &before);
    (place, ended, acted)
}

/// A session that was open before the interruption: a look when it began is not enough. The index
/// goes while the picker is up, and whatever is then chosen changes nothing and opens nothing, and
/// nothing is backed up for it.
/// (Without the interruption each of these does act: that is shown first.)
#[test]
fn a_session_that_was_open_before_refuses_each_action() {
    let mut wrong = Vec::new();
    for (what, pick, typed) in FROM_A_SESSION {
        let (_, ended, acts) = session("whole", what, pick, typed, &[], None);
        assert!(
            acts,
            "{what}: it does nothing even beside a whole index: {ended:?}"
        );
        let (place, ended, acts) = session("picked", what, pick, typed, &[], Some("fzf"));
        assert!(
            !place.index().exists(),
            "{what}: not interrupted: {ended:?}"
        );
        let left = left_for(&place.dotfiles(), INDEX);
        let is_said = left.len() == 1 && ended.err.contains(&left[0].display().to_string());
        let is_backed_up = place.dotfiles().join("backups").exists();
        if acts || !is_said || is_backed_up {
            println!("{what}: acted: {acts}; backed up: {is_backed_up}; {ended:?}");
            wrong.push(what);
        }
    }
    assert!(wrong.is_empty(), "these went ahead: {wrong:?}");
}

/// Later still: the index goes while the backup is written, after every earlier look. The last look
/// is right before the change.
#[test]
fn the_last_look_is_right_before_the_change() {
    let mut wrong = Vec::new();
    for (what, pick, typed) in FROM_A_SESSION {
        if what.starts_with("edit") {
            continue; // (nothing is backed up: there is no such moment)
        }
        let run = std::env::consts::EXE_SUFFIX;
        let probe = edited("probe");
        let program = |place: &Place| place.world.root.join("bin").join(format!("meanwhile{run}"));
        assert!(program(&probe).exists());
        let place = edited(&format!("last-{}", what.replace([' ', '\''], "-")));
        place.world.write("fake/meanwhile.between", INTERRUPT);
        place.world.write("fake/meanwhile.between-at", "\t1\n");
        let before = place.everything();
        let run = program(&place).to_str().unwrap().to_string();
        let ended = place.session(pick, typed, &[("WS_DEBUG_RUN_AFTER_BACKUP", &run)]);
        assert!(
            place.was_started("meanwhile"),
            "{what}: no backup was written: {ended:?}"
        );
        if acted(&place, &before) || !ended.err.contains("interrupted") {
            println!("{what}: {ended:?}");
            wrong.push(what);
        }
    }
    // And without a session: one file named on the command line.
    let place = edited("last-direct");
    place.world.write("fake/meanwhile.between", INTERRUPT);
    place.world.write("fake/meanwhile.between-at", "\t1\n");
    let before = place.everything();
    let run = place
        .world
        .root
        .join("bin")
        .join(format!("meanwhile{}", std::env::consts::EXE_SUFFIX));
    let run = [("WS_DEBUG_RUN_AFTER_BACKUP", run.to_str().unwrap())];
    let ended = place.ws(&["reconcile", "--apply", "~/.rc", "--yes"], &run);
    assert!(
        place.was_started("meanwhile"),
        "no backup was written: {ended:?}"
    );
    if acted(&place, &before) || ended.code == Some(0) {
        println!("one file: {ended:?}");
        wrong.push("one file on the command line");
    }
    assert!(wrong.is_empty(), "these went ahead: {wrong:?}");
}

/// A dotfile whose own replacement fails, while a merge is written: the message says that it is gone
/// and where the merged one is, and the backup of the one before is named as it was.
#[test]
fn a_dotfile_whose_replacement_fails_is_not_lost_in_silence() {
    let place = edited("dotfile");
    // (The file itself, by where it is: its backup has the same name.)
    let world = place.world.root.file_name().unwrap().to_str().unwrap();
    let gone = format!("gone:{world}/home/.both");
    let gone = [("WS_DEBUG_REPLACE", gone.as_str())];
    let ended = place.ws(&["reconcile", "--merge", "~/.both", "--yes"], &gone);
    assert_eq!(ended.code, Some(1), "{ended:?}");
    let kept = place.dotfiles().join("kept");
    assert!(kept.is_dir(), "the merged file is lost: {ended:?}");
    let left = left_for(&kept, ".both");
    assert_eq!(left.len(), 1, "the merged file is lost: {ended:?}");
    assert_eq!(std::fs::read(&left[0]).unwrap(), b"A\nb\nc\nd\nE\n");
    assert!(ended.err.contains("it is not there now"), "{ended:?}");
    assert!(
        ended.err.contains(&left[0].display().to_string()),
        "{ended:?}"
    );
    assert!(ended.out.contains("restore:"), "{ended:?}");
}

/// Nothing is left in a directory that mise deploys from or records from, which would take it for a
/// file of its own: what is kept after a failure is in the state directory, for its owner alone, and
/// what a killed `ws` leaves of a file in the repo is at the checkout's root.
#[test]
fn what_is_kept_of_a_dotfile_is_in_no_managed_directory() {
    let entries = |dir: &Path| -> Vec<String> {
        let all = std::fs::read_dir(dir).into_iter().flatten();
        let names = all.map(|entry| entry.unwrap().file_name().to_str().unwrap().to_string());
        names.filter(|name| name.contains(".ws-tmp-")).collect()
    };
    for (how, side) in [("gone", "repo"), ("gone", "live"), ("killed", "repo")] {
        let place = edited(&format!("managed-{how}-{side}"));
        let world = place.world.root.file_name().unwrap().to_str().unwrap();
        // (The file itself, by where it is: its backup has the same name.)
        let file = match side {
            "repo" => "mise/dotfiles/both".to_string(),
            _ => format!("{world}/home/.both"),
        };
        let fails = [("WS_DEBUG_REPLACE", &*format!("{how}:{file}"))];
        let ended = place.ws(&["reconcile", "--merge", "~/.both", "--yes"], &fails);
        assert!(!ended.ok(), "{ended:?}");
        let checkout = place.world.checkout();
        for managed in [place.world.home(), checkout.join("dotfiles")] {
            assert_eq!(
                entries(&managed),
                [""; 0],
                "{how}, {side}: {managed:?}: {ended:?}"
            );
        }
        let kept = place.dotfiles().join("kept");
        let (at_the_root, aside) = (entries(&checkout), entries(&kept));
        assert_eq!(at_the_root.len(), usize::from(how == "killed"), "{ended:?}");
        assert_eq!(aside.len(), usize::from(how == "gone"), "{ended:?}");
        let left = match aside.first() {
            Some(name) => kept.join(name),
            None => checkout.join(&at_the_root[0]),
        };
        assert_eq!(std::fs::read(&left).unwrap(), b"A\nb\nc\nd\nE\n");
        if how == "gone" {
            assert!(ended.err.contains(&left.display().to_string()), "{ended:?}");
        }
        #[cfg(unix)]
        if how == "gone" {
            use std::os::unix::fs::PermissionsExt;
            let mode = kept.metadata().unwrap().permissions().mode();
            assert_eq!(mode & 0o7777, 0o700);
        }
    }
}

/// A directory that mise deploys and records whole (`~/d`), as mise lists it, beside the other files.
fn with_a_directory(case: &str) -> Place {
    let place = edited(case);
    let world = &place.world;
    for at in ["home/d/a", "home/.config/mise/dotfiles/d/a"] {
        world.write(at, "a\nb\nc\nd\ne\n");
    }
    let said = std::fs::read(world.root.join("fake/status.json")).unwrap();
    let mut said: serde_json::Value = serde_json::from_slice(&said).unwrap();
    let source = world.checkout().join("dotfiles").join("d");
    let config = world.checkout().join("config.toml");
    said["files"]
        .as_array_mut()
        .unwrap()
        .push(serde_json::json!({
            "target": "~/d", "source": source, "mode": "copy", "state": "differs",
            "origin": {"config": config, "config_root": world.home(), "source": source},
        }));
    world.write("fake/status.json", &said.to_string());
    place
}

/// The state directory lies in a directory that mise copies whole, on either side, or in the checkout, or a link
/// leads there: also a link that is an entry, and also where nothing of it is there yet. The copies of private
/// files in it would be taken for dotfiles. No command puts one there or changes a file, and that is said;
/// what only looks goes on, and records nothing.
#[test]
fn a_state_directory_in_what_mise_copies_is_not_used() {
    let mut wrong = Vec::new();
    for (inside, by_a_link) in [
        ("home/d", false),
        ("home/.config/mise/dotfiles/d", false),
        ("home/d", true),
        ("home/.config/mise/dotfiles/d", true),
        ("home/.config/mise", false),
        ("home/linked", false),
    ] {
        for is_first in [true, false] {
            let name = format!(
                "inside-{}-{by_a_link}-{is_first}",
                inside.replace(['/', '.'], "-")
            );
            let place = with_a_directory(&name);
            let root = &place.world.root;
            // (`~/linked` is an entry that is a link into the checkout: mise makes it so.)
            let source = place.world.checkout().join("dotfiles").join("linked");
            std::fs::create_dir(&source).unwrap();
            left::link_to_directory(&root.join("home").join("linked"), &source);
            let mut state = root.join(inside).join("ws").join("state");
            if by_a_link {
                left::link_to_directory(&root.join("by-a-link"), &root.join(inside));
                state = root.join("by-a-link").join("ws").join("state");
            }
            if !is_first {
                std::fs::create_dir_all(state.join("dotfiles")).unwrap();
            }
            let before = place.everything();
            let set = [("WS_STATE_DIR", state.to_str().unwrap())];
            for (args, more, code, words) in [
                (
                    &["baseline", "snapshot"][..],
                    None,
                    3,
                    "couldn't copy ~/.rc",
                ),
                (&["baseline", "record"], None, 0, "not recorded"),
                (
                    &["reconcile", "--record", "~/.rc", "--yes"],
                    None,
                    1,
                    "nothing was changed",
                ),
                (
                    &["reconcile", "--apply", "~/.rc", "--yes"],
                    None,
                    1,
                    "nothing was changed",
                ),
                (
                    &["reconcile", "--merge", "~/.both", "--yes"],
                    None,
                    1,
                    "nothing was changed",
                ),
                (
                    &["baseline", "snapshot"],
                    Some("WS_NO_BACKUP"),
                    0,
                    "without a backup",
                ),
            ] {
                let mut set = set.to_vec();
                set.extend(more.map(|name| (name, "1")));
                let ended = place.ws(args, &set);
                let is_said = ended.err.contains("would keep copies of private files")
                    && ended.err.contains(words);
                if ended.code != Some(code) || !is_said || place.everything() != before {
                    println!("{name}: {args:?} {more:?}: {:?} {}", ended.code, ended.err);
                    wrong.push(format!("{name}: {}", args.join(" ")));
                }
            }
            let listed = place.ws(&["reconcile", "--list"], &set);
            assert!(listed.ok() && listed.out.contains(".rc"), "{listed:?}");
            assert!(listed.err.contains("nothing is recorded"), "{listed:?}");
            let ended = place.session("!key:alt-a:~/.rc", "y\n\n", &set);
            assert!(!ended.ok() && !place.was_started("fzf"), "{ended:?}");
            if place.everything() != before {
                println!("{name}: changed after all");
                wrong.push(name);
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:?}");
}

/// The same where nothing says so but the entry itself: its source is in another repository, it is a link that
/// leads to one (there, or not made yet), or the place is written in another way than the entry, of which
/// nothing is there yet.
#[test]
fn nor_in_another_repository_or_under_another_spelling() {
    let mut wrong = Vec::new();
    for (what, target, mode, source, state) in [
        ("source", "~/other", "copy", "elsewhere/d", "elsewhere/d/s"),
        (
            "link",
            "~/linked",
            "symlink",
            "elsewhere/l",
            "home/linked/s",
        ),
        (
            "link first",
            "~/linked",
            "symlink",
            "elsewhere/l",
            "home/linked/s",
        ),
        (
            "link source",
            "~/linked",
            "symlink",
            "elsewhere/l",
            "elsewhere/l/s",
        ),
        (
            "track",
            "~/tracked",
            "track",
            "elsewhere/t",
            "home/tracked/s",
        ),
        #[cfg(unix)]
        (
            "back",
            "~/d",
            "copy",
            "home/.config/mise/dotfiles/d",
            "home/new/../.config/mise/s",
        ),
        // (On Linux they are two directories, unless the disk is one of Windows: that is not told apart.)
        (
            "case",
            "~/Later",
            "copy",
            "home/.config/mise/dotfiles/later",
            "home/LATER/s",
        ),
    ] {
        let place = edited(&format!("another-{}", what.replace(' ', "-")));
        let world = &place.world;
        world.write(&format!("{source}/a"), "a\n");
        if what == "link" {
            left::link_to_directory(&world.home().join("linked"), &world.root.join(source));
        }
        let said = std::fs::read(world.root.join("fake/status.json")).unwrap();
        let mut said: serde_json::Value = serde_json::from_slice(&said).unwrap();
        let (source, config) = (
            world.root.join(source),
            world.checkout().join("config.toml"),
        );
        said["files"]
            .as_array_mut()
            .unwrap()
            .push(serde_json::json!({
                "target": target, "source": source, "mode": mode, "state": "applied",
                "origin": {"config": config, "config_root": world.home(), "source": source},
            }));
        world.write("fake/status.json", &said.to_string());
        let before = all_of(&world.root);
        let state = format!("{}/{state}", world.root.display());
        let set = [("WS_STATE_DIR", state.as_str())];
        for (args, code) in [
            (&["baseline", "snapshot"][..], 3),
            (&["baseline", "record"], 0),
            (&["reconcile", "--record", "~/.rc", "--yes"], 1),
        ] {
            let ended = place.ws(args, &set);
            let is_said = ended.err.contains("would keep copies of private files");
            if ended.code != Some(code) || !is_said {
                println!("{what}: {args:?}: {ended:?}");
                wrong.push(format!("{what}: {}", args.join(" ")));
            }
        }
        let mut after = all_of(&world.root);
        after.retain(|path, _| {
            before.contains_key(path) || !path.starts_with(world.root.join("fake"))
        });
        let is_made = |path: &&PathBuf| !before.contains_key(*path);
        let made: Vec<&PathBuf> = after.keys().filter(is_made).collect();
        if !made.is_empty() {
            println!("{what}: made: {made:?}");
            wrong.push(format!("{what}: made"));
        }
    }
    assert!(wrong.is_empty(), "{wrong:?}");
}

/// What makes the state directory one that mise manages (the config has another entry by then).
const IS_MANAGED: &str = "move-away\tfake/then.json\tfake/status.json\n";

/// Have `IS_MANAGED` do that: what mise says then, beside what it says now.
fn to_be_managed(place: &Place) {
    let world = &place.world;
    let said = std::fs::read(world.root.join("fake/status.json")).unwrap();
    let mut said: serde_json::Value = serde_json::from_slice(&said).unwrap();
    let source = world.root.join("state");
    said["files"]
        .as_array_mut()
        .unwrap()
        .push(serde_json::json!({
            "target": "~/all-of-it", "source": source, "mode": "symlink", "state": "applied",
        }));
    world.write("fake/then.json", &said.to_string());
}

/// What the state directory has of copies of files.
fn all_copies(place: &Place) -> BTreeMap<PathBuf, String> {
    let of = |name| place.dotfiles().join(name);
    let dirs = ["backups", "kept", "blobs"].map(of);
    let dirs = dirs.iter().filter(|dir| dir.exists());
    dirs.flat_map(|dir| all_of(dir)).collect()
}

/// A person takes their time over the picker, and by then the state directory is one that mise manages: whatever is
/// chosen, no copy is put there, nothing is changed, and that is said. So also where that comes about while the
/// copies are written: those are there then, and named.
#[test]
fn a_state_directory_that_mise_manages_by_now_gets_no_copy() {
    let mut wrong = Vec::new();
    for (what, pick, typed) in FROM_A_SESSION {
        if what.starts_with("edit") {
            continue; // (it keeps no copy)
        }
        for is_late in [false, true] {
            let case = format!("by-now-{}-{is_late}", what.replace(' ', "-"));
            let place = edited(&case);
            to_be_managed(&place);
            let run = format!("bin/meanwhile{}", std::env::consts::EXE_SUFFIX);
            let run = place.world.root.join(run);
            let mut more = Vec::new();
            if is_late {
                place.world.write("fake/meanwhile.between", IS_MANAGED);
                place.world.write("fake/meanwhile.between-at", "\t1\n");
                more.push(("WS_DEBUG_RUN_AFTER_BACKUP", run.to_str().unwrap()));
            } else {
                place.world.write("fake/fzf.between", IS_MANAGED);
            }
            let (before, copies) = (place.everything(), all_copies(&place));
            let ended = place.session(pick, typed, &more);
            assert!(!place.world.root.join("fake/then.json").exists());
            let is_said = ended.err.contains("would keep copies of private files");
            let is_kept = if is_late {
                ended.out.contains("backup: ")
            } else {
                all_copies(&place) == copies
            };
            if acted(&place, &before) || !is_said || !is_kept {
                println!("{case}: {ended:?}");
                wrong.push(case);
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:?}");
}

/// The merge of a conflict is a copy too: none is opened in an editor then.
#[test]
fn a_conflict_is_not_opened_where_mise_manages_the_state_directory_by_now() {
    let place = edited("by-now-conflict");
    let theirs = "Z\nb\nc\nd\ne\n";
    place.world.write("home/.config/mise/dotfiles/both", theirs);
    to_be_managed(&place);
    place.world.write("fake/fzf.between", IS_MANAGED);
    let copies = all_copies(&place);
    let ended = place.session("!key:alt-m:~/.both", "n\n", &[]);
    assert!(!place.was_started("ws-test-editor"), "{ended:?}");
    assert_eq!(all_copies(&place), copies, "{ended:?}");
    assert!(ended.err.contains("nothing was opened: "), "{ended:?}");
}

/// The same for `ws apply`: by the look after the answer, or by the one after the copies were written. The answer was
/// given where a copy would be kept, so `WS_NO_BACKUP` does not have it go ahead without one.
#[test]
fn an_apply_whose_state_directory_mise_manages_by_now_stops() {
    let mut wrong = Vec::new();
    for nth in [2, 3] {
        for more in [&[][..], &[("WS_NO_BACKUP", "1")]] {
            let case = format!("by-now-apply-{nth}-{}", more.len());
            let place = edited(&case);
            to_be_managed(&place);
            while_mise_answers(&place, &[(STATUS, nth, IS_MANAGED)]);
            let copies = all_copies(&place);
            let ended = answered(&place, more, "y\n");
            let is_said = ended.err.contains("would keep copies of private files");
            let is_kept = (all_copies(&place) == copies) == (nth == 2);
            let is_applied = !place.changes_by_mise().is_empty();
            if ended.ok() || is_applied || !is_said || !is_kept {
                println!("{case}: {ended:?}");
                wrong.push(case);
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:?}");
}

/// The state directory itself is another one by then: a link into the checkout, while a person takes their time, and
/// while mise renders a template for a look that records what agrees.
#[cfg(unix)]
#[test]
fn a_state_directory_that_leads_into_the_checkout_by_now_gets_no_copy() {
    let moves = "move-away\tstate\thome/.config/mise/dotfiles/state\n\
                 make-link\tstate\thome/.config/mise/dotfiles/state\n";
    for (what, pick, typed) in FROM_A_SESSION {
        if what.starts_with("edit") {
            continue;
        }
        let place = edited(&format!("link-by-now-{}", what.replace(' ', "-")));
        place.world.write("fake/fzf.between", moves);
        let copies: Vec<_> = all_copies(&place).into_values().collect();
        let ended = place.session(pick, typed, &[]);
        assert!(place.world.root.join("state").is_symlink(), "{ended:?}");
        let now: Vec<_> = all_copies(&place).into_values().collect();
        assert_eq!(now, copies, "{what}: {ended:?}");
        let is_said = ended.err.contains("would keep copies of private files");
        assert!(is_said, "{what}: {ended:?}");
        assert!(place.changes_by_mise().is_empty(), "{what}: {ended:?}");
    }
    let place = edited("link-by-now-look");
    for at in ["home/.new", "home/.config/mise/dotfiles/new"] {
        place.world.write(at, "newer\n");
    }
    while_mise_answers(&place, &[("dot diff", 1, moves)]);
    let before = std::fs::read(place.index()).unwrap();
    let ended = place.ws(&["reconcile", "--list"], &[]);
    assert!(place.world.root.join("state").is_symlink(), "{ended:?}");
    assert_eq!(std::fs::read(place.index()).unwrap(), before, "{ended:?}");
    assert!(ended.err.contains("nothing is recorded"), "{ended:?}");
}

/// Of a place that mise manages nobody can say where it leads (it is behind a directory that cannot be entered), so
/// nobody knows whether the state directory lies in it: no copy is put there.
#[cfg(unix)]
#[test]
fn where_a_managed_place_cannot_be_told_no_copy_is_kept() {
    use std::os::unix::fs::PermissionsExt;
    let place = edited("cannot-be-told");
    if left::reads_anything(&place.world.root) {
        return;
    }
    let world = &place.world;
    let said = std::fs::read(world.root.join("fake/status.json")).unwrap();
    let mut said: serde_json::Value = serde_json::from_slice(&said).unwrap();
    let source = world.root.join("elsewhere");
    said["files"]
        .as_array_mut()
        .unwrap()
        .push(serde_json::json!({
            "target": "~/closed/link", "source": source, "mode": "symlink", "state": "applied",
        }));
    world.write("fake/status.json", &said.to_string());
    let closed = world.home().join("closed");
    std::fs::create_dir(&closed).unwrap();
    let before = place.everything();
    for (args, code) in [
        (&["baseline", "snapshot"][..], 3),
        (&["baseline", "record"], 0),
        (&["reconcile", "--record", "~/.rc", "--yes"], 1),
    ] {
        let mode = |mode| std::fs::set_permissions(&closed, std::fs::Permissions::from_mode(mode));
        mode(0o000).unwrap();
        let ended = place.ws(args, &[]);
        mode(0o700).unwrap();
        assert_eq!(ended.code, Some(code), "{args:?}: {ended:?}");
        assert!(ended.err.contains("cannot be told"), "{args:?}: {ended:?}");
        assert_eq!(place.everything(), before, "{args:?}: {ended:?}");
    }
}

type MakeLink = fn(&Path, &Path) -> bool;

/// A link at `at` to the directory `to`, of each kind that the system has: there are three on Windows, of which the
/// one for a file does not say where it leads. False: it cannot be made here, which is said.
fn each_kind_of_link() -> Vec<(&'static str, MakeLink)> {
    let whole: MakeLink = |at, to| {
        left::link_to_directory(at, to);
        true
    };
    vec![
        ("junction", whole),
        ("file", left::link),
        #[cfg(windows)]
        ("directory", |at, to| {
            let made = std::os::windows::fs::symlink_dir(to, at);
            if let Err(error) = &made {
                println!("not shown here: a symbolic link cannot be made ({error})");
            }
            made.is_ok()
        }),
    ]
}

/// The state directory is in a directory that mise manages, by way of each kind of link or of none, written as the
/// entry is or in other letters, and there or not yet: no copy is put there, by the hooks or by a reconcile.
#[test]
fn a_state_directory_in_what_mise_manages_is_known_in_every_spelling() {
    let none = |_: &Path, _: &Path| true;
    let mut kinds = each_kind_of_link();
    kinds.push(("no link", none));
    let mut wrong = Vec::new();
    for (kind, make) in kinds {
        for is_there in [true, false] {
            for is_spelt_alike in [true, false] {
                let case = format!("spelt-{kind}-{is_there}-{is_spelt_alike}").replace(' ', "-");
                let place = with_a_directory(&case);
                let (home, link) = (place.world.home(), place.world.root.join("by-a-link"));
                if !make(&link, &home.join("d")) {
                    continue;
                }
                let mut state = match kind {
                    "no link" => home.join("d"),
                    _ => link,
                };
                if !is_spelt_alike {
                    let name = state.file_name().unwrap().to_str().unwrap();
                    state = state.with_file_name(name.to_uppercase());
                    if kind != "no link" && cfg!(unix) {
                        continue; // (that is no link here, and leads nowhere)
                    }
                }
                state = state.join("ws");
                if is_there {
                    std::fs::create_dir_all(home.join("d/ws/dotfiles")).unwrap();
                }
                let before = place.everything();
                let set = [("WS_STATE_DIR", state.to_str().unwrap())];
                for (args, code) in [
                    (&["baseline", "snapshot"][..], 3),
                    (&["baseline", "record"], 0),
                    (&["reconcile", "--record", "~/.rc", "--yes"], 1),
                    (&["reconcile", "--merge", "~/.both", "--yes"], 1),
                ] {
                    let ended = place.ws(args, &set);
                    println!("{case}: {args:?}: {:?} {}", ended.code, ended.err);
                    // (Windows finds nothing behind a link of the kind for files that leads to a directory. With
                    // no state directory there yet the index cannot be read, which stops just as much.)
                    let why = match (kind, is_there) {
                        ("file", false) if cfg!(windows) => {
                            "baselines are read-only until it can be read"
                        }
                        _ => "would keep copies of private files",
                    };
                    let is_said = ended.err.contains(why);
                    if ended.code != Some(code) || !is_said || place.everything() != before {
                        wrong.push(format!("{case}: {}", args.join(" ")));
                    }
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// The state directory lies where it may, and a part of it that has the copies is a link into what mise manages, or
/// into the checkout: they would lie there. No command puts one there, and that is said.
#[test]
fn a_link_in_the_state_directory_into_what_mise_manages_gets_no_copy() {
    let mut wrong = Vec::new();
    for part in ["backups", "blobs"] {
        for inside in [
            "home/d",
            "home/.config/mise/dotfiles/d",
            "home/.config/mise",
        ] {
            for (kind, make) in each_kind_of_link() {
                let case = format!("part-{part}-{kind}-{}", inside.replace(['/', '.'], "-"));
                let place = with_a_directory(&case);
                let to = place.world.root.join(inside).join("ours");
                let at = place.dotfiles().join(part);
                if at.exists() {
                    std::fs::rename(&at, &to).unwrap();
                } else {
                    std::fs::create_dir(&to).unwrap();
                }
                if !make(&at, &to) {
                    continue;
                }
                let before = place.everything();
                for (args, code) in [
                    (&["baseline", "snapshot"][..], 3),
                    (&["baseline", "record"], 0),
                    (&["reconcile", "--record", "~/.rc", "--yes"], 1),
                    (&["reconcile", "--apply", "~/.rc", "--yes"], 1),
                ] {
                    let ended = place.ws(args, &[]);
                    // (Those that are there already would be deployed: that comes first.)
                    let is_said = ended.err.contains("would keep copies of private files")
                        || code == 3 && ended.err.contains("deploy what looks like private files");
                    if ended.code != Some(code) || !is_said || place.everything() != before {
                        println!("{case}: {args:?}: {:?} {}", ended.code, ended.err);
                        wrong.push(format!("{case}: {}", args.join(" ")));
                    }
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// While mise renders a template for `ws apply`, the state directory is moved into the checkout, and a link is left
/// that leads there: the copies come right after that, and are not put there.
#[cfg(unix)]
#[test]
fn a_state_directory_that_leads_into_the_checkout_after_the_render_gets_no_copy() {
    let place = edited("by-then-rendered");
    let is_moved = "move-away	state	home/.config/mise/moved
make-link	state	home/.config/mise/moved
";
    while_mise_answers(&place, &[("dot diff", 2, is_moved)]);
    let before: Vec<String> = all_copies(&place).into_values().collect();
    let ended = answered(
        &place,
        &[],
        "y
",
    );
    let is_said = ended.err.contains("would keep copies of private files");
    assert!(!ended.ok() && is_said, "{ended:?}");
    assert!(place.changes_by_mise().is_empty(), "{ended:?}");
    let after: Vec<String> = all_copies(&place).into_values().collect();
    assert_eq!(after, before, "{ended:?}");
}

/// mise manages the state directory by the time that it has deployed a file. What it deployed is a copy as well, and is
/// not stored there: that it is not recorded is said, and why.
#[test]
fn what_mise_deployed_is_not_stored_where_it_manages_the_state_directory_by_now() {
    let place = edited("by-then-deployed");
    let other = TEMPLATE_DIFF.replace("+1,2", "+1,3") + "+alias more=1\n";
    place.world.write("fake/diff.txt", &other);
    to_be_managed(&place);
    while_mise_answers(&place, &[("dot apply", 1, IS_MANAGED)]);
    let before = (place.blobs(), std::fs::read(place.index()).unwrap());
    let ended = place.ws(&["reconcile", "--apply", "~/.zshrc", "--yes"], &[]);
    assert_eq!(place.asked("dot apply"), 1, "{ended:?}");
    let after = (place.blobs(), std::fs::read(place.index()).unwrap());
    assert!(before == after, "{ended:?}");
    assert!(
        ended.err.contains("would keep copies of private files"),
        "{ended:?}"
    );
    assert!(ended.out.contains("written, but not recorded"), "{ended:?}");
}

/// A state directory that is the checkout itself: `dotfiles` in it is the repository's, and no store. No command
/// changes the modes of what is there (one that anybody may read, and a program), also not one that only looks.
#[cfg(unix)]
#[test]
fn the_modes_in_a_checkout_are_not_touched() {
    use std::os::unix::fs::PermissionsExt;
    let place = edited("modes");
    let dir = place.world.checkout().join("dotfiles");
    place
        .world
        .write("home/.config/mise/dotfiles/bin/run", "#!/bin/sh\n");
    let files = [
        (dir.clone(), 0o755),
        (dir.join("bin"), 0o755),
        (dir.join("bin/run"), 0o755),
        (dir.join("rc"), 0o644),
    ];
    for (path, mode) in &files {
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(*mode)).unwrap();
    }
    let checkout = place.world.checkout();
    let state = [("WS_STATE_DIR", checkout.to_str().unwrap())];
    let mut wrong = Vec::new();
    for args in [
        &["baseline", "status"][..],
        &["reconcile", "--list"],
        &["baseline", "record"],
        &["baseline", "snapshot"],
    ] {
        let ended = place.ws(args, &state);
        for (path, mode) in &files {
            let is = std::fs::metadata(path).unwrap().permissions().mode() & 0o777;
            if is != *mode {
                wrong.push(format!(
                    "{}: {is:o} {}: {:?}",
                    args.join(" "),
                    path.display(),
                    ended.code
                ));
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// One that an older `ws` left readable is closed as before, whatever it has.
#[cfg(unix)]
#[test]
fn a_store_that_others_can_read_is_closed_as_before() {
    use std::os::unix::fs::PermissionsExt;
    for part in ["baseline.json", "blobs", "backups"] {
        let place = agreed(&format!("closed-{part}"));
        let root = place.world.root.join("other").join("dotfiles");
        let file = if part == "baseline.json" {
            root.join(part)
        } else {
            root.join(part).join("it")
        };
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, "private\n").unwrap();
        for (path, mode) in [(&file, 0o644), (&root, 0o755)] {
            std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).unwrap();
        }
        Store::open(&root, &place.home());
        for (path, mode) in [(&file, 0o600), (&root, 0o700)] {
            let is = std::fs::metadata(path).unwrap().permissions().mode() & 0o777;
            assert_eq!(is, mode, "{part}: {}", path.display());
        }
    }
}

const BY_HAND: &str = "# me\nresolved by hand\n";

/// The template's live file and what mise renders for it differ in the same line, and the editor writes `BY_HAND`.
fn with_a_templates_conflict(case: &str) -> Place {
    let place = edited(case);
    let diff = TEMPLATE_DIFF.replace("-1,3 +1,2", "-1,2 +1,2");
    let diff = diff.replace(
        " alias a=b\n-alias local=1\n",
        "-alias a=mine\n+alias a=theirs\n",
    );
    place.world.write("fake/diff.txt", &diff);
    place.world.write("home/.zshrc", "# me\nalias a=mine\n");
    place.world.write("fake/resolved.txt", BY_HAND);
    place
        .world
        .write("fake/ws-test-editor.export", "--resolve\tresolved.txt\n");
    place
}

/// Each file with `BY_HAND` in it, but the one that the editor has it from.
fn made_by_hand(place: &Place) -> Vec<PathBuf> {
    let fake = place.world.root.join("fake");
    let has_it = |path: &PathBuf| std::fs::read(path).is_ok_and(|it| it == BY_HAND.as_bytes());
    let all = all_of(&place.world.root).into_keys();
    all.filter(|path| !path.starts_with(&fake) && path.is_file() && has_it(path))
        .collect()
}

/// What a person made of a template's conflict has no other place than the live file, also once it is written there, and
/// an apply that runs beside it can write over that: it stays, and is named. (Of any other file it is in the repo, too.)
#[test]
fn what_was_made_of_a_templates_conflict_stays_when_it_is_written() {
    let place = with_a_templates_conflict("template-by-hand");
    let editor = [("WS_EDITOR", "ws-test-editor --resolve")];
    let ended = place.session("!key:alt-m:~/.zshrc", "y\n\n", &editor);
    let live = place.world.home().join(".zshrc");
    let there = made_by_hand(&place);
    assert!(there.contains(&live), "{ended:?}");
    let kept: Vec<&PathBuf> = there.iter().filter(|path| **path != live).collect();
    assert_eq!(kept.len(), 1, "{ended:?}");
    assert!(
        kept[0].starts_with(place.dotfiles().join("kept")),
        "{kept:?}"
    );
    let dir = kept[0].parent().unwrap().display().to_string();
    assert!(ended.err.contains(&dir), "{ended:?}");
}

/// `ws apply` has asked, kept its copies and handed over to mise, and mise is not done; in another window a person
/// resolves a conflict in a template by hand. What mise writes then replaces it: it is still there, and was named.
#[test]
fn what_was_made_by_hand_is_not_lost_to_an_apply() {
    let place = with_a_templates_conflict("beside-an-apply");
    place.world.write("fake/mise.hold", "50");
    let mut command = place.command(&["apply"], &[]);
    command.env_remove("WS_NONINTERACTIVE");
    command.env("WS_DEBUG_TTY", "1");
    let mut first = left::start(
        command, "y
",
    );
    let ready = place.world.root.join("work/mise.ready");
    while !ready.exists() {
        assert!(
            first.child.try_wait().unwrap().is_none(),
            "it did not hand over to mise"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
    let editor = [("WS_EDITOR", "ws-test-editor --resolve")];
    let other = place.session(
        "!key:alt-m:~/.zshrc",
        "y

",
        &editor,
    );
    // What mise does in the end.
    place.world.write(
        "home/.zshrc",
        "# me
alias a=theirs
",
    );
    place.world.write("work/stop", "");
    let first = first.finish();
    assert!(
        first.ok() && place.was_started("ws-test-editor"),
        "{first:?}"
    );
    let there = made_by_hand(&place);
    assert_eq!(there.len(), 1, "it is lost: {other:?}");
    let dir = there[0].parent().unwrap().display().to_string();
    assert!(other.err.contains(&dir), "{other:?}");
}

/// The disk is full that `ws` writes its words to, which ends it in the middle: what a person has just made of a
/// conflict is not removed with that.
#[cfg(target_os = "linux")]
#[test]
fn what_was_made_of_a_conflict_outlives_words_that_cannot_be_written() {
    let mut wrong = Vec::new();
    for (what, status, is_err) in [
        ("the plan", "0", false),
        ("why it is aborted", "3", true),
        ("where it is kept", "0", true),
    ] {
        let place = with_a_templates_conflict(&format!("words-{status}-{is_err}"));
        place.world.write("fake/ws-test-editor.exit", status);
        place.world.person(&[], "n\n");
        let args = ["reconcile", "--merge", "~/.zshrc"];
        let mut command = place.command(&args, &[("WS_EDITOR", "ws-test-editor --resolve")]);
        let full = std::fs::File::options()
            .write(true)
            .open("/dev/full")
            .unwrap();
        let typed = std::fs::File::open(place.world.root.join("stdin")).unwrap();
        let null = std::process::Stdio::null;
        command.stdin(typed).stdout(null()).stderr(null());
        if is_err {
            command.stderr(full);
        } else {
            command.stdout(full);
        }
        let ended = command.status().unwrap();
        assert!(place.was_started("ws-test-editor"), "{what}: {ended}");
        if ended.success() || made_by_hand(&place).len() != 1 {
            wrong.push(format!("{what}: {ended}"));
        }
    }
    assert!(wrong.is_empty(), "{wrong:?}");
}

/// Two reconciles at once. One has had mise asked to deploy a template's live file, and mise is not done; in the other
/// a person has resolved a conflict in that file by hand. Its result has no other place than that file, and what the
/// first one keeps a copy of is what was there before: it is not written under mise's hands and lost without a word.
#[test]
fn what_was_made_by_hand_is_not_lost_to_another_reconcile() {
    let place = with_a_templates_conflict("two-at-once");
    place.world.write("fake/mise.hold", "50");
    let apply = ["reconcile", "--apply", "~/.zshrc", "--yes"];
    let mut first = left::start(place.command(&apply, &[]), "");
    let ready = place.world.root.join("work/mise.ready");
    while !ready.exists() {
        assert!(
            first.child.try_wait().unwrap().is_none(),
            "it did not ask mise"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
    place.world.person(&["!key:alt-m:~/.zshrc"], "y\n\n");
    let editor = [("WS_EDITOR", "ws-test-editor --resolve")];
    let command = place.command(&["reconcile"], &editor);
    let mut other = left::start(command, "y\n\n");
    let started = std::time::Instant::now();
    while started.elapsed() < Duration::from_millis(1500) {
        if other.child.try_wait().unwrap().is_some() {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    // What mise does in the end.
    place.world.write("home/.zshrc", "# me\nalias a=theirs\n");
    place.world.write("work/stop", "");
    let (first, other) = (first.finish(), other.finish());
    assert!(
        first.ok() && place.was_started("ws-test-editor"),
        "{first:?}"
    );
    // (Once the other one was done it looked again, and left the file as it was.)
    assert!(other.err.contains("nothing written"), "{other:?}");
    let there = made_by_hand(&place);
    assert_eq!(there.len(), 1, "it is lost: {other:?}");
    let dir = there[0].parent().unwrap().display().to_string();
    assert!(other.err.contains(&dir), "{other:?}");
}

/// mise names no source for a file that it tracks (its real status: `"source": ""`, and `null` in its origin).
/// That is no directory with everything in it: copies are kept, and changes made, as ever.
#[test]
fn a_file_that_mise_tracks_changes_nothing_for_the_others() {
    for (n, source) in [Some(""), None].into_iter().enumerate() {
        let place = edited(&format!("tracked-{n}"));
        let world = &place.world;
        world.write("home/.tracked", "t\n");
        let said = std::fs::read(world.root.join("fake/status.json")).unwrap();
        let mut said: serde_json::Value = serde_json::from_slice(&said).unwrap();
        let config = world.checkout().join("config.toml");
        let mut entry = serde_json::json!({
            "target": "~/.tracked", "mode": "track", "state": "tracked",
            "origin": {"config": config, "config_root": world.home(), "source": null},
        });
        if let Some(source) = source {
            entry["source"] = source.into();
        }
        said["files"].as_array_mut().unwrap().push(entry);
        world.write("fake/status.json", &said.to_string());
        let ended = place.ws(&["baseline", "snapshot"], &[]);
        assert!(ended.ok() && ended.out.contains("backed up"), "{ended:?}");
        let ended = place.ws(&["reconcile", "--record", "~/.rc", "--yes"], &[]);
        assert!(ended.ok() && ended.err.is_empty(), "{ended:?}");
        let recorded = std::fs::read(world.checkout().join("dotfiles/rc")).unwrap();
        assert_eq!(recorded, b"one\nlocal\n");
    }
}

/// `ws apply` with a person at it, who answers so.
fn answered(place: &Place, more: &[(&str, &str)], answer: &str) -> Ended {
    let mut command = place.command(&["apply"], more);
    command.env_remove("WS_NONINTERACTIVE");
    command.env("WS_DEBUG_TTY", "1");
    left::start(command, answer).finish()
}

/// The hook alone says which files it is about, also where it goes on because it was told to.
#[test]
fn the_files_that_no_copy_can_be_kept_of_are_named() {
    let place = edited("exposed-names");
    let state = place.world.checkout().join("state");
    let state = ("WS_STATE_DIR", state.to_str().unwrap());
    for (more, code) in [
        (&[state][..], 3),
        (&[state, ("WS_NO_BACKUP", "1")], 0),
        (&[state, ("WS_BACKED_UP", "1")], 0),
        (&[state, ("WS_NO_BACKUP", "1"), ("WS_BACKED_UP", "1")], 0),
    ] {
        let ended = place.ws(&["baseline", "snapshot"], more);
        assert_eq!(ended.code, Some(code), "{ended:?}");
        // (The caller's promise is taken as ever, and nothing is looked at then.)
        let is_promised = more.iter().any(|(name, _)| *name == "WS_BACKED_UP");
        for file in ["~/.rc", "~/.both", "~/.zshrc"] {
            assert_eq!(ended.err.contains(file), !is_promised, "{file}: {ended:?}");
        }
        assert!(!ended.err.contains("~/.two"), "{ended:?}");
    }
}

/// What a person saves after the last check of `ws apply` read the files, while mise still renders a template for it,
/// may be in no copy. It is seen right before mise is started: of a file that was not at risk before, too, of one in
/// the repo, and where something else is in the place of one.
#[test]
fn what_is_saved_during_the_last_check_of_an_apply_stays() {
    let saved = |file: &str| format!("move-away\thome/saved\t{file}\n");
    for (n, (step, words)) in [
        (String::new(), ""),
        (saved("home/.rc"), "/.rc: it was changed meanwhile"),
        (saved("home/.zshrc"), "/.zshrc: it was changed meanwhile"),
        (saved("home/.two"), "/.two: it was changed meanwhile"),
        (
            saved("home/.config/mise/dotfiles/two"),
            "/two: it was changed meanwhile",
        ),
        (
            "make-dir\thome/.new\n".to_string(),
            "/.new: it was changed meanwhile",
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let place = edited(&format!("last-check-{n}"));
        place.world.write("home/saved", "saved meanwhile\n");
        std::fs::remove_file(place.world.home().join(".new")).unwrap();
        if !step.is_empty() {
            place.world.write("fake/mise.between", &step);
            place.world.write("fake/mise.between-at", "dot diff\t3\n");
        }
        let ended = answered(&place, &[], "y\n");
        assert_eq!(place.asked("dot diff"), 3, "{step}: {ended:?}");
        let is_applied = !place.changes_by_mise().is_empty();
        assert_eq!(is_applied, step.is_empty(), "{step}: {ended:?}");
        let said = ended.err.replace('\\', "/");
        assert!(
            ended.ok() == step.is_empty() && said.contains(words),
            "{step}: {ended:?}"
        );
    }
}

/// A template that mise calls applied counts as deployed as it is when it is read. So `ws apply` asks mise after it has
/// opened the store, for which it may have to wait: what a person saves while it waits is judged by mise too.
#[test]
fn an_apply_asks_mise_after_it_has_waited_for_the_store() {
    let place = edited("store-first");
    let before = place.asked("dot status");
    let lock = held(&place);
    let mut command = place.command(&["apply"], &[]);
    command.env_remove("WS_NONINTERACTIVE");
    command.env("WS_DEBUG_TTY", "1");
    let running = left::start(command, "n\n");
    std::thread::sleep(Duration::from_millis(700));
    let asked = place.asked("dot status");
    drop(lock);
    let ended = running.finish();
    assert_eq!(asked, before, "{ended:?}");
    assert!(place.asked("dot status") > before, "{ended:?}");
}

/// The same where no copy is taken because the person said so, and where the hook will take none because a caller
/// promised that there is one (of what was at risk then).
#[test]
fn what_is_saved_during_the_last_check_stays_whatever_is_set() {
    let only_the_mode =
        "dotfile differs: ~/.zshrc\n  permissions differ: 0755 (current) -> 0644 (desired)\n";
    for is_exposed in [true, false] {
        let place = edited(&format!("last-check-set-{is_exposed}"));
        let world = &place.world;
        let state = world.checkout().join("state");
        let state = ("WS_STATE_DIR", state.to_str().unwrap());
        let more = [state, ("WS_NO_BACKUP", "1")];
        let (more, nth) = if is_exposed {
            (&more[..], 2)
        } else {
            // (Nothing is at risk: only a template differs, and that is its mode.)
            for (source, live, text) in FILES {
                world.write(&format!("home/.config/mise/{source}"), text);
                world.write(&format!("home/{live}"), text);
            }
            world.write("fake/diff.txt", only_the_mode);
            (&[("WS_BACKED_UP", "1")][..], 1)
        };
        world.write("home/saved", "saved meanwhile\n");
        world.write("fake/mise.between", "move-away\thome/saved\thome/.rc\n");
        world.write("fake/mise.between-at", &format!("dot diff\t{nth}\n"));
        let ended = answered(&place, more, "y\n");
        assert_eq!(place.asked("dot diff"), nth, "{ended:?}");
        assert!(place.changes_by_mise().is_empty(), "{ended:?}");
        assert!(
            !ended.ok() && ended.err.contains("changed meanwhile"),
            "{ended:?}"
        );
        let live = std::fs::read(world.home().join(".rc")).unwrap();
        assert_eq!(live, b"saved meanwhile\n");
    }
}

/// The same for a line or a block that mise is asked to put into a file: the list of edits is asked for once more
/// after the backup, and the file read after that.
#[test]
fn what_is_saved_while_mise_lists_its_edits_stays() {
    for (what, pick, file) in [
        ("line", "!key::~/.bashrc", ".bashrc"),
        ("block", "!key::~/.profile", ".profile"),
    ] {
        for is_saved in [false, true] {
            let place = edited(&format!("listed-{what}-{is_saved}"));
            place.world.write("home/saved", "saved meanwhile\n");
            if is_saved {
                let step = format!("move-away\thome/saved\thome/{file}\n");
                place.world.write("fake/mise.between", &step);
                place
                    .world
                    .write("fake/mise.between-at", "dot status --json\t3\n");
            }
            let ended = place.session(pick, "a\n", &[]);
            assert!(place.asked("dot status --json") >= 3, "{what}: {ended:?}");
            assert_eq!(
                place.changes_by_mise().is_empty(),
                is_saved,
                "{what}: {ended:?}"
            );
            let live = std::fs::read(place.world.home().join(file)).unwrap();
            assert_eq!(live == b"saved meanwhile\n", is_saved, "{what}");
        }
    }
}

/// Where a file cannot be read or compared any more, that is said too, and not only that it changed.
#[test]
fn why_a_file_cannot_be_compared_is_said() {
    let place = edited("no-file-now");
    let file = "home/.config/mise/dotfiles/rc";
    let steps = format!("move-away\t{file}\thome/gone\nmake-dir\t{file}\n");
    place.world.write("fake/meanwhile.between", &steps);
    place.world.write("fake/meanwhile.between-at", "\t1\n");
    let run = format!("bin/meanwhile{}", std::env::consts::EXE_SUFFIX);
    let run = place.world.root.join(run);
    let run = [("WS_DEBUG_RUN_AFTER_BACKUP", run.to_str().unwrap())];
    let ended = place.ws(&["reconcile", "--record", "~/.rc", "--yes"], &run);
    assert_eq!(ended.code, Some(1), "{ended:?}");
    let is_said = ended
        .err
        .contains("dotfiles/rc cannot be compared with what is in the backup (");
    assert!(is_said, "{ended:?}");
    assert!(place.changes_by_mise().is_empty());
}

/// Where no copy may be kept, `ws apply` still shows what would be lost and asks, also with `WS_NO_BACKUP`, which
/// is no answer; without it nothing is applied then. And an apply that overwrites nothing of a person's goes on, as
/// does the hook before it.
#[test]
fn what_an_apply_overwrites_is_asked_about_where_no_copy_may_be_kept() {
    let place = edited("exposed-apply");
    let state = place.world.checkout().join("state");
    let state = ("WS_STATE_DIR", state.to_str().unwrap());
    let before = place.everything();
    let no_backup = [state, ("WS_NO_BACKUP", "1")];
    for (more, answer, is_applied, words) in [
        (&[state][..], "n\n", false, ""),
        (
            &[state],
            "y\n",
            false,
            "couldn't back up anything: ws would keep copies",
        ),
        (&no_backup, "n\n", false, ""),
        (&no_backup, "", false, ""),
        (&no_backup, "y\n", true, "goes ahead without that backup"),
    ] {
        let ended = answered(&place, more, answer);
        println!("{} {answer:?}: {ended:?}", more.len());
        assert!(ended.out.contains("~/.rc") && ended.out.contains("[y/N]"));
        assert!(ended.err.contains(words));
        assert_eq!(ended.ok(), is_applied);
        assert_eq!(!place.changes_by_mise().is_empty(), is_applied);
        assert_eq!(place.everything(), before);
    }
    let alone = place.ws(&["apply"], &no_backup);
    assert!(
        !alone.ok() && alone.err.contains("non-interactively"),
        "{alone:?}"
    );

    let place = agreed("exposed-agreed");
    let state = place.world.checkout().join("state");
    let state = [("WS_STATE_DIR", state.to_str().unwrap())];
    // (Nothing is recorded there: what differs from the repo would have to be backed up. Nothing does.)
    let before = place.everything();
    for args in [&["baseline", "snapshot"][..], &["apply"]] {
        let ended = place.ws(args, &state);
        assert!(ended.ok() && ended.err.is_empty(), "{args:?}: {ended:?}");
    }
    assert_eq!(place.changes_by_mise().len(), 1);
    assert_eq!(place.everything(), before);
}

/// Right before `ws` has mise replace a file it looks at it once more, and at the one in the repo: the question
/// before that, whether anything may be changed at all, can take a while (another `ws` has the index), in which a
/// person saves one of them.
#[test]
fn what_is_saved_right_before_mise_is_started_stays() {
    for (n, file) in ["home/.rc", "home/.config/mise/dotfiles/rc"]
        .into_iter()
        .enumerate()
    {
        let place = edited(&format!("before-mise-{n}"));
        place.world.write("fake/meanwhile.between", INTERRUPT);
        place.world.write("fake/meanwhile.between-at", "\t1\n");
        let run = format!("bin/meanwhile{}", std::env::consts::EXE_SUFFIX);
        let run = place.world.root.join(run);
        place.world.write("fake/meanwhile.hold", "20");
        let command = place.command(
            &["reconcile", "--apply", "~/.rc", "--yes"],
            &[("WS_DEBUG_RUN_AFTER_BACKUP", run.to_str().unwrap())],
        );
        let running = left::start(command, "");
        let started = std::time::Instant::now();
        while place.index().exists() && started.elapsed() < Duration::from_secs(20) {
            std::thread::sleep(Duration::from_millis(5));
        }
        let lock = held(&place);
        place.world.write("work/stop", "");
        // (By then it waits for the lock: the files have been looked at.)
        std::thread::sleep(Duration::from_millis(700));
        place.world.write(file, "saved\n");
        std::fs::rename(
            place.dotfiles().join(".baseline.json.ws-tmp-77"),
            place.index(),
        )
        .unwrap();
        drop(lock);
        let ended = running.finish();
        assert_eq!(place.asked("dot apply"), 0, "{ended:?}");
        // (The second words are of the look before that one, which a slow machine may take only by then.)
        let is_said = ["changed meanwhile", "changed while the backup"];
        let is_said = is_said.iter().any(|words| ended.err.contains(words));
        assert!(!ended.ok() && is_said, "{ended:?}");
        let saved = std::fs::read(place.world.root.join(file)).unwrap();
        assert_eq!(saved, b"saved\n");
    }
}

/// What a person saves while mise finishes is not what mise deployed, and is not recorded as that: a record of
/// it would let the next apply overwrite it unasked. (Where the render is not known, only the file itself
/// could say what was deployed.)
#[test]
fn what_is_saved_while_mise_finishes_is_not_recorded() {
    let place = edited("while-mise");
    place
        .world
        .write("fake/diff.txt", "@@ -1,9 +1,9 @@\n no such line\n");
    place.world.write("home/saved", "saved meanwhile\n");
    place
        .world
        .write("fake/mise.between", "move-away\thome/saved\thome/.zshrc\n");
    place.world.write("fake/mise.between-at", "dot apply\t1\n");
    let ended = place.ws(&["reconcile", "--apply", "~/.zshrc", "--yes"], &[]);
    assert!(ended.ok() && place.asked("dot apply") == 1, "{ended:?}");
    let live = std::fs::read(place.world.home().join(".zshrc")).unwrap();
    assert_eq!(live, b"saved meanwhile\n");
    let index = std::fs::read_to_string(place.index()).unwrap();
    assert!(!index.contains(&sha(&live)), "{index}");
    let ended = place.ws(&["baseline", "snapshot"], &[]);
    assert!(ended.ok() && ended.out.contains("backed up"), "{ended:?}");
}

/// The template's live file as a person saved it.
const SAVED: &str = "# me\nalias a=b\nalias local=1\n";

/// What is done to the world while mise answers, one after another: each `made` is the words of a question, how many
/// questions with the words of its turn there were by then, those of the turns before it counted, and the steps.
fn while_mise_answers(place: &Place, made: &[(&str, u32, &str)]) {
    for (n, (words, nth, steps)) in made.iter().enumerate() {
        let name = |n| match n {
            0 => "fake/mise.between".to_string(),
            n => format!("fake/later-{n}.between"),
        };
        let mut steps = steps.to_string();
        if n + 1 < made.len() {
            let next = name(n + 1);
            steps += &format!("move-away\t{next}\tfake/mise.between\n");
            steps += &format!("move-away\t{next}-at\tfake/mise.between-at\n");
        }
        place.world.write(&name(n), &steps);
        let at = format!("{words}\t{nth}\n");
        place.world.write(&format!("{}-at", name(n)), &at);
    }
}

const STATUS: &str = "dot status --json";
const IS_SAVED: &str = "move-away\thome/saved\thome/.zshrc\n";

/// From now on, a person saves the template's live file while mise answers for the `nth` time how the managed files
/// are: mise has looked at that one by then and says that it is applied, and `ws` reads it only afterwards. Asked
/// again, mise says that it differs.
fn is_saved_at(place: &Place, nth: u32) {
    place.mise_says("differs");
    let fake = place.world.root.join("fake");
    std::fs::rename(fake.join("status.json"), fake.join("then.json")).unwrap();
    place.mise_says("applied");
    place.world.write("home/saved", SAVED);
    let differs = "move-away\tfake/then.json\tfake/status.json\n";
    while_mise_answers(
        place,
        &[(STATUS, nth, IS_SAVED), (STATUS, nth + 1, differs)],
    );
}

/// What the index holds of the template's live file.
fn recorded(place: &Place) -> Option<String> {
    let store = Store::open(&place.dotfiles(), &place.home());
    let content = store.content(".zshrc")?;
    Some(String::from_utf8(content).unwrap())
}

/// How many copies of what the person saved there are in the backups.
fn copies(place: &Place) -> usize {
    let sets = ws::dotfiles::backup::backup_sets(&place.dotfiles());
    let copies = sets.iter().flat_map(|(_, entries)| entries);
    copies
        .filter(|it| std::fs::read_to_string(&it.backup).unwrap() == SAVED)
        .count()
}

/// `agreed`, or the same where nothing was ever recorded.
fn agreed_or_new(case: &str, is_new: bool) -> Place {
    let place = agreed(case);
    if is_new {
        std::fs::remove_dir_all(place.dotfiles()).unwrap();
    }
    place
}

/// mise says of a template that it is applied, a person saves its live file, and `ws` reads it: that is no content
/// that mise deployed. It is not recorded, so the next apply asks about it and there is a copy of it before mise
/// overwrites it; with a record from before and without one, and also where mise cannot show what it would write.
#[test]
fn what_is_saved_while_mise_calls_a_template_applied_is_not_recorded() {
    let mut wrong = Vec::new();
    let looks: [&[&str]; 2] = [&["baseline", "record"], &["reconcile", "--list"]];
    for (n, args) in looks.into_iter().enumerate() {
        for is_new in [false, true] {
            for is_shown in [true, false] {
                let case = format!("applied-{n}-{is_new}-{is_shown}");
                let place = agreed_or_new(&case, is_new);
                let before = recorded(&place);
                is_saved_at(&place, 1);
                if !is_shown {
                    let rules = "dot status --json\tstatus.json\t0\ndot diff\t\t1\n";
                    place.world.write("fake/mise.rules", rules);
                }
                let ended = place.ws(args, &[]);
                assert!(ended.ok(), "{case}: {ended:?}");
                let live = std::fs::read_to_string(place.world.home().join(".zshrc"));
                assert_eq!(live.unwrap(), SAVED, "{case}");
                let is_as_before = recorded(&place) == before;
                // (The others are recorded as ever.)
                assert!(records(&place.index()).starts_with(&RECORDED.map(String::from)[..4]));
                // The next apply. (By now mise says that it differs, however often it was asked before.)
                std::fs::remove_file(place.world.root.join("fake/mise.between-at")).unwrap();
                let then = place.world.root.join("fake/then.json");
                if then.exists() {
                    std::fs::rename(then, place.world.root.join("fake/status.json")).unwrap();
                }
                let ended = answered(&place, &[], "y\n");
                assert_eq!(place.changes_by_mise().len(), 1, "{case}: {ended:?}");
                let is_asked = ended.out.contains("would overwrite these");
                let found = (is_as_before, is_asked, copies(&place));
                if found != (true, true, 1) {
                    wrong.push(format!("{case}: {found:?}"));
                }
            }
        }
    }
    assert!(
        wrong.is_empty(),
        "(not recorded, asked about, copies): {wrong:#?}"
    );
}

/// The same in the apply itself: the hook before it keeps a copy of what was saved then, and `ws apply` asks, also
/// where the hook will keep none because a caller promised that there is one.
#[test]
fn what_is_saved_while_mise_calls_a_template_applied_is_kept_by_that_apply() {
    let mut wrong = Vec::new();
    for is_new in [false, true] {
        let place = agreed_or_new(&format!("applied-hook-{is_new}"), is_new);
        is_saved_at(&place, 1);
        let ended = place.ws(&["baseline", "snapshot"], &[]);
        assert!(ended.ok(), "{ended:?}");
        if copies(&place) != 1 {
            wrong.push(format!("the hook, {is_new}: {ended:?}"));
        }
        for more in OVERRIDES {
            let case = format!("applied-apply-{is_new}-{}", more.len());
            let place = agreed_or_new(&case, is_new);
            is_saved_at(&place, 1);
            let ended = answered(&place, more, "n\n");
            let is_asked = ended.out.contains("would overwrite these");
            if !is_asked || !place.changes_by_mise().is_empty() {
                wrong.push(format!("{case}: {ended:?}"));
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// mise deployed another content than the one on record, so it is asked once more, and that is when a person saves:
/// mise calls it applied both times, and the file was not the same before and after the second.
#[test]
fn what_is_saved_while_mise_is_asked_again_is_not_recorded() {
    let mut wrong = Vec::new();
    for args in [["baseline", "record"], ["baseline", "snapshot"]] {
        for is_new in [false, true] {
            let case = format!("again-{}-{is_new}", args[1]);
            let place = agreed_or_new(&case, is_new);
            place.world.write("home/.zshrc", "# me\nalias a=c\n");
            let before = recorded(&place);
            is_saved_at(&place, 2);
            let ended = place.ws(&args, &[]);
            assert!(ended.ok(), "{case}: {ended:?}");
            let kept = usize::from(args[1] == "snapshot");
            if recorded(&place) != before || copies(&place) != kept {
                wrong.push(format!("{case}: {:?} {ended:?}", recorded(&place)));
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// That one is shown with what mise would write there, and is rendered again right before it is applied, as any other:
/// what is rendered by then may be another content (a variable has changed).
#[test]
fn a_template_that_was_saved_meanwhile_is_rendered_again_before_it_is_applied() {
    for is_other in [false, true] {
        let place = agreed(&format!("again-rendered-{is_other}"));
        place.world.write("home/.zshrc", "# me\nalias a=c\n");
        place.world.write("home/saved", SAVED);
        let other = TEMPLATE_DIFF.replace("+1,2", "+1,3") + "+alias more=1\n";
        place.world.write("fake/other.txt", &other);
        let renders = "move-away\tfake/other.txt\tfake/diff.txt\n";
        let nth = if is_other { 4 } else { 99 };
        while_mise_answers(&place, &[(STATUS, 2, IS_SAVED), ("dot diff", nth, renders)]);
        let ended = place.ws(&["reconcile", "--apply", "~/.zshrc", "--yes"], &[]);
        assert!(ended.out.contains("-alias local=1"), "{ended:?}");
        let is_refused = ended.err.contains("what mise renders for ~/.zshrc");
        assert_eq!((is_refused, ended.ok()), (is_other, !is_other), "{ended:?}");
        assert_eq!(place.asked("dot apply"), usize::from(!is_other));
    }
}

/// What mise says of a template is about its live file as it was then. `ws` read an edit in it before; while mise
/// answers, the person puts back what mise deployed, with another mode, so mise says that only the mode differs. That
/// edit is not what mise deployed: it is not recorded, and once it is there again an apply asks about it.
#[test]
fn what_was_read_before_mise_rendered_is_not_taken_for_the_render() {
    let mut wrong = Vec::new();
    for is_new in [false, true] {
        let place = agreed_or_new(&format!("only-the-mode-{is_new}"), is_new);
        let before = recorded(&place);
        place.mise_says("differs");
        place.world.write("home/.zshrc", SAVED);
        place.world.write("home/saved", "# me\nalias a=b\n");
        let mode =
            "dotfile differs: ~/.zshrc\n  permissions differ: 0600 (current) -> 0644 (desired)\n";
        place.world.write("fake/diff.txt", mode);
        while_mise_answers(&place, &[("dot diff", 1, IS_SAVED)]);
        let ended = place.ws(&["reconcile", "--list"], &[]);
        assert!(ended.ok() && place.asked("dot diff") == 1, "{ended:?}");
        let is_as_before = recorded(&place) == before;
        place.world.write("home/.zshrc", SAVED);
        place.world.write("fake/diff.txt", TEMPLATE_DIFF);
        let ended = answered(&place, &[], "n\n");
        let is_asked = ended.out.contains("would overwrite these");
        if !is_as_before || !is_asked {
            wrong.push(format!(
                "{is_new}: {:?}, asked: {is_asked}",
                recorded(&place)
            ));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// mise is asked a second time where a template's content is not on record, and by then it names another checkout: what
/// is judged is that answer, so it is that one's root that counts. No variable lets it pass.
#[test]
fn an_answer_about_another_checkout_stops_the_apply_the_second_time_too() {
    let mut wrong = Vec::new();
    for more in OVERRIDES {
        let place = agreed(&format!("another-root-{}", more.len()));
        place.world.write("home/.zshrc", "# me\nalias a=c\n");
        let said = std::fs::read(place.world.root.join("fake/status.json")).unwrap();
        let mut said: serde_json::Value = serde_json::from_slice(&said).unwrap();
        for file in said["files"].as_array_mut().unwrap() {
            file["origin"]["config_root"] = serde_json::json!(place.world.root.join("elsewhere"));
        }
        place.world.write("fake/then.json", &said.to_string());
        while_mise_answers(&place, &[(STATUS, 2, IS_MANAGED)]);
        let ended = answered(&place, more, "y\n");
        let is_said = ended.err.contains("it would apply the wrong checkout");
        if ended.ok() || !is_said || !place.changes_by_mise().is_empty() {
            wrong.push(format!("{more:?}: {ended:?}"));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// mise names another checkout, and is asked a second time because of a template; then it says nothing that can be read,
/// or names no checkout at all. What it had said is not forgotten: no variable lets that apply go ahead.
#[test]
fn another_checkout_is_not_forgotten_where_mise_says_nothing_after_that() {
    let mut wrong = Vec::new();
    for then in ["nothing", "{\"files\": []}"] {
        for (n, more) in OVERRIDES.into_iter().enumerate() {
            let place = agreed(&format!("root-then-{}-{n}", then.len()));
            place.world.write("home/.zshrc", "# me\nalias a=c\n");
            let at = place.world.root.join("fake/status.json");
            let said = std::fs::read(&at).unwrap();
            let mut said: serde_json::Value = serde_json::from_slice(&said).unwrap();
            let elsewhere = place.world.root.join("elsewhere");
            for file in said["files"].as_array_mut().unwrap() {
                file["origin"]["config_root"] = serde_json::json!(elsewhere);
            }
            std::fs::write(&at, said.to_string()).unwrap();
            place.world.write("fake/then.json", then);
            while_mise_answers(&place, &[(STATUS, 2, IS_MANAGED)]);
            let ended = answered(&place, more, "y\n");
            let is_said = ended.err.contains("it would apply the wrong checkout");
            if ended.ok() || !is_said || !place.changes_by_mise().is_empty() {
                wrong.push(format!("{then} {more:?}: {ended:?}"));
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// mise says that a source is missing, and it is there again when `ws` looks: mise would write it. So what a person
/// has in the live file counts as any other edit, and the hook keeps a copy.
#[test]
fn a_source_that_is_there_again_is_not_missing() {
    let place = edited("there-again");
    place.mise_says("source_missing");
    let ended = answered(&place, &[], "n\n");
    assert!(ended.out.contains("would overwrite these"), "{ended:?}");
    let ended = place.ws(&["baseline", "snapshot"], &[]);
    assert!(ended.ok() && copies(&place) == 1, "{ended:?}");
    // (And where it is missing nothing is asked, as before: mise refuses the whole apply.)
    for (source, _, _) in FILES {
        std::fs::remove_file(place.world.checkout().join(source)).unwrap();
    }
    std::fs::remove_file(place.world.checkout().join("dotfiles/zshrc.tera")).unwrap();
    let ended = answered(&place, &[], "");
    assert!(
        ended.out.contains("no local edit would be overwritten"),
        "{ended:?}"
    );
}

/// By the last look mise cannot say what it manages: then nobody knows where the copies would go, and nothing is
/// changed, also where mise itself is to write nothing.
#[test]
fn where_mise_says_nothing_by_the_last_look_nothing_is_changed() {
    for args in [
        ["--record", "~/.rc"],
        ["--merge", "~/.both"],
        ["--apply", "~/.rc"],
    ] {
        for nth in [2, 3] {
            let place = edited(&format!("says-nothing{}-{nth}", args[0]));
            place
                .world
                .write("fake/no.rules", "dot status --json\t\t1\n");
            while_mise_answers(
                &place,
                &[(STATUS, nth, "move-away\tfake/no.rules\tfake/mise.rules\n")],
            );
            let before = place.everything();
            let ended = place.ws(&["reconcile", args[0], args[1], "--yes"], &[]);
            assert!(place.everything() == before, "{args:?} {nth}: {ended:?}");
            let is_said =
                ended.err.contains("nothing written") && ended.err.contains("what mise says");
            assert!(!ended.ok() && is_said, "{args:?} {nth}: {ended:?}");
        }
    }
}

/// What mise did deploy is recorded as ever, the first time too; and mise is asked twice only where a template's live
/// file is not what is on record.
#[test]
fn a_template_that_is_applied_is_recorded_as_before() {
    let place = agreed("applied-as-ever");
    let asked = |args: &[&str]| {
        let before = place.asked("dot status --json");
        let ended = place.ws(args, &[]);
        assert!(ended.ok() && ended.err.is_empty(), "{args:?}: {ended:?}");
        (place.asked("dot status --json") - before, ended)
    };
    assert_eq!(asked(&["baseline", "record"]).0, 1);
    assert_eq!(asked(&["baseline", "snapshot"]).0, 1);
    let deployed = "# me\nalias a=c\n";
    place.world.write("home/.zshrc", deployed);
    let (times, ended) = asked(&["baseline", "snapshot"]);
    let is_kept = !ended.out.contains("nothing to back up");
    assert!(times == 2 && !is_kept, "{times}: {ended:?}");
    let (times, ended) = asked(&["reconcile", "--list"]);
    let is_listed = ended.out.contains("~/.zshrc");
    assert!(times == 2 && !is_listed, "{times}: {ended:?}");
    assert_eq!(recorded(&place).as_deref(), Some(deployed));
    assert_eq!(asked(&["baseline", "record"]).0, 1);
    std::fs::remove_dir_all(place.dotfiles()).unwrap();
    assert_eq!(asked(&["baseline", "record"]).0, 2);
    assert_eq!(records(&place.index()), RECORDED);
}

/// The store's directory is a link that leads nowhere now (what it leads to may be away): that is said, not that
/// there is no such file.
#[test]
fn a_store_that_is_away_is_not_one_without_that_file() {
    let place = agreed("away");
    let digest = sha(&std::fs::read(place.index()).unwrap());
    let aside = place.world.root.join("aside");
    std::fs::rename(place.dotfiles(), &aside).unwrap();
    left::link_to_directory(&place.dotfiles(), &aside);
    std::fs::rename(&aside, place.world.root.join("away")).unwrap();
    let ended = place.ws(&["baseline", "put-back", &digest], &[]);
    assert_eq!(ended.code, Some(1), "{ended:?}");
    assert!(ended.err.contains("not put back as asked"), "{ended:?}");
    assert!(
        !ended.err.contains("no file that was to replace one"),
        "{ended:?}"
    );
}

/// Windows: an index that another program holds for a moment (endpoint protection reads what was written) is one
/// that is there: a change waits for it.
#[cfg(windows)]
#[test]
fn an_index_that_is_held_for_a_moment_is_waited_for() {
    let place = edited("held-index");
    let held = close_to_readers(&place.index());
    let ended = std::thread::scope(|scope| {
        scope.spawn(move || {
            std::thread::sleep(Duration::from_millis(400));
            drop(held);
        });
        place.ws(&["baseline", "snapshot"], &[])
    });
    assert!(ended.ok() && ended.out.contains("backed up"), "{ended:?}");
    // And what only opens the store, without that question: the list says what the index knows.
    let held = close_to_readers(&place.index());
    let ended = std::thread::scope(|scope| {
        scope.spawn(move || {
            std::thread::sleep(Duration::from_millis(400));
            drop(held);
        });
        place.ws(&["baseline", "status"], &[])
    });
    let is_read = ended.out.trim_end().ends_with(" file(s) recorded");
    assert!(is_read && !ended.out.contains(": 0 file"), "{ended:?}");
}

/// So is a dotfile that mise manages: a reconcile reads all of them, right after mise has named them.
#[cfg(windows)]
#[test]
fn a_dotfile_that_is_held_for_a_moment_is_waited_for() {
    let place = edited("held-dotfile");
    let held = close_to_readers(&place.world.home().join(".both"));
    let asked = place.world.root.join("fake/mise.calls");
    let _ = std::fs::remove_file(&asked);
    let args = ["reconcile", "--record", "~/.rc", "--yes"];
    let mut running = left::start(place.command(&args, &[]), "");
    while !asked.exists() && matches!(running.child.try_wait(), Ok(None)) {
        std::thread::sleep(Duration::from_millis(1));
    }
    std::thread::sleep(Duration::from_millis(400));
    drop(held);
    let ended = running.finish();
    assert!(ended.ok(), "{ended:?}");
    let recorded = std::fs::read(place.world.checkout().join("dotfiles/rc")).unwrap();
    assert_eq!(recorded, b"one\nlocal\n", "{ended:?}");
}

/// What a `ws` leaves that is killed while it writes, or right after it, before the file has its place: of a
/// file in the repo at the checkout's root, where mise deploys nothing from, also where the file is in a
/// directory that is deployed whole. Of a live one beside it, in the same directory (it gets that directory's
/// access rules): there `mise dot apply` never looks at it, and only `mise dot add <the directory>` would take
/// it, which no `ws` starts. The files themselves are what they were, and the next reconcile works.
#[test]
fn what_a_killed_reconcile_leaves() {
    let named = |dir: &Path| -> Vec<PathBuf> {
        let all = std::fs::read_dir(dir)
            .unwrap()
            .map(|entry| entry.unwrap().path());
        all.filter(|path| path.to_string_lossy().contains(".ws-tmp-"))
            .collect()
    };
    for (action, side) in [("--record", "repo"), ("--apply", "live")] {
        for during in [false, true] {
            if during && cfg!(windows) {
                println!("not shown here: a process that is ended in the middle of a write");
                continue;
            }
            let place = with_a_directory(&format!("killed-{side}-{during}"));
            let big = "0123456789abcde\n".repeat(4096);
            let (live, source) = ("home/d/a", "home/.config/mise/dotfiles/d/a");
            let (from, to) = if side == "repo" {
                (live, source)
            } else {
                (source, live)
            };
            place.world.write(from, &big);
            let world = place.world.root.file_name().unwrap().to_str().unwrap();
            let at = place.world.root.join(to);
            let was = std::fs::read(&at).unwrap();
            let args = ["reconcile", action, "~/d/a", "--yes"];
            let ended = if during {
                // (No file may have more than 16 KiB: the system ends who writes on.)
                let given = place.command(&args, &[]);
                let mut command = std::process::Command::new("/bin/bash");
                command.args(["-c", "ulimit -c 0 -f 16; exec \"$@\"", "sh"]);
                command.arg(given.get_program()).args(given.get_args());
                command.current_dir(given.get_current_dir().unwrap());
                for (name, value) in given.get_envs() {
                    match value {
                        Some(value) => command.env(name, value),
                        None => command.env_remove(name),
                    };
                }
                left::start(command, "").finish()
            } else {
                let fails = format!("killed:{world}/{to}");
                // (It is ended where its old file would be gone: that is put back below.)
                place.ws(&args, &[("WS_DEBUG_REPLACE", &fails)])
            };
            assert!(!ended.ok(), "{ended:?}");
            if during {
                assert_eq!(ended.code, None, "it was not ended: {ended:?}");
                assert_eq!(std::fs::read(&at).unwrap(), was, "{ended:?}");
            } else {
                std::fs::write(&at, &was).unwrap();
            }
            let (checkout, home) = (place.world.checkout(), place.world.home());
            let where_it_is = match side {
                "repo" => checkout.clone(),
                _ => home.join("d"),
            };
            let left = named(&where_it_is);
            assert_eq!(left.len(), 1, "{side}, during: {during}: {ended:?}");
            let size = std::fs::read(&left[0]).unwrap().len();
            assert_eq!(size < big.len(), during, "{size}");
            let mut all = named(&checkout);
            for dir in [checkout.join("dotfiles/d"), home.join("d"), home.clone()] {
                all.extend(named(&dir));
            }
            assert_eq!(all, left, "{side}, during: {during}");
            // It is no file that is reconciled, and the next one works.
            let ended = place.ws(&["reconcile", "--list"], &[]);
            assert!(!ended.out.contains(".ws-tmp-"), "{ended:?}");
            let ended = place.ws(&args, &[]);
            assert!(ended.ok(), "{ended:?}");
            assert_eq!(std::fs::read(&at).unwrap(), big.as_bytes());
            assert_eq!(named(&where_it_is), left);
        }
    }
}

/// The directory for what is kept cannot be used: the merged file is kept all the same, whole, and named, and a
/// conflict is not given to an editor, because what is made of it would have no place.
#[test]
fn a_merged_file_is_kept_whatever_the_directory_for_it_is() {
    type Made = fn(&Path) -> bool;
    let kinds: [(&str, Made); 3] = [
        ("a file", |at| std::fs::write(at, b"").is_ok()),
        ("a link to a directory", |at| {
            let theirs = at.with_file_name("theirs");
            std::fs::create_dir(&theirs).unwrap();
            left::link_to_directory(at, &theirs);
            true
        }),
        ("a link to nowhere", |at| {
            left::link(at, &at.with_file_name("nowhere"))
        }),
    ];
    for (n, (what, make)) in kinds.into_iter().enumerate() {
        let place = edited(&format!("no-place-{n}"));
        if !make(&place.dotfiles().join("kept")) {
            continue;
        }
        let world = place.world.root.file_name().unwrap().to_str().unwrap();
        let gone = format!("gone:{world}/home/.both");
        let gone = [("WS_DEBUG_REPLACE", gone.as_str())];
        let ended = place.ws(&["reconcile", "--merge", "~/.both", "--yes"], &gone);
        assert_eq!(ended.code, Some(1), "{what}: {ended:?}");
        let left = left_for(&place.world.home(), ".both");
        assert_eq!(left.len(), 1, "{what}: the merged file is lost: {ended:?}");
        assert_eq!(std::fs::read(&left[0]).unwrap(), b"A\nb\nc\nd\nE\n");
        assert!(
            ended.err.contains(&left[0].display().to_string()),
            "{ended:?}"
        );
        let theirs = std::fs::read_dir(place.dotfiles().join("theirs"));
        assert_eq!(
            theirs.into_iter().flatten().count(),
            0,
            "it is behind the link"
        );

        let place = edited(&format!("no-place-conflict-{n}"));
        make(&place.dotfiles().join("kept"));
        place
            .world
            .write("home/.config/mise/dotfiles/both", "Z\nb\nc\nd\ne\n");
        let ended = place.session("!key:alt-m:~/.both", "n\n", &[]);
        assert!(
            ended.err.contains("nothing was opened"),
            "{what}: {ended:?}"
        );
        assert!(!place.was_started("ws-test-editor"), "{what}: {ended:?}");
    }
}

/// A conflict that a person has resolved, and then cannot be written, because the index went while
/// the editor was open: nothing is changed, and what they made of it is kept and named.
#[test]
fn what_was_made_of_a_conflict_is_kept() {
    let conflict = |case: &str| {
        let place = edited(case);
        place
            .world
            .write("home/.config/mise/dotfiles/both", "Z\nb\nc\nd\ne\n");
        place.world.write("fake/resolved.txt", "resolved by hand\n");
        place
            .world
            .write("fake/ws-test-editor.export", "--resolve\tresolved.txt\n");
        place
    };
    let pick = "!key:alt-m:~/.both";
    let editor = [("WS_EDITOR", "ws-test-editor --resolve")];
    let whole = conflict("resolved-whole");
    let ended = whole.session(pick, "y\n\n", &editor);
    let live = whole.world.home().join(".both");
    assert_eq!(
        std::fs::read(live).unwrap(),
        b"resolved by hand\n",
        "{ended:?}"
    );
    assert!(!ended.err.contains("is kept"), "{ended:?}");

    let place = conflict("resolved");
    place.world.write("fake/ws-test-editor.between", INTERRUPT);
    place
        .world
        .write("fake/ws-test-editor.between-at", "--resolve\t1\n");
    let before = place.everything();
    let ended = place.session(pick, "y\n\n", &editor);
    let left = left_for(&place.dotfiles(), INDEX);
    says_interrupted(&ended, &left[0]);
    let home = |all: BTreeMap<PathBuf, String>| -> BTreeMap<PathBuf, String> {
        let is_in = |path: &Path| path.starts_with(place.world.home());
        all.into_iter().filter(|(path, _)| is_in(path)).collect()
    };
    assert_eq!(home(place.everything()), home(before), "{ended:?}");
    let kept: Vec<PathBuf> = all_of(&place.dotfiles().join("kept")).into_keys().collect();
    let is_it = |path: &&PathBuf| std::fs::read(path).is_ok_and(|it| it == b"resolved by hand\n");
    let kept = kept
        .iter()
        .find(is_it)
        .unwrap_or_else(|| panic!("it is lost: {ended:?}"));
    assert!(ended.err.contains("is kept"), "{ended:?}");
    let dir = kept.parent().unwrap().display().to_string();
    assert!(ended.err.contains(&dir), "{ended:?}");
}

/// What a person made of a conflict, however the merge ends then: it is there afterwards, private, and named,
/// unless it was written where it belongs, or nothing was made of it.
#[test]
fn what_was_made_of_a_conflict_outlives_a_failure_after_it() {
    let pick = "!key:alt-m:~/.both";
    let by_hand = "resolved by hand\n";
    let half = "<<<<<<< live\nmine\n=======\ntheirs\n>>>>>>> repo\n";
    for (what, editor, status, text, typed, fails, is_kept) in [
        ("written", "--resolve", "0", by_hand, "y\n\n", "", false),
        ("declined", "--resolve", "0", by_hand, "n\n\n", "", true),
        (
            "the disk",
            "--resolve",
            "0",
            by_hand,
            "y\n\n",
            "refused",
            true,
        ),
        ("the editor", "--resolve", "3", by_hand, "\n\n", "", true),
        ("nothing", "--look", "3", by_hand, "\n\n", "", false),
        ("half of it", "--resolve", "0", half, "n\n\n", "", true),
        ("again", "--resolve", "0", half, "y\n\n", "", true),
    ] {
        let place = edited(&format!("made-{}", what.replace(' ', "-")));
        place
            .world
            .write("home/.config/mise/dotfiles/both", "Z\nb\nc\nd\ne\n");
        let before = std::fs::read(place.world.home().join(".both")).unwrap();
        place.world.write("fake/resolved.txt", text);
        place
            .world
            .write("fake/ws-test-editor.export", "--resolve\tresolved.txt\n");
        place.world.write("fake/ws-test-editor.exit", status);
        if what == "again" {
            // (The editor cannot be started when it is to be opened a second time. On Unix it is gone with
            // its directory, because there it is a link that leads out of the world. On Windows a directory
            // has its name: the stand-in looks for its own file once more before it ends.)
            let steps = if cfg!(windows) {
                "move-away\tbin/ws-test-editor.exe\tbin/gone.exe\nmake-dir\tbin/ws-test-editor.exe\n"
            } else {
                "move-away\tbin\tgone\n"
            };
            place.world.write("fake/ws-test-editor.between", steps);
            place
                .world
                .write("fake/ws-test-editor.between-at", "--resolve\t1\n");
        }
        let world = place.world.root.file_name().unwrap().to_str().unwrap();
        let editor = format!("ws-test-editor {editor}");
        let mut set = vec![("WS_EDITOR", editor.as_str())];
        let fails = format!("{fails}:{world}/home/.both");
        if !fails.starts_with(':') {
            set.push(("WS_DEBUG_REPLACE", &fails));
        }
        let ended = place.session(pick, typed, &set);
        let now = std::fs::read(place.world.home().join(".both")).unwrap();
        assert_eq!(now == before, what != "written", "{what}: {ended:?}");
        let is_started = !ended.err.contains("could not start");
        assert_eq!(is_started, what != "again", "{what}: {ended:?}");
        let kept = place.dotfiles().join("kept");
        let made: Vec<PathBuf> = std::fs::read_dir(&kept)
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .collect();
        assert_eq!(made.len(), usize::from(is_kept), "{what}: {ended:?}");
        assert_eq!(ended.err.contains("is kept"), is_kept, "{what}: {ended:?}");
        if let Some(dir) = made.first() {
            assert!(ended.err.contains(&dir.display().to_string()), "{ended:?}");
            let file = dir.join(".both.merged");
            assert_eq!(std::fs::read(&file).unwrap(), text.as_bytes(), "{what}");
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let mode = |path: &Path| path.metadata().unwrap().permissions().mode() & 0o7777;
                assert_eq!((mode(dir), mode(&kept)), (0o700, 0o700));
            }
        }
    }
}

/// An editor that ends before anything was saved leaves what was not in a file of its own, beside the one that
/// it was given: that is a person's work too.
#[test]
fn what_an_editor_leaves_beside_the_merge_is_kept() {
    let place = edited("swap-file");
    place
        .world
        .write("home/.config/mise/dotfiles/both", "Z\nb\nc\nd\ne\n");
    place.world.write("fake/ws-test-editor.exit", "3");
    place.world.write("fake/ws-test-editor.hold", "20");
    place.world.person(&["!key:alt-m:~/.both"], "\n\n");
    let editor = [("WS_EDITOR", "ws-test-editor --look")];
    let mut running = left::start(place.command(&["reconcile"], &editor), "\n\n");
    let ready = place.world.root.join("work").join("ws-test-editor.ready");
    while !ready.exists() {
        assert!(
            running.child.try_wait().unwrap().is_none(),
            "no editor was opened"
        );
        std::thread::sleep(Duration::from_millis(2));
    }
    let made = || {
        let kept = std::fs::read_dir(place.dotfiles().join("kept")).unwrap();
        let mut kept: Vec<PathBuf> = kept.map(|entry| entry.unwrap().path()).collect();
        assert!(kept.len() <= 1, "{kept:?}");
        kept.pop()
    };
    let dir = made().expect("a directory for the merge");
    std::fs::write(dir.join(".both.merged.swp"), "not saved\n").unwrap();
    place.world.write("work/stop", "");
    let ended = running.finish();
    assert_eq!(made().as_ref(), Some(&dir), "{ended:?}");
    let own = std::fs::read(dir.join(".both.merged.swp")).unwrap();
    assert_eq!(own, b"not saved\n");
    assert!(ended.err.contains(&dir.display().to_string()), "{ended:?}");
}

/// The index is put back while the lock of the registry cannot be had: that one has nothing to do with it.
#[test]
fn an_index_is_put_back_whatever_the_lock_of_the_registry_is() {
    for (what, digest_is_one) in [("held", true), ("a directory", true), ("held", false)] {
        let place = agreed(&format!("two-locks-{}-{digest_is_one}", what.len()));
        let left = place.interrupt();
        let whole = std::fs::read(&left).unwrap();
        let lock = place.world.root.join("state").join("workspaces.lock");
        let held = if what == "held" {
            let file = std::fs::File::create(&lock).unwrap();
            file.lock().unwrap();
            Some(file)
        } else {
            std::fs::create_dir(&lock).unwrap();
            None
        };
        let digest = sha(if digest_is_one { &whole } else { b"another" });
        let bound = [("WS_DEBUG_REGISTRY_LOCK_MS", "50")];
        let ended = place.ws(&["baseline", "put-back", &digest], &bound);
        drop(held);
        assert_eq!(ended.ok(), digest_is_one, "{what}: {ended:?}");
        let now = std::fs::read(place.index()).ok();
        assert_eq!(now, digest_is_one.then_some(whole), "{what}: {ended:?}");
        if !digest_is_one {
            // (The registry was not looked at, so it is not said that there is none.)
            assert!(ended.err.contains("lock"), "{ended:?}");
        }
        assert!(left.exists());
    }
}

/// The registry cannot be put back, and the index's lock cannot be had either: both are said, because the
/// first may be that something else has the registry's place now.
#[test]
fn a_recovery_that_fails_twice_says_both() {
    let place = agreed("both-fail");
    let state = place.world.root.join("state");
    let whole = b"{\"version\": 1, \"workspaces\": {}}";
    std::fs::write(state.join(".workspaces.json.ws-tmp-77"), whole).unwrap();
    std::fs::remove_file(place.dotfiles().join("baseline.lock")).unwrap();
    std::fs::create_dir(place.dotfiles().join("baseline.lock")).unwrap();
    let ended = place.ws(
        &["baseline", "put-back", &sha(whole)],
        &[("WS_DEBUG_REPLACE", "refused:workspaces.json")],
    );
    assert_eq!(ended.code, Some(1), "{ended:?}");
    assert!(ended.err.contains("workspaces.json"), "{ended:?}");
    assert!(ended.err.contains("baseline.lock"), "{ended:?}");
}

/// Files that were written and could not be recorded: that is what is said, not that all is done,
/// and the reason is there. The status is 0, as it was.
#[test]
fn a_reconcile_that_is_not_recorded_does_not_say_done() {
    let place = edited("unrecorded");
    let refused = [("WS_DEBUG_REPLACE", "refused:baseline.json")];
    let ended = place.ws(&["reconcile", "--record", "~/.rc", "--yes"], &refused);
    assert_eq!(ended.code, Some(0), "{ended:?}");
    let source = place.world.checkout().join("dotfiles").join("rc");
    assert_eq!(std::fs::read(source).unwrap(), b"one\nlocal\n");
    assert!(!ended.out.contains("done:"), "{ended:?}");
    assert!(
        ended.out.contains("written, but not recorded: record"),
        "{ended:?}"
    );
    assert!(ended.err.contains("baselines not saved: "), "{ended:?}");
    assert!(!ended.err.contains("()"), "an empty reason: {ended:?}");
}

/// A kept index beside a good one stops the clean-up of stored contents: said when there is one to
/// remove, with what does it and what to do; and not otherwise.
#[test]
fn a_kept_index_that_stops_the_clean_up_is_said() {
    let place = agreed("clean-up");
    let kept = place.dotfiles().join(".baseline.json.ws-tmp-77");
    std::fs::copy(place.index(), &kept).unwrap();
    let ended = place.ws(&["baseline", "record"], &[]);
    assert_eq!((ended.code, ended.err.as_str()), (Some(0), ""), "{ended:?}");
    let changed = |text: &str| {
        place.world.write("home/.new", text);
        place.world.write("home/.config/mise/dotfiles/new", text);
        place.ws(&["baseline", "record"], &[])
    };
    let ended = changed("newer\n");
    assert_eq!(ended.code, Some(0), "{ended:?}");
    let of_the_kept = sha(b"new\n");
    assert!(place.blobs().contains(&of_the_kept));
    assert!(ended.err.contains("not cleaned up"), "{ended:?}");
    assert!(ended.err.contains(&kept.display().to_string()), "{ended:?}");
    std::fs::remove_file(&kept).unwrap();
    let ended = changed("newest\n");
    assert_eq!((ended.code, ended.err.as_str()), (Some(0), ""), "{ended:?}");
    assert!(!place.blobs().contains(&of_the_kept));
}

// --- the store itself -------------------------------------------------------------------------------

const WAIT: Duration = Duration::from_millis(200);

/// A store that was opened before the interruption, with something to save: it begins no other index.
#[test]
fn a_store_opened_before_saves_nothing() {
    let place = agreed("opened");
    let mut store = Store::open_waiting(&place.dotfiles(), &place.home(), WAIT);
    assert_eq!(store.state(), &IndexState::Ok);
    assert!(store.record(".later", b"later\n", "~/.later", "test"));
    let left = place.interrupt();
    let blobs = place.blobs();
    assert!(!store.save(), "it was saved");
    assert!(!place.index().exists(), "another index was begun");
    assert_eq!(place.blobs(), blobs);
    // Once the index is back, what was to be saved is saved beside everything that was there.
    std::fs::rename(&left, place.index()).unwrap();
    assert!(store.save());
    assert_eq!(
        records(&place.index()),
        [".both", ".later", ".new", ".rc", ".two", ".zshrc"]
    );
}

/// The index goes, and nothing says that there was one, but for the store that had read it before: that is
/// the last whole copy. It is kept, no other index is begun, and no stored content is removed.
#[test]
fn an_index_that_goes_while_it_is_open_is_not_begun_anew() {
    let place = agreed("goes-while-open");
    let mut store = Store::open_waiting(&place.dotfiles(), &place.home(), WAIT);
    assert!(store.record(".later", b"later\n", "~/.later", "test"));
    let blobs = place.blobs();
    std::fs::remove_file(place.index()).unwrap();
    assert!(!store.save(), "it was saved");
    assert!(!place.index().exists(), "another index was begun");
    assert!(blobs.iter().all(|blob| place.blobs().contains(blob)));
    let left = left_for(&place.dotfiles(), INDEX);
    assert_eq!(left.len(), 1);
    assert_eq!(
        records(&left[0]),
        [".both", ".later", ".new", ".rc", ".two", ".zshrc"]
    );
    // (And every other one knows of it.)
    let ended = place.ws(&["baseline", "status"], &[]);
    says_interrupted(&ended, &left[0]);
    assert!(the_command(&ended.err, &left[0]).is_some(), "{ended:?}");
}

/// The store's lock, as another process holds it: until it is dropped.
fn held(place: &Place) -> std::fs::File {
    let lock = std::fs::File::options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(place.dotfiles().join("baseline.lock"))
        .unwrap();
    lock.lock().unwrap();
    lock
}

/// The file beside the index goes while the lock is waited for in vain (whoever holds it may be at
/// just that): nobody can say then that there was never an index, so it is not begun.
#[test]
fn one_that_goes_while_the_lock_is_waited_for_is_no_none_yet() {
    let place = agreed("locked-gone");
    let left = place.interrupt();
    let lock = held(&place);
    let (dir, home) = (place.dotfiles(), place.home());
    let wait = Duration::from_secs(2);
    let mut store = std::thread::scope(|scope| {
        let opening = scope.spawn(|| Store::open_waiting(&dir, &home, wait));
        std::thread::sleep(wait / 2);
        std::fs::remove_file(&left).unwrap();
        opening.join().unwrap()
    });
    assert!(
        matches!(store.state(), IndexState::Unreadable(_)),
        "{:?}",
        store.state()
    );
    assert!(store.read_only());
    assert!(!store.record(".later", b"later\n", "~/.later", "test"));
    drop(lock);
    store.save();
    assert!(!place.index().exists());
}

/// While another process holds the lock, an index that is not there is no "none yet".
#[test]
fn without_the_lock_an_uncertain_index_is_not_an_empty_one() {
    let place = agreed("locked");
    place.interrupt();
    let lock = held(&place);
    let mut store = Store::open_waiting(&place.dotfiles(), &place.home(), WAIT);
    assert!(store.read_only(), "it can be written: {:?}", store.state());
    assert!(!store.record(".later", b"later\n", "~/.later", "test"));
    store.save();
    drop(lock);
    assert!(!place.index().exists());
}

/// A state directory that cannot be listed may hold one: nothing is recorded, and nothing removed.
/// And beside an index that is there, no stored content is removed either.
#[cfg(unix)]
#[test]
fn a_directory_that_cannot_be_listed_is_not_an_empty_one() {
    use std::os::unix::fs::PermissionsExt;
    let place = agreed("closed");
    if left::reads_anything(&place.world.root) {
        return;
    }
    let dir = place.dotfiles();
    let mode =
        |mode| std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(mode)).unwrap();
    // A stored content that no record names, which a save removes as a rule.
    let stray = dir.join("blobs").join(sha(b"stray"));
    std::fs::write(&stray, b"stray").unwrap();
    let mut store = Store::open_waiting(&dir, &place.home(), WAIT);
    assert!(store.record(".later", b"later\n", "~/.later", "test"));
    mode(0o300);
    let saved = store.save();
    mode(0o700);
    assert!(saved, "the index is there and can be written");
    assert!(
        stray.exists(),
        "a content was removed though the directory could not be listed"
    );
    assert!(store.record(".last", b"last\n", "~/.last", "test") && store.save());
    assert!(!stray.exists(), "as a rule it is removed");

    let left = place.interrupt();
    assert!(store.record(".never", b"never\n", "~/.never", "test"));
    mode(0o300);
    let saved = store.save();
    mode(0o700);
    assert!(!saved && !place.index().exists(), "another index was begun");
    assert!(left.exists());
}

// --- the recovery -------------------------------------------------------------------------------------

/// An index with one record, as a file that was to be the index, and its stored content.
fn candidate(place: &Place, end: &str, key: &str, content: &[u8]) -> PathBuf {
    let mut store = Store::open_waiting(&place.dotfiles(), &place.home(), WAIT);
    assert!(store.record(key, content, &format!("~/{key}"), "test") && store.save());
    let path = place.dotfiles().join(format!(".{INDEX}.ws-tmp-{end}"));
    std::fs::rename(place.index(), &path).unwrap();
    path
}

/// Two whole ones that name different contents: whichever is put back first, what the other names
/// is still there afterwards, through later saves, for as long as it lies there.
#[test]
fn the_contents_that_another_choice_needs_stay() {
    let shell = &shells()[0];
    for first in [0, 1] {
        let place = agreed(&format!("choices-{first}"));
        std::fs::remove_file(place.index()).unwrap();
        // (Each is made in turn, with the other one out of the way.)
        let aside = place.world.root.join("aside");
        let contents: [&[u8]; 2] = [b"content of the first\n", b"content of the second\n"];
        let one = candidate(&place, "77", ".one", contents[0]);
        std::fs::rename(&one, &aside).unwrap();
        // (Its content is no longer named by anything that is there: it is put back.)
        let two = candidate(&place, "78-0123456789abcdef", ".two-of-them", contents[1]);
        std::fs::rename(&aside, &one).unwrap();
        for content in contents {
            std::fs::write(place.dotfiles().join("blobs").join(sha(content)), content).unwrap();
        }
        let left = [one, two];
        let keys = [".one", ".two-of-them"];

        let ended = place.ws(&["baseline", "status"], &[]);
        let lines = left
            .each_ref()
            .map(|file| the_command(&ended.err, file).expect("a command for each"));
        let recovered = recover(
            shell,
            &lines[first],
            &place.world.root,
            &place.world.root.join("state"),
        );
        assert!(recovered.ok(), "{recovered:?}");
        let mut store = Store::open_waiting(&place.dotfiles(), &place.home(), WAIT);
        assert_eq!(store.content(keys[first]).as_deref(), Some(contents[first]));
        // Two saves, each of which would clean up as a rule.
        for n in 0..2 {
            assert!(store.record(".later", format!("{n}").as_bytes(), "~/.later", "test"));
            assert!(store.save());
        }
        let second = 1 - first;
        let blob = place.dotfiles().join("blobs").join(sha(contents[second]));
        assert!(blob.exists(), "the other choice has lost its content");
        // The person changes their mind: the first is moved away, and the other is put back.
        std::fs::rename(place.index(), place.world.root.join("moved-away")).unwrap();
        let recovered = recover(
            shell,
            &lines[second],
            &place.world.root,
            &place.world.root.join("state"),
        );
        assert!(recovered.ok(), "{recovered:?}");
        let store = Store::open_waiting(&place.dotfiles(), &place.home(), WAIT);
        assert_eq!(
            store.content(keys[second]).as_deref(),
            Some(contents[second])
        );
        assert_eq!(left_for(&place.dotfiles(), INDEX), left);
    }
}

/// Finding 28, for the index: two whole ones, and another program that has the second one put back.
#[test]
fn another_index_is_not_put_back_for_the_one_that_was_chosen() {
    // (Whole in every world of these cases only if it names no home, as one from before that did not.)
    let homeless = |path: &Path| {
        let doc = std::fs::read(path).unwrap();
        let mut doc: serde_json::Value = serde_json::from_slice(&doc).unwrap();
        doc.as_object_mut().unwrap().remove("home");
        serde_json::to_vec(&doc).unwrap()
    };
    let theirs = {
        let place = agreed("another-theirs");
        let mut store = Store::open_waiting(&place.dotfiles(), &place.home(), WAIT);
        assert!(store.record(".theirs", b"theirs\n", "~/.theirs", "test") && store.save());
        homeless(&place.index())
    };
    left::another_whole_one_is_not_put_back(&theirs, |case| {
        let place = agreed(&format!("another-{case}"));
        std::fs::write(place.index(), homeless(&place.index())).unwrap();
        let kept = place.interrupt();
        let said = place.ws(&["baseline", "status"], &[]).err;
        let line = the_command(&said, &kept).unwrap();
        let (at, root) = (place.index(), place.world.root.clone());
        (place, at, kept, line, root)
    });
}

#[test]
fn of_two_indexes_put_back_at_once_one_is() {
    let place = agreed("at-once");
    // (Each is made in turn, with the other one out of the way.)
    let one = candidate(&place, "77", ".one", b"one\n");
    let aside = place.world.root.join("aside");
    std::fs::rename(&one, &aside).unwrap();
    let two = candidate(&place, "78", ".two-of-them", b"two\n");
    std::fs::rename(&aside, &one).unwrap();
    let said = place.ws(&["baseline", "status"], &[]).err;
    let lines = [&one, &two].map(|file| the_command(&said, file).unwrap());
    left::only_one_of_two_is_put_back(
        &place.index(),
        [&one, &two],
        [&lines[0], &lines[1]],
        &place.world.root,
        &place.world.root.join("state"),
    );
}

/// What other `ws` do in the same moment: each record or reconcile either refuses, because it came before, or
/// is made in what was put back. No other index is begun, no record of it is lost, and no stored content.
#[test]
fn a_recovery_among_other_ws_at_work() {
    for round in 0..4 {
        let place = edited(&format!("at-work-{round}"));
        let left = place.interrupt();
        let said = place.ws(&["baseline", "status"], &[]).err;
        let line = the_command(&said, &left).unwrap();
        let root = &place.world.root;
        let (blobs, state) = (place.blobs(), root.join("state"));
        let ws = |args: &[&str]| left::start(place.command(args, &[]), "");
        let first = ws(&["reconcile", "--record", "~/.rc", "--yes"]);
        let recovery = left::start(
            left::as_a_person_would(&shells()[0], &line, root, &state),
            "",
        );
        let others = [ws(&["baseline", "record"]), ws(&["baseline", "snapshot"])];
        let recovery = recovery.finish();
        assert!(recovery.ok(), "{recovery:?}");
        let recorded = first.finish();
        let others = others.map(left::Running::finish);
        assert_eq!(others[0].code, Some(0), "{others:?}");
        assert_eq!(records(&place.index()), RECORDED, "{recorded:?}");
        let live = std::fs::read(place.world.home().join(".rc")).unwrap();
        let store = Store::open_waiting(&place.dotfiles(), &place.home(), WAIT);
        let is_recorded = store.content(".rc").unwrap() == live;
        assert_eq!(is_recorded, recorded.ok(), "{recorded:?}");
        let now = place.blobs();
        assert!(
            blobs.iter().all(|blob| now.contains(blob)),
            "a content is gone"
        );
    }
}

/// One that is ended right before it has put the index back has changed nothing that matters, and the same
/// line works.
#[test]
fn a_recovery_that_is_ended_halfway_loses_nothing() {
    let place = agreed("halfway");
    let left = place.interrupt();
    let (before, blobs) = (what_is(&left), place.blobs());
    let said = place.ws(&["baseline", "status"], &[]).err;
    let line = the_command(&said, &left).unwrap();
    let state = place.world.root.join("state");
    let mut command = left::as_a_person_would(&shells()[0], &line, &place.world.root, &state);
    command.env("WS_DEBUG_REPLACE", format!("killed:{INDEX}"));
    let ended = left::start(command, "").finish();
    assert!(!ended.ok() && !place.index().exists(), "{ended:?}");
    assert_eq!(left_for(&place.dotfiles(), INDEX).len(), 2, "{ended:?}");
    let ended = recover(&shells()[0], &line, &place.world.root, &state);
    assert!(ended.ok(), "{ended:?}");
    assert_eq!(records(&place.index()), RECORDED);
    assert_eq!((what_is(&left), place.blobs()), (before, blobs));
}

/// One that is no index of this home and this version is named, and no command is given for it.
#[test]
fn an_index_of_another_home_or_version_is_not_offered() {
    let place = agreed("foreign");
    let whole = std::fs::read_to_string(place.index()).unwrap();
    let left = place.interrupt();
    let changes = [
        ("\"version\": 1", "\"version\": 2"),
        ("\"home\": \"", "\"home\": \"/another"),
        ("\"files\": {", "\"files\": [{"),
    ];
    for (from, to) in changes {
        assert_eq!(whole.matches(from).count(), 1, "{from}: {whole}");
        std::fs::write(&left, whole.replace(from, to)).unwrap();
        let ended = place.ws(&["baseline", "status"], &[]);
        says_interrupted(&ended, &left);
        assert!(ended.err.contains("not usable"), "{to}: {ended:?}");
        assert_eq!(the_command(&ended.err, &left), None, "{to}: {ended:?}");
        // (Nor is it put back for a person who worked its digest out.)
        let digest = sha(&std::fs::read(&left).unwrap());
        let ended = place.ws(&["baseline", "put-back", &digest], &[]);
        assert_eq!(ended.code, Some(1), "{to}: {ended:?}");
        assert!(!place.index().exists() && left.exists(), "{to}: {ended:?}");
    }
}

/// After the recovery, and once the kept file is deleted as the message says, everything that was
/// refused works again, and every record is there.
#[test]
fn after_the_recovery_all_goes_on() {
    let place = edited("recovered");
    let left = place.interrupt();
    let ended = place.ws(&["baseline", "status"], &[]);
    assert!(ended.err.contains("whole, 5 entries"), "{ended:?}");
    let line = the_command(&ended.err, &left).expect("a command to put it back");
    assert!(ended.err.contains("delete these files"), "{ended:?}");
    assert!(
        recover(
            &shells()[0],
            &line,
            &place.world.root,
            &place.world.root.join("state")
        )
        .ok()
    );
    std::fs::remove_file(&left).unwrap();
    for args in [
        &["baseline", "snapshot"][..],
        &["baseline", "record"],
        &["reconcile", "--record", "~/.rc", "--yes"],
        &["record"],
    ] {
        let ended = place.ws(args, &[]);
        assert_eq!(
            (ended.code, ended.err.as_str()),
            (Some(0), ""),
            "{args:?}: {ended:?}"
        );
    }
    assert_eq!(records(&place.index()), RECORDED);
}

// --- what the review of 0.3.1 found -----------------------------------------------------------------

/// The checkout's own catalogue, whose rows the palette offers.
const CATALOGUE: &str = include_str!("../../../scripts/ws/actions.toml");

/// `ws` alone, with a person at it: the rows that are picked, and what is typed.
fn palette(place: &Place, picks: &[&str], typed: &str, more: &[(&str, &str)]) -> Ended {
    place
        .world
        .write("home/.config/mise/scripts/ws/actions.toml", CATALOGUE);
    place.world.person(picks, typed);
    left::start(place.command(&[], more), typed).finish()
}

/// The palette's two rows that have mise change a managed file's source: with an index that was
/// interrupted before, and with one that goes while the palette is open, whatever is set.
#[test]
fn the_palette_records_and_edits_nothing() {
    let rows: [(&str, &[&str], &str, &str); 2] = [
        ("dot add", &["Record changed file entries"], "y\n", "fzf"),
        (
            "dot edit",
            &["Edit a dotfile's source", "~/.rc"],
            "",
            "mise",
        ),
    ];
    let mut wrong = Vec::new();
    for (n, (starts, picks, typed, who)) in rows.into_iter().enumerate() {
        let whole = edited(&format!("palette-{n}-whole"));
        let ended = palette(&whole, picks, typed, &[]);
        assert!(
            ended.ok()
                && whole
                    .changes_by_mise()
                    .iter()
                    .any(|call| call.contains(starts)),
            "{starts}: not even beside a whole index: {ended:?}"
        );
        for (m, set) in OVERRIDES.into_iter().enumerate() {
            for goes_later in [false, true] {
                let place = edited(&format!("palette-{n}-{m}-{goes_later}"));
                if goes_later {
                    place.world.write(&format!("fake/{who}.between"), INTERRUPT);
                    place
                        .world
                        .write("fake/mise.between-at", "dot status --json\t1\n");
                } else {
                    place.interrupt();
                }
                let ended = palette(&place, picks, typed, set);
                assert!(
                    !place.index().exists(),
                    "{starts}: not interrupted: {ended:?}"
                );
                let is_said = ended.err.contains("nothing was changed");
                if ended.ok() || !is_said || !place.changes_by_mise().is_empty() {
                    println!("{starts} {set:?} {goes_later}: {ended:?}");
                    wrong.push(format!("{starts} {set:?} later: {goes_later}"));
                }
            }
        }
    }
    assert!(wrong.is_empty(), "these went ahead: {wrong:?}");
}

/// And one that goes while the palette waits for the answer to its question.
#[test]
fn the_palette_looks_after_its_question() {
    use std::io::Write;
    let place = edited("palette-question");
    place
        .world
        .write("home/.config/mise/scripts/ws/actions.toml", CATALOGUE);
    place.world.person(&["Record changed file entries"], "y\n");
    let shown = place.world.root.join("shown");
    let mut command = place.command(&[], &[]);
    command
        .stdin(std::process::Stdio::piped())
        .stdout(std::fs::File::create(&shown).unwrap())
        .stderr(std::process::Stdio::piped());
    let mut child = command.spawn().unwrap();
    let begun = std::time::Instant::now();
    while !std::fs::read_to_string(&shown).unwrap().contains("[y/N]") {
        if begun.elapsed() > Duration::from_secs(30) {
            let _ = child.kill();
            panic!("nothing was asked: {:?}", child.wait_with_output());
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    place.interrupt();
    let _ = child.stdin.take().unwrap().write_all(b"y\n");
    let ended = child.wait_with_output().unwrap();
    let said = String::from_utf8_lossy(&ended.stderr);
    assert_eq!(ended.status.code(), Some(1), "{said}");
    assert!(said.contains("nothing was changed"), "{said}");
    assert_eq!(place.changes_by_mise(), Vec::<String>::new());
}

/// The same link stops every change, whatever is set: what the index says there cannot be told.
#[cfg(unix)]
#[test]
fn an_index_that_is_a_link_to_nowhere_stops_a_change() {
    let place = edited("link-stops");
    std::fs::rename(place.index(), place.world.root.join("away.json")).unwrap();
    std::os::unix::fs::symlink(place.world.root.join("nowhere"), place.index()).unwrap();
    for set in OVERRIDES {
        for (args, code) in [
            (&["baseline", "snapshot"][..], 3),
            (&["edit", "~/.rc"], 1),
            (&["record"], 1),
            (&["apply"], 1),
            (&["reconcile", "--apply", "~/.rc", "--yes"], 1),
        ] {
            let ended = place.ws(args, set);
            assert_eq!(ended.code, Some(code), "{args:?} {set:?}: {ended:?}");
        }
    }
    assert_eq!(place.changes_by_mise(), Vec::<String>::new());
    assert!(place.index().is_symlink());
}

/// An index that is a link to where nothing is just now (another disk that is away) is not "none
/// yet": it is not replaced, and what is stored for it stays.
#[cfg(unix)]
#[test]
fn an_index_that_is_a_link_to_nowhere_is_not_begun_anew() {
    for beside in [false, true] {
        let place = edited(&format!("link-to-nowhere-{beside}"));
        let away = place.world.root.join("away.json");
        if beside {
            let left = place.dotfiles().join(".baseline.json.ws-tmp-77");
            std::fs::copy(place.index(), left).unwrap();
        }
        std::fs::rename(place.index(), &away).unwrap();
        std::os::unix::fs::symlink(place.world.root.join("nowhere"), place.index()).unwrap();
        let blobs = place.blobs();
        let ended = place.ws(&["baseline", "record"], &[]);
        assert_eq!(ended.code, Some(0), "{ended:?}");
        assert!(place.index().is_symlink(), "it was replaced: {ended:?}");
        assert_eq!(place.blobs(), blobs, "{ended:?}");
        assert!(ended.err.contains("can't read"), "{ended:?}");
        assert!(!ended.out.contains("updated"), "{ended:?}");
    }
}

/// Who moves what was kept away and goes on loses the contents that only it names: that is said
/// before.
#[test]
fn what_moving_it_away_costs_is_said() {
    let place = edited("costs");
    let left = place.interrupt();
    let ended = place.ws(&["baseline", "status"], &[]);
    let said = "are removed once it is moved away and a new index is begun";
    assert!(ended.err.contains(said), "{ended:?}");
    let blobs = place.blobs();
    std::fs::rename(&left, place.world.root.join("moved")).unwrap();
    assert_eq!(place.ws(&["baseline", "record"], &[]).code, Some(0));
    assert!(place.index().exists() && place.blobs() != blobs);
}

/// The hook before an apply takes a while: an index that goes meanwhile stops the apply too.
#[test]
fn the_hook_before_an_apply_looks_again_when_it_is_done() {
    let mut wrong = Vec::new();
    for (n, set) in [OVERRIDES[0], OVERRIDES[2]].into_iter().enumerate() {
        let place = edited(&format!("hook-late-{n}"));
        place.world.write("fake/mise.between", INTERRUPT);
        place
            .world
            .write("fake/mise.between-at", "dot status --json\t1\n");
        let ended = place.ws(&["baseline", "snapshot"], set);
        assert!(!place.index().exists(), "not interrupted: {ended:?}");
        if ended.code != Some(3) || !ended.err.contains("the apply is stopped") {
            println!("{set:?}: {ended:?}");
            wrong.push(format!("{set:?}"));
        }
    }
    assert!(wrong.is_empty(), "the apply goes on: {wrong:?}");
}

/// And it looks before anything else: mise is not asked, and nothing is backed up for nothing.
#[test]
fn the_hook_before_an_apply_looks_first() {
    for (n, set) in OVERRIDES.into_iter().enumerate() {
        let place = edited(&format!("hook-first-{n}"));
        place.interrupt();
        let asked = place.asked("dot status");
        let ended = place.ws(&["baseline", "snapshot"], set);
        assert_eq!(ended.code, Some(3), "{ended:?}");
        assert_eq!(place.asked("dot status"), asked, "{set:?}: {ended:?}");
        assert!(!place.dotfiles().join("backups").exists(), "{set:?}");
        assert!(!ended.err.contains("goes ahead"), "{set:?}: {ended:?}");
    }
}

/// The hook after an apply does not say that baselines were updated when they could not be saved.
#[test]
fn the_hook_after_an_apply_claims_nothing_that_was_not_saved() {
    let place = agreed("claims");
    place.world.write("home/.new", "newer\n");
    place
        .world
        .write("home/.config/mise/dotfiles/new", "newer\n");
    for how in ["refused", "gone"] {
        let fails = format!("{how}:{INDEX}");
        let ended = place.ws(&["baseline", "record"], &[("WS_DEBUG_REPLACE", &fails)]);
        assert_eq!(ended.code, Some(0), "{ended:?}");
        assert!(ended.err.contains("not saved"), "{ended:?}");
        assert!(!ended.out.contains("updated"), "{how}: {ended:?}");
    }
}

/// A merge with a conflict opens an editor: not while the index is interrupted, because what is
/// written there could not be kept.
#[test]
fn a_conflict_is_not_opened_in_an_editor() {
    let conflict = |case: &str| {
        let place = edited(case);
        place
            .world
            .write("home/.config/mise/dotfiles/both", "Z\nb\nc\nd\ne\n");
        place
    };
    let pick = "!key:alt-m:~/.both";
    let whole = conflict("conflict-whole");
    let ended = whole.session(pick, "n\n", &[]);
    assert!(whole.was_started("ws-test-editor"), "{ended:?}");
    for set in OVERRIDES {
        let place = conflict("conflict");
        place.world.write("fake/fzf.between", INTERRUPT);
        let ended = place.session(pick, "n\n", set);
        assert!(!place.index().exists(), "not interrupted: {ended:?}");
        assert!(ended.err.contains("nothing was opened"), "{ended:?}");
        assert!(!place.was_started("ws-test-editor"), "{set:?}: {ended:?}");
    }
}

/// Neither variable lets a direct reconcile or an open session change anything.
#[test]
fn nor_do_the_variables_let_a_reconcile_change_anything() {
    for (n, set) in OVERRIDES.into_iter().enumerate() {
        let place = edited(&format!("set-direct-{n}"));
        place.interrupt();
        let before = place.everything();
        let ended = place.ws(&["reconcile", "--apply", "~/.rc", "--yes"], set);
        assert!(
            !ended.ok() && place.everything() == before,
            "{set:?}: {ended:?}"
        );
        for (what, pick, typed) in [FROM_A_SESSION[1], FROM_A_SESSION[6]] {
            let case = format!("set-{n}");
            let (_, ended, acts) = session(&case, what, pick, typed, set, Some("fzf"));
            assert!(!acts, "{what}, {set:?}: {ended:?}");
        }
    }
}

/// Where it cannot be told whether a replacement was interrupted (a state directory that cannot be
/// entered), nothing is changed either, whatever is set.
#[cfg(unix)]
#[test]
fn a_state_directory_that_cannot_be_entered_stops_a_change() {
    use std::os::unix::fs::PermissionsExt;
    let place = edited("no-entry");
    if left::reads_anything(&place.world.root) {
        return;
    }
    let mode = |path: &Path, mode| {
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).unwrap()
    };
    let state = place.world.root.join("state");
    let hook = ["baseline", "snapshot"];
    for closed in [&state, &place.dotfiles()] {
        for set in OVERRIDES {
            for (args, code) in [
                (&hook[..], 3),
                (&["edit", "~/.rc"], 1),
                (&["record"], 1),
                (&["reconcile", "--apply", "~/.rc", "--yes"], 1),
            ] {
                mode(closed, 0o000);
                let ended = place.ws(args, set);
                mode(closed, 0o700);
                assert_eq!(ended.code, Some(code), "{args:?} {set:?}: {ended:?}");
                assert!(ended.err.contains("can't read"), "{args:?}: {ended:?}");
                assert!(ended.err.contains("has to be settled first"), "{ended:?}");
            }
        }
    }
    assert_eq!(place.changes_by_mise(), Vec::<String>::new());
}

/// An index that is there and cannot be read, for as long as what is returned is kept (on Unix: from now
/// on): another program has it for itself, or this account may not read it.
fn close_to_readers(index: &Path) -> std::fs::File {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let file = std::fs::File::open(index).unwrap();
        std::fs::set_permissions(index, std::fs::Permissions::from_mode(0o000)).unwrap();
        file
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        let mut options = std::fs::OpenOptions::new();
        options.read(true).share_mode(0).open(index).unwrap()
    }
}

/// An index that is there and cannot be read stops every change, whatever is set: nobody can say which
/// edits it would call local. What only looks goes on, and once it can be read all is as before.
#[test]
fn an_index_that_cannot_be_read_stops_a_change() {
    let mut wrong = Vec::new();
    for how in ["closed", "a directory"] {
        let place = edited(&format!("unread-{}", how.replace(' ', "-")));
        let (index, aside) = (place.index(), place.world.root.join("index-before"));
        let before = place.everything();
        let mut held = None;
        if how == "closed" {
            #[cfg(unix)]
            if left::reads_anything(&place.world.root) {
                continue;
            }
            held = Some(close_to_readers(&index));
        } else {
            std::fs::rename(&index, &aside).unwrap();
            std::fs::create_dir(&index).unwrap();
        }
        for set in OVERRIDES {
            for (args, code) in [
                (&["baseline", "snapshot"][..], 3),
                (&["apply"], 1),
                (&["edit", "~/.rc"], 1),
                (&["record"], 1),
                (&["reconcile", "--apply", "~/.rc", "--yes"], 1),
                (&["reconcile", "--record", "~/.rc", "--yes"], 1),
                (&["baseline", "record"], 0),
            ] {
                let ended = place.ws(args, set);
                let is_said = ended.err.contains("can't read")
                    && ended.err.contains("has to be settled first");
                if ended.code != Some(code) || !is_said {
                    println!("{how}: {args:?} {set:?}: {:?} {:?}", ended.code, ended.err);
                    wrong.push((how, args.join(" "), set.len()));
                }
            }
        }
        for args in [
            &["baseline", "status"][..],
            &["reconcile", "--list"],
            &["reconcile", "--backups"],
            &["status"],
            &["diff"],
        ] {
            let ended = place.ws(args, &[]);
            assert!(ended.ok(), "{how}: {args:?}: {ended:?}");
        }
        assert_eq!(place.changes_by_mise(), Vec::<String>::new(), "{how}");
        drop(held);
        if how == "closed" {
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(&index, std::fs::Permissions::from_mode(0o600)).unwrap();
            }
        } else {
            std::fs::remove_dir(&index).unwrap();
            std::fs::rename(&aside, &index).unwrap();
        }
        assert_eq!(place.everything(), before, "{how}");
        let codes = OVERRIDES.map(|set| place.ws(&["baseline", "snapshot"], set).code);
        assert_eq!(codes, [Some(0); 4], "{how}: once it can be read");
    }
    assert!(wrong.is_empty(), "{wrong:?}");
}

/// Without a home (its variable is missing or empty, or, on Unix, no text), and a state directory that is
/// named by a variable: nobody can tell which directory mise would work with. Nothing goes ahead, whatever the
/// index is and whatever is set.
#[test]
fn nothing_goes_ahead_where_no_home_is_known() {
    let hook = ["baseline", "snapshot"];
    let mut wrong = Vec::new();
    for index in ["interrupted", "whole", "none yet"] {
        let place = edited(&format!("no-home-{}", index.replace(' ', "-")));
        match index {
            "interrupted" => drop(place.interrupt()),
            "none yet" => {
                std::fs::rename(place.dotfiles(), place.world.root.join("before")).unwrap()
            }
            _ => {}
        }
        #[cfg(windows)]
        let homes = [OsString::new()];
        #[cfg(unix)]
        let homes = {
            use std::os::unix::ffi::OsStringExt;
            let mut name = place.world.root.join("home-").into_os_string().into_vec();
            name.push(0xff);
            let name = OsString::from_vec(name);
            std::os::unix::fs::symlink(place.world.home(), &name).unwrap();
            [OsString::new(), name]
        };
        for home in homes {
            for set in &OVERRIDES[1..] {
                let mut command = place.command(&hook, set);
                command.env("HOME", &home).env("USERPROFILE", &home);
                let ended = left::start(command, "").finish();
                if ended.code != Some(3) {
                    println!(
                        "{index}, {home:?}, {set:?}: {:?} {:?}",
                        ended.code, ended.err
                    );
                    wrong.push((index, home.clone(), set.len()));
                }
            }
        }
    }
    // And no directory at all that it could be in: nobody can say.
    let place = edited("no-home-no-state");
    for set in OVERRIDES {
        let mut command = place.command(&hook, set);
        for name in [
            "HOME",
            "USERPROFILE",
            "WS_STATE_DIR",
            "XDG_STATE_HOME",
            "LOCALAPPDATA",
        ] {
            command.env_remove(name);
        }
        let ended = left::start(command, "").finish();
        if ended.code != Some(3) {
            println!(
                "no home, no state directory, {set:?}: {:?} {:?}",
                ended.code, ended.err
            );
            wrong.push(("no state directory", OsString::new(), set.len()));
        }
    }
    assert!(wrong.is_empty(), "{wrong:?}");
}

/// A state directory that is a link to where nothing is just now (another disk that is away): what
/// the index there was cannot be told either.
#[test]
fn a_state_directory_that_is_away_stops_a_change() {
    let place = edited("state-away");
    let state = place.world.root.join("state");
    std::fs::rename(&state, place.world.root.join("state-before")).unwrap();
    let away = place.world.root.join("away");
    std::fs::create_dir(&away).unwrap();
    left::link_to_directory(&state, &away);
    std::fs::remove_dir(&away).unwrap();
    for set in OVERRIDES {
        let hook = place.ws(&["baseline", "snapshot"], set);
        assert_eq!(hook.code, Some(3), "{set:?}: {hook:?}");
        let edit = place.ws(&["edit", "~/.rc"], set);
        assert_eq!(edit.code, Some(1), "{set:?}: {edit:?}");
    }
    assert_eq!(place.changes_by_mise(), Vec::<String>::new());
    assert!(!away.exists(), "it was made anew");
}

/// Where nothing can have been interrupted the two variables do what they did: beside a good index,
/// on a host that has none yet, and where the state directory is a file.
#[test]
fn where_nothing_was_interrupted_the_two_variables_are_as_before() {
    let hook = ["baseline", "snapshot"];
    for (what, codes) in [("whole", [0; 4]), ("new", [0; 4]), ("a file", [3, 0, 0, 0])] {
        for (n, set) in OVERRIDES.into_iter().enumerate() {
            let place = edited(&format!("as-before-{}-{n}", what.replace(' ', "-")));
            let state = place.world.root.join("state");
            if what != "whole" {
                std::fs::rename(&state, place.world.root.join("state-before")).unwrap();
            }
            if what == "a file" {
                std::fs::write(&state, "").unwrap();
            }
            let ended = place.ws(&hook, set);
            assert_eq!(ended.code, Some(codes[n]), "{what}, {set:?}: {ended:?}");
            assert!(!ended.err.contains("interrupted"), "{what}: {ended:?}");
        }
    }
}

/// An index whose name is still there while it is being removed (Windows keeps it until the last
/// handle is closed) cannot be looked at: nothing is changed.
#[cfg(windows)]
#[test]
fn an_index_that_is_being_removed_stops_a_change() {
    let place = edited("being-removed");
    let left = place.dotfiles().join(".baseline.json.ws-tmp-77");
    std::fs::copy(place.index(), left).unwrap();
    let held = left::being_removed(&place.index());
    let hook = place.ws(&["baseline", "snapshot"], &[("WS_BACKED_UP", "1")]);
    let record = place.ws(&["record"], &[]);
    drop(held);
    assert_eq!(hook.code, Some(3), "{hook:?}");
    assert_eq!(record.code, Some(1), "{record:?}");
    assert_eq!(place.changes_by_mise(), Vec::<String>::new());
}

/// An index that is put back while another one is being written, after the last look for it: it is
/// not replaced, and what it names is still there.
#[test]
fn one_that_is_put_back_while_another_is_written_is_not_replaced() {
    let place = agreed("back");
    let aside = place.world.root.join("aside");
    std::fs::rename(place.index(), &aside).unwrap();
    let (before, blobs) = (std::fs::read(&aside).unwrap(), place.blobs());
    let mut store = Store::open_waiting(&place.dotfiles(), &place.home(), WAIT);
    assert_eq!(store.state(), &IndexState::Missing);
    // (Stored contents are written first, one after the other: enough of them to come between.)
    for n in 0..200 {
        let (key, content) = (format!(".many-{n}"), format!("content {n}\n"));
        assert!(store.record(&key, content.as_bytes(), "~/.many", "test"));
    }
    let saved = std::thread::scope(|scope| {
        scope.spawn(|| {
            while place.blobs().len() == blobs.len() {
                std::thread::yield_now();
            }
            std::fs::rename(&aside, place.index()).unwrap();
        });
        store.save()
    });
    assert!(!saved, "it was replaced");
    assert_eq!(std::fs::read(place.index()).unwrap(), before);
    let now = place.blobs();
    assert!(
        blobs.iter().all(|blob| now.contains(blob)),
        "a content is gone"
    );
}

/// A session in which something was refused for this ends: its next picker would be drawn over what
/// a person has to read, and no other session begins now either.
#[test]
fn a_session_ends_where_the_index_was_interrupted() {
    for (what, pick, typed) in [FROM_A_SESSION[1], FROM_A_SESSION[4], FROM_A_SESSION[7]] {
        let (place, ended, _) = session("ends", what, pick, typed, &[], Some("fzf"));
        let offered = std::fs::read_to_string(place.world.root.join("fake/fzf.offered")).unwrap();
        assert_eq!(offered.matches("-- call").count(), 1, "{what}: {ended:?}");
        assert_eq!(ended.code, Some(1), "{what}: {ended:?}");
    }
}

/// Finding 22: the word that a kept index stops the clean-up names that file and no more. What the stored
/// contents hold, which files they are of, and what the kept index says is not shown; nor by the message about
/// an interrupted one.
#[test]
fn nothing_private_is_shown_of_what_is_kept() {
    let place = agreed("private");
    let marks = [
        "marker-of-a-content",
        "marker-of-a-key",
        "marker-of-an-entry",
    ];
    let mut store = Store::open_waiting(&place.dotfiles(), &place.home(), WAIT);
    let content = format!("{}\n", marks[0]);
    assert!(store.record(marks[1], content.as_bytes(), marks[2], "test") && store.save());
    let kept = place.dotfiles().join(".baseline.json.ws-tmp-77");
    std::fs::copy(place.index(), &kept).unwrap();
    store.forget(marks[1]);
    assert!(store.save());
    let shown = |ended: &Ended| {
        let all = format!("{}{}", ended.out, ended.err);
        marks.iter().any(|mark| all.contains(mark)) || all.contains(&sha(content.as_bytes()))
    };
    place.world.write("home/.new", "newer\n");
    place
        .world
        .write("home/.config/mise/dotfiles/new", "newer\n");
    let ended = place.ws(&["baseline", "record"], &[]);
    assert!(ended.err.contains("not cleaned up"), "{ended:?}");
    assert!(ended.err.contains(&kept.display().to_string()), "{ended:?}");
    assert!(!shown(&ended), "{ended:?}");
    std::fs::remove_file(place.index()).unwrap();
    let ended = place.ws(&["baseline", "status"], &[]);
    says_interrupted(&ended, &kept);
    assert!(ended.err.contains("whole, 6 entries"), "{ended:?}");
    assert!(!shown(&ended), "{ended:?}");
}

/// A merge writes the repository's file and then the live one. What a person saves in the live one while the
/// first is written is in no backup: it stays, and the merge says how far it came.
#[test]
fn what_is_saved_during_the_first_write_of_a_merge_stays() {
    let place = edited("between-writes");
    let first = place.world.checkout().join("dotfiles/both");
    let late = [("WS_DEBUG_REPLACE", "late:mise/dotfiles/both")];
    let merge = ["reconcile", "--merge", "~/.both", "--yes"];
    let mut running = left::start(place.command(&merge, &late), "");
    while first.exists() {
        assert!(running.child.try_wait().unwrap().is_none(), "nothing went");
        std::thread::sleep(Duration::from_micros(200));
    }
    place.world.write("home/.both", "saved meanwhile\n");
    let ended = running.finish();
    let live = std::fs::read_to_string(place.world.home().join(".both")).unwrap();
    assert_eq!(live, "saved meanwhile\n", "{ended:?}");
    assert_eq!(ended.code, Some(1), "{ended:?}");
    assert!(ended.err.contains("it was changed"), "{ended:?}");
    assert!(ended.err.contains("Already written: "), "{ended:?}");
    assert!(ended.out.contains("restore:"), "{ended:?}");
    assert_eq!(std::fs::read(&first).unwrap(), b"A\nb\nc\nd\nE\n");
}

/// A dotfile of more than what is compared of other files (16 MiB) is backed up, replaced and recorded as before.
#[test]
fn a_large_dotfile_is_reconciled_as_before() {
    let place = with_a_directory("large");
    let line = format!("{}\n", "0123456789abcdef".repeat(4096));
    let large = line.repeat((17 << 20) / line.len() + 1);
    assert!(large.len() > 16 << 20);
    let (live, source) = (
        place.world.home().join("d/a"),
        place.world.checkout().join("dotfiles/d/a"),
    );
    std::fs::write(&live, &large).unwrap();
    let ended = place.ws(&["reconcile", "--record", "~/d/a", "--yes"], &[]);
    assert!(ended.ok(), "{ended:?}");
    assert!(std::fs::read(&source).unwrap() == large.as_bytes());
    std::fs::write(&source, "one\n").unwrap();
    let ended = place.ws(&["reconcile", "--apply", "~/d/a", "--yes"], &[]);
    assert!(ended.ok(), "{ended:?}");
    assert_eq!(std::fs::read(&live).unwrap(), b"one\n");
    let backed_up = all_of(&place.dotfiles().join("backups"));
    assert!(
        backed_up
            .values()
            .any(|what| what.contains(&sha(large.as_bytes()))),
        "{backed_up:?}"
    );
    // One that cannot be replaced is known to be as it was: nothing is kept of what was to replace it.
    std::fs::write(&live, &large).unwrap();
    let refused = [("WS_DEBUG_REPLACE", "refused:mise/dotfiles/d/a")];
    let ended = place.ws(&["reconcile", "--record", "~/d/a", "--yes"], &refused);
    assert!(
        !ended.ok() && !ended.err.contains("cannot be told"),
        "{ended:?}"
    );
    assert!(!ended.err.contains("kept:"), "{ended:?}");
    assert!(!place.dotfiles().join("kept").exists());
    std::fs::write(&source, &large).unwrap();
    std::fs::write(&live, "one\n").unwrap();
    let ended = place.ws(&["reconcile", "--record", "~/d/a", "--yes"], &refused);
    assert!(
        !ended.ok() && !ended.err.contains("cannot be told"),
        "{ended:?}"
    );
    assert!(!place.dotfiles().join("kept").exists());
}

/// A directory that an editor worked in and that cannot be listed may hold more than is known: it stays.
#[cfg(unix)]
#[test]
fn a_merge_whose_directory_cannot_be_listed_is_kept() {
    use std::os::unix::fs::PermissionsExt;
    let place = edited("not-listed");
    if left::reads_anything(&place.world.root) {
        println!("not shown: this account is not held to permissions");
        return;
    }
    place
        .world
        .write("home/.config/mise/dotfiles/both", "Z\nb\nc\nd\ne\n");
    place.world.write("fake/ws-test-editor.exit", "3");
    place.world.write("fake/ws-test-editor.hold", "20");
    place.world.person(&["!key:alt-m:~/.both"], "\n\n");
    let editor = [("WS_EDITOR", "ws-test-editor --look")];
    let mut running = left::start(place.command(&["reconcile"], &editor), "\n\n");
    let ready = place.world.root.join("work").join("ws-test-editor.ready");
    while !ready.exists() {
        assert!(
            running.child.try_wait().unwrap().is_none(),
            "no editor was opened"
        );
        std::thread::sleep(Duration::from_millis(2));
    }
    let kept = place.dotfiles().join("kept");
    let mut made = std::fs::read_dir(&kept)
        .unwrap()
        .map(|entry| entry.unwrap().path());
    let dir = made.next().expect("a directory for the merge");
    let own = dir.join(".both.merged.swp");
    std::fs::write(&own, "not saved\n").unwrap();
    let mode = |mode| std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(mode));
    mode(0o300).unwrap();
    place.world.write("work/stop", "");
    let ended = running.finish();
    mode(0o700).unwrap();
    assert_eq!(std::fs::read(&own).unwrap(), b"not saved\n", "{ended:?}");
    assert!(ended.err.contains(&dir.display().to_string()), "{ended:?}");
}

/// The directory of the index is a link that was made as one to a file (Windows: `mklink` without `/D`;
/// elsewhere there is one kind). Files are found through it. Whether it can be listed or not, what was to
/// replace the index is not missed: what would change something refuses, and no other index is begun.
#[test]
fn a_directory_of_the_index_behind_a_link_of_the_other_kind_hides_nothing() {
    let place = edited("other-kind");
    place.interrupt();
    let real = place.world.root.join("the-dotfiles");
    std::fs::rename(place.dotfiles(), &real).unwrap();
    if !left::link(&place.dotfiles(), &real) {
        return;
    }
    let before = (all_of(&place.world.home()), all_of(&real));
    for set in OVERRIDES {
        for (args, code) in [
            (&["baseline", "snapshot"][..], 3),
            (&["edit", "~/.rc"], 1),
            (&["record"], 1),
            (&["reconcile", "--apply", "~/.rc", "--yes"], 1),
            (&["baseline", "record"], 0),
        ] {
            let ended = place.ws(args, set);
            assert_eq!(ended.code, Some(code), "{args:?} {set:?}: {ended:?}");
            assert!(ended.err.contains("has to be settled first"), "{ended:?}");
        }
    }
    assert_eq!(place.changes_by_mise(), Vec::<String>::new());
    assert_eq!((all_of(&place.world.home()), all_of(&real)), before);
}

// --- what the owner asked for after the last review ----------------------------------------------

/// Whether that path is named in what was said. (On Windows both `/` and `\` part a path, and a test writes either.)
fn names_path(said: &str, path: &Path) -> bool {
    let plain = |text: &str| text.replace('\\', "/");
    plain(said).contains(&plain(&path.display().to_string()))
}

/// What a private file held that an older `ws` made copies of.
const SECRET: &str = "synthetic private content, line 1\nline 2\n";

/// The kinds of copies that a store has of private files, below `state`: a backup set, a stored content, and one whose
/// writing was ended halfway. (What a person made of a conflict is kept from 0.3.1 on, and never in what mise manages.)
fn private_copies(state: &Path, kinds: &[&str]) -> Vec<PathBuf> {
    let store = state.join("dotfiles");
    let mut made = Vec::new();
    for kind in kinds {
        let at = match *kind {
            "backups" => store.join("backups/20260101-000000-pre-apply/home/.ssh/config"),
            "unfinished" => store.join(format!("blobs/.{}.ws-tmp-4711", sha(b"the whole of it"))),
            _ => store.join("blobs").join(sha(SECRET.as_bytes())),
        };
        std::fs::create_dir_all(at.parent().unwrap()).unwrap();
        std::fs::write(&at, SECRET).unwrap();
        made.push(at);
    }
    made
}

/// `agreed`, with a directory that mise copies whole (`~/d`) and in which nothing differs either.
fn agreed_with_a_directory(case: &str) -> Place {
    let place = agreed(case);
    let world = &place.world;
    for at in ["home/d/a", "home/.config/mise/dotfiles/d/a"] {
        world.write(at, "a\n");
    }
    let said = std::fs::read(world.root.join("fake/status.json")).unwrap();
    let mut said: serde_json::Value = serde_json::from_slice(&said).unwrap();
    let source = world.checkout().join("dotfiles").join("d");
    let config = world.checkout().join("config.toml");
    said["files"]
        .as_array_mut()
        .unwrap()
        .push(serde_json::json!({
            "target": "~/d", "source": source, "mode": "copy", "state": "differs",
            "origin": {"config": config, "config_root": world.home(), "source": source},
        }));
    world.write("fake/status.json", &said.to_string());
    place
}

/// A `ws` before 0.3.1 has put copies of private files in a directory that mise deploys from: its state directory was
/// there. Nothing else is at risk, so nothing is asked. No apply goes ahead, whatever is set, by `ws apply` or past the
/// hook before any other: they would be deployed. Also where `ws` keeps its state somewhere else by now. Nothing is
/// moved or removed, and it is said where they are and what to do, but not what is in them. Once they are elsewhere
/// all goes on.
#[test]
fn copies_of_private_files_that_an_older_ws_left_are_not_deployed() {
    let mut wrong = Vec::new();
    for kinds in [["backups"], ["blobs"], ["unfinished"]] {
        for is_still_there in [true, false] {
            let case = format!("left-{}-{is_still_there}", kinds[0]);
            let place = agreed_with_a_directory(&case);
            let source = place.world.checkout().join("dotfiles/d");
            let old = source.join("ws").join("state");
            let copies = private_copies(&old, &kinds);
            let set = [("WS_STATE_DIR", old.to_str().unwrap())];
            let set = if is_still_there { &set[..] } else { &[] };
            let before = all_of(&source);
            for args in [&["apply"][..], &["baseline", "snapshot"]] {
                for variables in OVERRIDES {
                    let more: Vec<_> = set.iter().chain(variables).copied().collect();
                    let ended = place.ws(args, &more);
                    let code = if args[0] == "apply" { 1 } else { 3 };
                    let is_said = names_path(&ended.err, &copies[0])
                        && ended.err.contains("private")
                        && ended.err.contains("WS_STATE_DIR");
                    let is_shown = [&ended.out, &ended.err].map(|text| text.contains("synthetic"));
                    let is_as_before = all_of(&source) == before;
                    if ended.code != Some(code)
                        || !is_said
                        || is_shown != [false; 2]
                        || !is_as_before
                        || !place.changes_by_mise().is_empty()
                    {
                        wrong.push(format!("{case}: {args:?} {variables:?}: {ended:?}"));
                    }
                }
            }
            // What the message asks for: all of it somewhere private.
            std::fs::rename(source.join("ws"), place.world.root.join("private")).unwrap();
            for args in [&["baseline", "snapshot"][..], &["apply"]] {
                let ended = place.ws(args, &[]);
                assert!(ended.ok(), "{case}: {ended:?}");
            }
            assert_eq!(place.changes_by_mise().len(), 1, "{case}");
        }
    }
    assert!(wrong.is_empty(), "{} of them: {wrong:#?}", wrong.len());
}

/// So also where only a part of the store was led there by a link, and has another name there; and where something is at
/// risk: a yes to what is shown, or the word that all was backed up, is none to this. It is said before anything else:
/// nothing is shown, asked or backed up first (each new set would push an old one out).
#[test]
fn nor_are_those_that_a_link_led_there_or_beside_a_local_edit() {
    let mut wrong = Vec::new();
    for part in ["backups", "blobs"] {
        for variables in OVERRIDES {
            let case = format!("led-{part}-{}", variables.len());
            let place = agreed_with_a_directory(&case);
            let source = place.world.checkout().join("dotfiles/d");
            place.world.write("home/.rc", "one\nlocal\n");
            place.mise_says("differs");
            let mut said: serde_json::Value = serde_json::from_slice(
                &std::fs::read(place.world.root.join("fake/status.json")).unwrap(),
            )
            .unwrap();
            said["files"]
                .as_array_mut()
                .unwrap()
                .push(serde_json::json!({
                    "target": "~/d", "source": source, "mode": "copy", "state": "differs",
                }));
            place.world.write("fake/status.json", &said.to_string());
            let elsewhere = place.world.root.join("elsewhere");
            private_copies(&elsewhere, &[part]);
            std::fs::rename(
                elsewhere.join("dotfiles").join(part),
                source.join("other-name"),
            )
            .unwrap();
            let before = all_of(&source);
            let ended = answered(&place, variables, "y\n");
            let hook = place.ws(&["baseline", "snapshot"], variables);
            let is_said = [&ended, &hook].map(|it| it.err.contains("other-name"));
            let is_shown = ended.out.contains("local") || ended.out.contains("[y/N]");
            let sets = place.dotfiles().join("backups");
            if ended.ok()
                || hook.code != Some(3)
                || is_said != [true; 2]
                || is_shown
                || sets.exists()
                || !place.changes_by_mise().is_empty()
                || all_of(&source) != before
            {
                wrong.push(format!("{case}: {ended:?} {hook:?}"));
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// What only looks like one of them is a dotfile as any other, and what the entry excludes is not deployed: neither
/// stops an apply. Nor does what was deployed from there before, once it is gone from the source.
#[test]
fn what_only_looks_like_a_copy_stops_nothing() {
    let place = agreed_with_a_directory("looks-alike");
    let hash = "0123456789abcdef".repeat(4);
    let world = &place.world;
    for path in [
        // (A set of nobody's; a file with the name of one; a name that is no digest of what it holds, as docker
        // names its contexts; a longer digest; a digest with something before or after it; other letters.)
        "backups/2026/home/config".to_string(),
        "backups/20260101/home/x".to_string(),
        "20260101-000000-notes.txt".to_string(),
        "20260101-000000/home/x".to_string(),
        format!("contexts/meta/{hash}/meta.json"),
        format!("cache/{hash}"),
        format!("cache/blobs/{hash}"),
        format!("cache/{hash}{}", &hash[..32]),
        format!("cache/v{hash}.json"),
        format!("cache/.{hash}"),
        format!("cache/.{hash}.part"),
        format!("cache/.{hash}{}.ws-tmp-1", &hash[..32]),
        "cache/.notes.ws-tmp-1".to_string(),
        format!("cache/{}", "\u{e9}".repeat(40)),
        "kept/config.merged".to_string(),
    ] {
        world.write(&format!("home/.config/mise/dotfiles/d/{path}"), "x\n");
    }
    let old = "20260101-000000-pre-apply/home/.ssh/config";
    world.write(&format!("home/d/ws/dotfiles/backups/{old}"), SECRET);
    for args in [&["baseline", "snapshot"][..], &["apply"]] {
        let ended = place.ws(args, &[]);
        assert!(ended.ok() && ended.err.is_empty(), "{args:?}: {ended:?}");
    }
    assert_eq!(place.changes_by_mise().len(), 1);
    // (Excluded: mise leaves it where it is.)
    private_copies(
        &world.checkout().join("dotfiles/d/ws"),
        &["backups", "blobs"],
    );
    let config =
        "[dotfiles]\n\"~/d\" = { source = \"dotfiles/d\", mode = \"copy\", exclude = [\"ws\"] }\n";
    world.write("home/.config/mise/config.toml", config);
    let ended = place.ws(&["apply"], &[]);
    assert!(ended.ok(), "{ended:?}");
    assert_eq!(place.changes_by_mise().len(), 2);
}

/// `home`, moved to `to` (below the world's root), with what mise says of it. The commands get it by `at_home`.
fn moved_home(place: &Place, to: &str) -> PathBuf {
    let home = place.world.root.join(to);
    std::fs::create_dir_all(home.parent().unwrap()).unwrap();
    std::fs::rename(place.world.home(), &home).unwrap();
    let said = std::fs::read_to_string(place.world.root.join("fake/status.json")).unwrap();
    let mut said: serde_json::Value = serde_json::from_str(&said).unwrap();
    for file in said["files"].as_array_mut().unwrap() {
        let source = file["source"].as_str().unwrap();
        let below = Path::new(source).strip_prefix(place.world.home()).unwrap();
        let source = serde_json::json!(home.join(below));
        file["source"] = source.clone();
        file["origin"] = serde_json::json!({"config_root": home, "source": source});
    }
    place.world.write("fake/status.json", &said.to_string());
    home
}

/// `ws` with that home, its checkout and a state directory of its own.
fn at_home(place: &Place, home: &Path, args: &[&str]) -> std::process::Command {
    let mut command = place.command(args, &[]);
    command.env("HOME", home).env("USERPROFILE", home);
    command.env("WS_REPO", home.join(".config").join("mise"));
    command.env("WS_STATE_DIR", place.world.root.join("state-of-it"));
    command.current_dir(home);
    command
}

/// The checkout itself lies somewhere below a directory that is named like a backup set (another program's daily
/// copies, say): that says nothing of what is in the checkout.
#[test]
fn a_checkout_below_a_directory_named_like_a_set_is_as_before() {
    let place = agreed_with_a_directory("below-a-set");
    let home = moved_home(&place, "20260101-000000-daily/home");
    for args in [&["baseline", "snapshot"][..], &["apply"]] {
        let ended = left::start(at_home(&place, &home, args), "").finish();
        assert!(ended.ok() && ended.err.is_empty(), "{args:?}: {ended:?}");
    }
    assert_eq!(place.changes_by_mise().len(), 1);
    // (What is in the checkout is looked at as ever.)
    let source = home.join(".config/mise/dotfiles/d");
    let copies = private_copies(&source.join("ws"), &["backups"]);
    for args in [&["baseline", "snapshot"][..], &["apply"]] {
        let ended = left::start(at_home(&place, &home, args), "").finish();
        let is_said = names_path(&ended.err, &copies[0]);
        assert!(!ended.ok() && is_said, "{args:?}: {ended:?}");
    }
    assert_eq!(place.changes_by_mise().len(), 1);
}

/// The palette gives the home to other programs as text, which for a home whose path is not valid UTF-8 is another
/// directory: nothing is picked from mise's answer, edited, run or handed to `cd`.
#[cfg(target_os = "linux")]
#[test]
fn the_palette_takes_no_other_directory_for_the_home() {
    use std::os::unix::ffi::OsStringExt;
    let rows: [(&[&str], &str); 5] = [
        (&["Record changed file entries"], "y\n"),
        (&["Edit a dotfile's source", "~/.rc"], ""),
        (&["Edit this host's SSH hosts"], ""),
        (&["Edit this host's settings"], ""),
        (&["Go to the workstation checkout"], ""),
    ];
    let names = [
        OsString::from_vec(b"h\xffme".to_vec()),
        OsString::from("h\u{fffd}me"),
    ];
    let mut wrong = Vec::new();
    for (n, (picks, typed)) in rows.into_iter().enumerate() {
        for name in &names {
            let is_text = name.to_str().is_some();
            let place = agreed(&format!("palette-bytes-{n}-{is_text}"));
            let root = &place.world.root;
            for name in &names {
                let home = root.join(name);
                let checkout = home.join(".config").join("mise");
                std::fs::create_dir_all(home.join(".ssh")).unwrap();
                std::fs::create_dir_all(checkout.join("scripts/ws")).unwrap();
                std::fs::write(checkout.join("config.toml"), "[dotfiles]\n").unwrap();
                std::fs::write(checkout.join("scripts/ws/actions.toml"), CATALOGUE).unwrap();
            }
            place.world.person(picks, typed);
            let listed = place.asked("dot status");
            let ended = left::start(at_home(&place, &root.join(name), &[]), typed).finish();
            let is_begun = place.asked("dot status") > listed
                || !place.changes_by_mise().is_empty()
                || root.join("fake/ws-test-editor.calls").exists()
                || std::fs::read_to_string(root.join("out/ws-out"))
                    .is_ok_and(|it| it.contains("cd"));
            let is_said = ended.err.contains("not valid UTF-8");
            if ended.ok() != is_text || is_begun != is_text || is_said == is_text {
                wrong.push(format!("{name:?} {picks:?}: {ended:?}"));
            }
        }
    }
    assert!(wrong.is_empty(), "{} of them: {wrong:#?}", wrong.len());
}

/// A home whose path is not valid UTF-8. mise makes text of the path that it is given: it would work with another
/// directory, that of the converted name, which may have a checkout of its own. Nothing is begun, whatever is set, and
/// no file is made, not even a lock.
#[cfg(target_os = "linux")]
#[test]
fn a_home_that_mise_would_take_for_another_directory_is_refused() {
    use std::os::unix::ffi::OsStringExt;
    let mut wrong = Vec::new();
    let place = agreed("bytes");
    let root = &place.world.root;
    let home = root.join(OsString::from_vec(b"h\xffme".to_vec()));
    let converted = root.join("h\u{fffd}me");
    for dir in [&home, &converted] {
        std::fs::create_dir_all(dir.join(".config/mise/dotfiles")).unwrap();
        std::fs::write(dir.join(".config/mise/config.toml"), "[dotfiles]\n").unwrap();
    }
    std::fs::write(converted.join(".config/mise/dotfiles/rc"), "another's\n").unwrap();
    let said = serde_json::json!({"files": [{
        "target": "~/.rc", "source": converted.join(".config/mise/dotfiles/rc"), "mode": "copy", "state": "missing",
        "origin": {"config_root": converted},
    }], "edits": []});
    place.world.write("fake/status.json", &said.to_string());
    let (before, asked) = (all_of(&home), place.asked(""));
    let commands: [(&[&str], i32); 12] = [
        (&["apply"], 1),
        (&["baseline", "snapshot"], 3),
        (&["baseline", "record"], 0),
        (&["reconcile", "--record", "~/.rc", "--yes"], 1),
        (&["reconcile", "--apply", "~/.rc", "--yes"], 1),
        (&["record"], 1),
        (&["edit", "~/.rc"], 1),
        (&["edit", "--help"], 2),
        (&["update"], 2),
        (&["status"], 2),
        (&["diff"], 2),
        (&["reconcile", "--list"], 1),
    ];
    for (n, (args, code)) in commands.into_iter().enumerate() {
        for (m, variables) in OVERRIDES.into_iter().enumerate() {
            let state = root.join(format!("state-{n}-{m}"));
            let mut command = place.command(args, variables);
            command.env("HOME", &home).env("WS_STATE_DIR", &state);
            command.current_dir(&home);
            let ended = left::start(command, "").finish();
            let is_said = ended.err.contains("not valid UTF-8");
            let is_made = state.exists() || all_of(&home) != before;
            // (The stand-in for mise takes no such words: started, it panics.)
            let is_started = place.asked("") != asked || ended.err.contains("panicked");
            if ended.code != Some(code) || !is_said || is_made || is_started {
                wrong.push(format!("{args:?} {variables:?}: {ended:?}"));
            }
        }
    }
    assert!(wrong.is_empty(), "{} of them: {wrong:#?}", wrong.len());
    let mut command = place.command(&["apply"], &[]);
    command.env("HOME", converted);
    let ended = left::start(command, "").finish();
    assert!(ended.ok(), "a home that is UTF-8 is as before: {ended:?}");
}

/// One that is valid UTF-8 is as before, whatever letters it has.
#[test]
fn a_home_with_other_letters_is_as_before() {
    let place = agreed("letters");
    let home = moved_home(&place, "h\u{f6}m\u{e9} \u{5bb6} \u{fffd}");
    for args in [
        &["baseline", "record"][..],
        &["baseline", "snapshot"],
        &["apply"],
        &["record"],
    ] {
        let ended = left::start(at_home(&place, &home, args), "").finish();
        assert!(ended.ok() && ended.err.is_empty(), "{args:?}: {ended:?}");
    }
    assert_eq!(place.changes_by_mise().len(), 2);
}

/// `ws` compares nothing between the lines that mark a block, and mise writes over what is there. mise says that such a
/// block differs (2026.12.0: `block:<name>`, "differs"): then "no local edit" is not said without that. Of a line that
/// is not in the file, and of a file without the block, it says "missing": nothing is lost there, and the words are as
/// before; as they are where everything is applied.
#[test]
fn that_marked_blocks_are_not_checked_is_said_where_one_differs() {
    let place = agreed("marked");
    for state in ["missing", "applied", "differs"] {
        let said = std::fs::read_to_string(place.world.root.join("fake/status.json")).unwrap();
        let mut said: serde_json::Value = serde_json::from_str(&said).unwrap();
        for edit in said["edits"].as_array_mut().unwrap() {
            let is_block = edit["edit"].as_str().unwrap().starts_with("block");
            let kind = if is_block { "block:mine" } else { "line:one" };
            edit["edit"] = serde_json::json!(kind);
            let state = if is_block { state } else { "missing" };
            edit["state"] = serde_json::json!(state);
        }
        place.world.write("fake/status.json", &said.to_string());
        let but = match state {
            "differs" => ", but an edit inside a marked block is not looked for, and is lost",
            _ => "",
        };
        let apply = place.ws(&["apply"], &[]);
        let hook = place.ws(&["baseline", "snapshot"], &[]);
        let said = "managed file(s): no local edit would be overwritten";
        let first = format!("wsa: checked 5 {said}{but}");
        assert_eq!(apply.out.lines().next(), Some(&*first), "{state}");
        let said = "managed file(s) checked, no local edit the apply could overwrite";
        let all = format!("ws: pre-apply backup: nothing to back up (5 {said}{but})\n");
        assert_eq!(hook.out, all, "{state}");
    }
}

/// The names of the backup sets that a test makes, oldest first; none is the newest.
fn old_sets(how_many: usize) -> impl Iterator<Item = String> {
    (0..how_many).map(|n| format!("20200101-00{:02}{:02}-pre-apply", n / 60, n % 60))
}

/// A directory outside, with what a person has there: unrelated files, a directory of the name of a set and files of
/// the names of stored contents.
fn of_a_person(at: &Path) -> BTreeMap<PathBuf, String> {
    for name in old_sets(60) {
        std::fs::create_dir_all(at.join(&name)).unwrap();
        std::fs::write(at.join(name).join("sentinel"), "a person's\n").unwrap();
    }
    for name in ["notes.txt", "0-mine/deep/sentinel", &"ab".repeat(32)] {
        let file = at.join(name);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, "a person's\n").unwrap();
    }
    all_of(at)
}

/// The store's `backups` or `blobs`, or the store itself, is a link, a junction or another link of Windows to a
/// directory that has other things in it: the clean-up removes nothing there, and says so. (The hook makes a set, with
/// which there are more than are kept; and a changed file is recorded, after which the clean-up looks for contents that
/// nothing names.)
#[test]
fn a_clean_up_removes_nothing_by_way_of_a_link() {
    let mut wrong = Vec::new();
    for (part, is_whole) in [
        ("backups", false),
        ("blobs", false),
        ("backups", true),
        ("blobs", true),
    ] {
        for (kind, make) in each_kind_of_link() {
            if kind == "file" && cfg!(windows) {
                continue; // (nothing is found behind that one, and nothing is written there)
            }
            let case = format!("clean-{part}-{is_whole}-{kind}");
            let place = edited(&case);
            let elsewhere = place.world.root.join("outside");
            let (at, outside) = match is_whole {
                true => (place.dotfiles(), elsewhere.join(part)),
                false => (place.dotfiles().join(part), elsewhere.clone()),
            };
            if at.exists() {
                std::fs::rename(&at, &elsewhere).unwrap();
            }
            let before = of_a_person(&outside);
            if !make(&at, &elsewhere) {
                continue;
            }
            let ended = if part == "backups" {
                place.ws(&["baseline", "snapshot"], &[])
            } else {
                place
                    .world
                    .write("home/.config/mise/dotfiles/rc", "newer\n");
                place.world.write("home/.rc", "newer\n");
                place.ws(&["baseline", "record"], &[])
            };
            let after = all_of(&outside);
            let gone = before.iter().filter(|(path, was)| {
                let is_dir = was.starts_with("a directory");
                let now = after.get(*path);
                now != Some(*was) && !(is_dir && now.is_some())
            });
            let gone = gone.count();
            let is_said = ended.err.contains("cleaned up") && ended.err.contains("link");
            if !ended.ok() || gone > 0 || !is_said || after.len() <= before.len() {
                wrong.push(format!("{case}: {gone} gone: {ended:?}"));
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// The directories are the store's own, and links lie in them (one leads nowhere), and what a person put there: those
/// stay, with what they lead to. What is `ws`'s is cleaned up as ever: the newest fifty sets are kept, and of the stored
/// contents those that a record names.
#[test]
fn a_clean_up_removes_only_what_is_its_own() {
    let place = edited("clean-own");
    let world = &place.world;
    let outside = world.root.join("outside");
    let person = of_a_person(&outside);
    let (backups, blobs) = (
        place.dotfiles().join("backups"),
        place.dotfiles().join("blobs"),
    );
    for name in old_sets(55) {
        std::fs::create_dir_all(backups.join(name).join("home")).unwrap();
    }
    world.write("state/dotfiles/backups/0-mine/sentinel", "a person's\n");
    world.write("state/dotfiles/backups/00-mine.txt", "a person's\n");
    let unused = blobs.join(sha(b"nothing names it"));
    std::fs::write(&unused, "nothing names it").unwrap();
    world.write("state/dotfiles/blobs/notes.txt", "a person's\n");
    std::fs::create_dir(blobs.join("ef".repeat(32))).unwrap();
    let mut stay = vec![
        backups.join("0-mine/sentinel"),
        backups.join("00-mine.txt"),
        blobs.join("notes.txt"),
        blobs.join("ef".repeat(32)),
    ];
    let set = backups.join("20190101-000000-pre-apply");
    left::link_to_directory(&set, &outside.join("0-mine"));
    stay.push(set);
    for (at, to) in [
        (backups.join("20190101-000001-pre-apply"), "not-there"),
        (blobs.join("ab".repeat(32)), "notes.txt"),
        (blobs.join("cd".repeat(32)), "not-there"),
    ] {
        if left::link(&at, &outside.join(to)) {
            stay.push(at);
        }
    }
    let hook = place.ws(&["baseline", "snapshot"], &[]);
    assert!(hook.ok() && hook.err.is_empty(), "{hook:?}");
    world.write("home/.config/mise/dotfiles/rc", "newer\n");
    world.write("home/.rc", "newer\n");
    let record = place.ws(&["baseline", "record"], &[]);
    assert!(record.ok() && record.err.is_empty(), "{record:?}");
    assert_eq!(all_of(&outside), person, "what a link leads to was touched");
    let gone: Vec<_> = stay
        .iter()
        .filter(|path| path.symlink_metadata().is_err())
        .collect();
    assert!(gone.is_empty(), "removed: {gone:#?}");
    let is_kept = |name: &String| backups.join(name).exists();
    let kept: Vec<bool> = old_sets(55).map(|name| is_kept(&name)).collect();
    // (Fifty with the new one.)
    assert_eq!(kept.iter().filter(|is| **is).count(), 49, "{kept:?}");
    assert!(!kept[..6].contains(&true), "not the oldest went: {kept:?}");
    assert!(
        !unused.exists(),
        "a content that nothing names is still there"
    );
    assert!(blobs.join(sha(b"newer\n")).exists());
}

/// A directory with just the name of a backup set counts as one, whoever made it: what is in it may be private. An
/// apply is refused, and it says which file; under another name, or excluded, it is a dotfile as any other.
#[test]
fn a_directory_with_the_name_of_a_backup_set_counts_as_one() {
    let place = agreed_with_a_directory("named-alike");
    let dir = place.world.checkout().join("dotfiles/d");
    let (alike, other) = (dir.join("20260101-000000-notes"), dir.join("notes"));
    std::fs::create_dir(&alike).unwrap();
    std::fs::write(alike.join("x"), "x\n").unwrap();
    for (args, code) in [(&["apply"][..], 1), (&["baseline", "snapshot"], 3)] {
        let ended = place.ws(args, &[]);
        let is_said = names_path(&ended.err, &alike.join("x"));
        assert!(ended.code == Some(code) && is_said, "{ended:?}");
    }
    std::fs::rename(alike, other).unwrap();
    for args in [&["apply"][..], &["baseline", "snapshot"]] {
        let ended = place.ws(args, &[]);
        assert!(ended.ok() && ended.err.is_empty(), "{ended:?}");
    }
}

/// Where the check cannot run, and mise says what it manages: an apply is stopped. A variable that is about backups lets
/// it go ahead without one, and that is said. (`WS_BACKED_UP=1` is `ws apply`'s word to the hook. To `ws apply` itself
/// it says nothing.)
#[test]
fn where_the_check_cannot_run_the_variable_that_lets_an_apply_go_on_is_named() {
    let place = agreed("cannot-check");
    place.cannot_be_checked();
    for (n, variables) in OVERRIDES.into_iter().enumerate() {
        let ended = place.ws(&["baseline", "snapshot"], variables);
        let is_open = n > 0;
        assert_eq!(ended.code, Some(if is_open { 0 } else { 3 }), "{ended:?}");
        // (The caller may have taken copies: that there is none is not said.)
        let name = ["", "WS_BACKED_UP", "WS_NO_BACKUP", "WS_NO_BACKUP"][n];
        let is_named = ended.err.contains(&format!(
            " {name}{GOES_ON}the apply goes ahead without a backup made here"
        ));
        assert_eq!(is_named, is_open, "{variables:?}: {ended:?}");
    }
    goes_on_as_before(&place, "cannot-check");
}

// --- private files, where the check cannot run or is not made -------------------------------------------

/// What is said, in one wording or another, where a variable lets an apply go on without its check,
const GOES_ON: &str = "=1 is set, so ";
/// how a variable is offered that would,
const WAY_PAST: &str = "set WS_NO_BACKUP=1 for that run";
/// and what is said where none does, as nobody can tell what mise would deploy.
const UNKNOWN: &str = "whether mise would deploy copies of private files cannot be told: ";

/// What is wrong where nobody can tell what mise would deploy: in a hook before an apply and in `ws apply`, with each of
/// the variables and both. None of them goes on or offers a way past that is none. What failed is said (`names`), and how
/// it is repaired. Of mise it is only asked what it manages, and nothing of a private file is shown.
fn stops_without_an_answer(place: &Place, case: &str, names: &str) -> Vec<String> {
    let mut wrong = Vec::new();
    for variables in OVERRIDES {
        let variables = &[variables, &[AS_RELEASED]].concat();
        for (args, code) in [(&["baseline", "snapshot"][..], 3), (&["apply"], 1)] {
            let ended = place.ws(args, variables);
            let said = &ended.err;
            let reason = said.split(UNKNOWN).nth(1).unwrap_or_default();
            let is_said = reason.replace('\\', "/").contains(names)
                && reason.contains("Repair that and run this again: `mise dot status --json`")
                && reason.contains("WS_NO_BACKUP=1 does not change that");
            let is_offered = said.contains(WAY_PAST) || said.contains(GOES_ON);
            let is_shown = ended.out.contains("synthetic") || said.contains("synthetic");
            if ended.code != Some(code) || !is_said || is_offered || is_shown {
                wrong.push(format!("{case}: {args:?} {variables:?}: {ended:?}"));
            }
        }
    }
    if !place.changes_by_mise().is_empty() {
        let changes = place.changes_by_mise();
        wrong.push(format!("{case}: mise was started for more: {changes:?}"));
    }
    wrong
}

/// `place`, where the first or the last of the entries that mise names is `entry`, whatever that is.
fn with_any_entry(place: &Place, entry: &serde_json::Value, is_first: bool) {
    let at = place.world.root.join("fake/status.json");
    let mut said: serde_json::Value = serde_json::from_slice(&std::fs::read(&at).unwrap()).unwrap();
    let files = said["files"].as_array_mut().unwrap();
    files.insert(if is_first { 0 } else { files.len() }, entry.clone());
    place.world.write("fake/status.json", &said.to_string());
}

/// One entry whose source mise does not name is enough, whatever else is wrong with it, beside others that are all in
/// order, and wherever it stands: what it would deploy can be anywhere, so also a directory with copies of private files.
#[test]
fn one_source_that_is_not_named_stops_an_apply_whatever_is_set() {
    let mut wrong = Vec::new();
    for (n, entry) in [
        serde_json::json!({"target": "~/x", "mode": "copy", "state": "differs"}),
        serde_json::json!({"target": "~/x", "mode": "copy", "state": "differs", "source": ""}),
        serde_json::json!({"target": "~/x", "mode": "copy", "state": "differs", "source": null}),
        serde_json::json!({"target": "~/x", "mode": "template", "state": "missing", "source": ["/x"]}),
        serde_json::json!({"target": "~/x", "mode": "copy", "state": "differs", "source": {"path": "/x"}}),
        serde_json::json!({"target": "~/x", "mode": "hardlink", "state": "differs", "source": 7}),
        serde_json::json!({"target": "~/x", "source": "", "origin": {"source": null}}),
        serde_json::json!({}),
        serde_json::json!("~/x"),
        serde_json::json!(null),
    ]
    .into_iter()
    .enumerate()
    {
        for is_first in [true, false] {
            let case = format!("not-named-{n}-{is_first}");
            let place = agreed_with_a_directory(&case);
            private_copies(&place.world.root.join("outside/d/ws"), &["backups", "blobs"]);
            with_any_entry(&place, &entry, is_first);
            let named = if entry["target"] == "~/x" { "\"~/x\"" } else { "null" };
            let names = format!("mise names no source for {named}");
            let before = place.everything();
            wrong.extend(stops_without_an_answer(&place, &case, &names));
            if place.everything() != before {
                wrong.push(format!("{case}: something was changed"));
            }
            // (An edit of another entry deploys that one alone, whose source is named.)
            let ended = place.ws(&["edit", "--apply", "~/.rc"], &[]);
            assert!(ended.ok(), "{case}: {ended:?}");
            let started = place.changes_by_mise().len();
            for target in ["~/x", "~/new"] {
                let ended = place.ws(&["edit", "--apply", target], &[("WS_NO_BACKUP", "1")]);
                if ended.code != Some(1) || !ended.err.contains(&names) {
                    wrong.push(format!("{case}: an edit of {target}: {ended:?}"));
                }
            }
            assert_eq!(place.changes_by_mise().len(), started, "{case}");
        }
    }
    assert!(wrong.is_empty(), "{} of them: {wrong:#?}", wrong.len());
}

/// As the real mise puts it, a file that it only tracks has no source, and neither has one that it removes: nothing is
/// deployed for them, so that none is named says nothing. A variable lets an apply go on as before.
#[test]
fn what_is_only_tracked_or_removed_needs_no_source() {
    for (mode, state, source) in [
        ("track", "tracked", serde_json::json!("")),
        ("absent", "differs", serde_json::Value::Null),
    ] {
        let place = agreed_with_a_directory(&format!("no-source-{mode}"));
        let entry = serde_json::json!({
            "target": "~/x", "source": source, "mode": mode, "state": state, "origin": {"source": null},
        });
        with_any_entry(&place, &entry, false);
        place.cannot_be_checked();
        goes_on_as_before(&place, mode);
        let copy = private_copies(&place.world.checkout().join("dotfiles/d/ws"), &["blobs"]);
        let begun = place.changes_by_mise().len();
        let ended = place.ws(&["apply"], &[("WS_NO_BACKUP", "1")]);
        assert_eq!(ended.code, Some(1), "{mode}: {ended:?}");
        assert!(names_path(&ended.err, &copy[0]), "{mode}: {ended:?}");
        assert_eq!(place.changes_by_mise().len(), begun, "{mode}");
    }
}

/// mise names a source, and there is nothing in that place, or it is a link that leads nowhere: it may only be away (a
/// disk that is not mounted), with copies of private files in it. mise itself deploys nothing then.
#[test]
fn a_source_that_is_not_there_stops_an_apply_whatever_is_set() {
    let mut wrong = Vec::new();
    for how in ["outside", "in the checkout", "below a file", "a link"] {
        let case = format!("not-there-{}", how.replace(' ', "-"));
        let place = agreed_with_a_directory(&case);
        let world = &place.world;
        let source = match how {
            "outside" => world.root.join("away/d"),
            "in the checkout" => world.checkout().join("dotfiles/away"),
            "below a file" => world.checkout().join("dotfiles/rc/away"),
            #[cfg(unix)]
            _ => {
                let link = world.checkout().join("dotfiles/away");
                std::os::unix::fs::symlink(world.root.join("away/d"), &link).unwrap();
                link
            }
            #[cfg(windows)]
            _ => continue,
        };
        directory_from(&place, &source);
        place.cannot_be_checked();
        let names = source.to_str().unwrap().replace('\\', "/");
        wrong.extend(stops_without_an_answer(&place, &case, &names));
        let ended = place.ws(&["edit", "--apply", "~/d"], &[]);
        if ended.code != Some(1) || !names_path(&ended.err, &source) {
            wrong.push(format!("{case}: an edit: {ended:?}"));
        }
    }
    assert!(wrong.is_empty(), "{} of them: {wrong:#?}", wrong.len());
}

/// Here nothing else keeps the check from running. mise names a source and doesn't call it missing, and when `ws` looks,
/// it isn't there: a disk that comes and goes, say, and it can be back when mise copies. So nobody has looked at it. It
/// is no directory with nothing private in it, and no file that the repo has no more: no apply goes ahead, whatever is
/// set. Once it is there again it is looked at like any other.
#[test]
fn a_source_that_is_away_when_it_is_looked_at_is_no_empty_one() {
    let mut wrong = Vec::new();
    for how in ["a directory", "a directory that is new here", "a file"] {
        let case = format!("away-{}", how.replace(' ', "-"));
        let place = agreed_with_a_directory(&case);
        let world = &place.world;
        let (live, source) = (world.home().join("d"), world.root.join("outside/d"));
        let mut copies = Vec::new();
        if how == "a directory" {
            copies = private_copies(&source.join("ws"), &["backups", "blobs"]);
        } else {
            std::fs::remove_file(live.join("a")).unwrap();
            std::fs::remove_dir(&live).unwrap();
        }
        if how == "a file" {
            world.write("home/d", "a person's own line\n");
            world.write("outside/d", "what the repo has\n");
        } else if copies.is_empty() {
            copies = private_copies(&source.join("ws"), &["backups", "blobs"]);
            let said = std::fs::read_to_string(world.root.join("fake/status.json")).unwrap();
            world.write(
                "fake/status.json",
                &said.replace("\"differs\"", "\"missing\""),
            );
        }
        directory_from(&place, &source);
        let away = world.root.join("away");
        std::fs::rename(&source, &away).unwrap();
        let before = place.everything();
        let names = source.to_str().unwrap().replace('\\', "/");
        wrong.extend(stops_without_an_answer(&place, &case, &names));
        if place.everything() != before {
            wrong.push(format!("{case}: something was changed"));
        }
        std::fs::rename(&away, &source).unwrap();
        if let Some(copy) = copies.first() {
            wrong.extend(goes_on_all_the_same(&place, &case, copy));
            continue;
        }
        let ended = place.ws(&["baseline", "snapshot"], &[]);
        if !ended.ok() || !ended.out.contains("backed up") {
            wrong.push(format!("{case}: there again: {ended:?}"));
        }
    }
    assert!(wrong.is_empty(), "{} of them: {wrong:#?}", wrong.len());
}

/// The same of a template, whose live file nobody has touched: what mise would make of it then, nobody has looked at
/// either.
#[test]
fn a_template_that_is_away_when_it_is_looked_at_is_not_applied_unseen() {
    let place = agreed_with_a_directory("away-a-template");
    let source = place.world.checkout().join("dotfiles/zshrc.tera");
    let away = place.world.root.join("away");
    std::fs::rename(&source, &away).unwrap();
    let before = place.everything();
    let names = source.to_str().unwrap().replace('\\', "/");
    let wrong = stops_without_an_answer(&place, "away-a-template", &names);
    assert!(wrong.is_empty(), "{} of them: {wrong:#?}", wrong.len());
    assert!(place.everything() == before, "something was changed");
    std::fs::rename(&away, &source).unwrap();
    let ended = place.ws(&["baseline", "snapshot"], &[]);
    assert!(ended.ok(), "there again: {ended:?}");
}

/// Two things are wrong that have nothing to do with each other: for one the check can't run, and the other is a source
/// that isn't there, or one with copies of private files. Both are said, by the hook and by `ws apply`. Whoever repairs
/// only the one that is named would be stopped again, by something nobody had told them of.
#[test]
fn why_the_check_could_not_run_is_said_beside_what_else_stops_an_apply() {
    for is_there in [true, false] {
        let place = agreed_with_a_directory(&format!("two-reasons-{is_there}"));
        let source = place.world.root.join("outside/d");
        if is_there {
            private_copies(&source.join("ws"), &["backups"]);
        }
        directory_from(&place, &source);
        place.cannot_be_checked();
        for variables in OVERRIDES {
            for (args, code) in [(&["baseline", "snapshot"][..], 3), (&["apply"], 1)] {
                let ended = place.ws(args, variables);
                let case = format!("{is_there}: {args:?} {variables:?}: {ended:?}");
                assert_eq!(ended.code, Some(code), "{case}");
                assert!(names_path(&ended.err, &source), "{case}");
                assert!(
                    ended.err.contains("~/.two is not what the repo has there"),
                    "{case}"
                );
            }
        }
        assert_eq!(place.changes_by_mise(), Vec::<String>::new());
    }
}

/// mise says twice where a source is (`origin.source` and `source`), and the check goes by the first, or by the other
/// where that one says nothing. So does the look for private files where the check can't run: what one of the two
/// doesn't say is no reason to refuse, and of two that differ the one is looked at that the check would take.
#[test]
fn a_source_is_the_one_that_the_check_goes_by() {
    for (n, said) in [
        serde_json::json!(null),
        serde_json::json!(""),
        serde_json::json!([1]),
    ]
    .into_iter()
    .enumerate()
    {
        for only in ["source", "origin"] {
            let place = agreed_with_a_directory(&format!("one-of-two-{n}-{only}"));
            let at = place.world.root.join("fake/status.json");
            let mut status: serde_json::Value =
                serde_json::from_slice(&std::fs::read(&at).unwrap()).unwrap();
            let entry = status["files"].as_array_mut().unwrap().last_mut().unwrap();
            match only {
                "source" => entry["origin"]["source"] = said.clone(),
                _ => entry["source"] = said.clone(),
            }
            place.world.write("fake/status.json", &status.to_string());
            place.cannot_be_checked();
            goes_on_as_before(&place, only);
        }
    }
    let place = agreed_with_a_directory("two-that-differ");
    let source = place.world.root.join("outside/d");
    // (One copy: of two the one is named that the system lists first.)
    let copies = private_copies(&source.join("ws"), &["backups"]);
    directory_from(&place, &source);
    let said = std::fs::read_to_string(place.world.root.join("fake/status.json")).unwrap();
    let mut said: serde_json::Value = serde_json::from_str(&said).unwrap();
    let entry = said["files"].as_array_mut().unwrap().last_mut().unwrap();
    entry["source"] = serde_json::json!(place.world.checkout().join("dotfiles/d"));
    place.world.write("fake/status.json", &said.to_string());
    place.cannot_be_checked();
    let wrong = goes_on_all_the_same(&place, "two-that-differ", &copies[0]);
    assert!(wrong.is_empty(), "{} of them: {wrong:#?}", wrong.len());
}

/// A directory that nobody else can list as long as this is held.
struct Closed {
    _held: std::fs::File,
    #[cfg(unix)]
    was: (PathBuf, std::fs::Permissions),
}

impl Closed {
    /// (`mode`, on Unix: what is left of its rights.)
    #[cfg_attr(windows, expect(unused_variables))]
    fn new(dir: &Path, mode: u32) -> Closed {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let held = std::fs::File::open(dir).unwrap();
            let was = held.metadata().unwrap().permissions();
            std::fs::set_permissions(dir, std::fs::Permissions::from_mode(mode)).unwrap();
            Closed {
                _held: held,
                was: (dir.to_path_buf(), was),
            }
        }
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
            let mut options = std::fs::OpenOptions::new();
            options.read(true).share_mode(0);
            let options = options.custom_flags(FILE_FLAG_BACKUP_SEMANTICS);
            Closed {
                _held: options.open(dir).unwrap(),
            }
        }
    }
}

#[cfg(unix)]
impl Drop for Closed {
    fn drop(&mut self) {
        let _ = std::fs::set_permissions(&self.was.0, self.was.1.clone());
    }
}

/// A source that cannot be opened to be listed, or a directory somewhere in it, is not an empty one: there are copies of
/// private files in it here. So it is where it can be listed and nothing in it be looked at.
#[test]
fn a_directory_that_cannot_be_listed_is_no_empty_one() {
    let mut wrong = Vec::new();
    for (n, (rel, mode)) in [
        ("", 0o300),
        ("in/side", 0o300),
        ("in/side", 0o400),
        ("in", 0o000),
    ]
    .into_iter()
    .enumerate()
    {
        let case = format!("not-listed-{n}");
        let place = agreed_with_a_directory(&case);
        let world = &place.world;
        #[cfg(unix)]
        if left::reads_anything(&world.root) {
            return;
        }
        let outside = world.root.join("outside/d");
        private_copies(&outside.join("in/side"), &["backups", "blobs"]);
        directory_from(&place, &outside);
        place.cannot_be_checked();
        let dir = if rel.is_empty() {
            outside.clone()
        } else {
            outside.join(rel)
        };
        let closed = Closed::new(&dir, mode);
        let names = dir.to_str().unwrap().replace('\\', "/");
        wrong.extend(stops_without_an_answer(&place, &case, &names));
        let ended = place.ws(&["edit", "--apply", "~/d"], &[]);
        if ended.code != Some(1) || !names_path(&ended.err, &dir) {
            wrong.push(format!("{case}: an edit: {ended:?}"));
        }
        drop(closed);
    }
    assert!(wrong.is_empty(), "{} of them: {wrong:#?}", wrong.len());
}

/// That there is nothing is known where mise says so, or where a source is listed to its end and is empty: then there is
/// nothing private in it, and a variable lets an apply go on without a backup as before. So it does past a link to
/// nowhere in a source, which mise cannot copy.
#[test]
fn what_is_known_to_be_empty_stops_nothing() {
    for how in ["no entry", "an empty source", "a link to nowhere in it"] {
        let place = agreed_with_a_directory(&format!("empty-{}", how.replace(' ', "-")));
        let world = &place.world;
        let source = world.checkout().join("dotfiles/d");
        std::fs::remove_file(source.join("a")).unwrap();
        // (Nothing deploys these.)
        private_copies(&world.checkout().join("notes/ws"), &["backups", "blobs"]);
        private_copies(&world.root.join("outside/d/ws"), &["backups", "blobs"]);
        match how {
            "no entry" => world.write("fake/status.json", "{\"files\": [], \"edits\": 3}"),
            "an empty source" => place.cannot_be_checked(),
            _ => {
                #[cfg(unix)]
                std::os::unix::fs::symlink("nowhere", source.join("lost")).unwrap();
                place.cannot_be_checked();
            }
        }
        goes_on_as_before(&place, how);
    }
}

/// What mise says of `~/d`, whose source is `source`.
fn directory_from(place: &Place, source: &Path) {
    let at = place.world.root.join("fake/status.json");
    let mut said: serde_json::Value = serde_json::from_slice(&std::fs::read(&at).unwrap()).unwrap();
    let files = said["files"].as_array_mut().unwrap();
    let entry = files
        .iter_mut()
        .find(|file| file["target"] == "~/d")
        .unwrap();
    entry["source"] = serde_json::json!(source);
    entry["origin"]["source"] = serde_json::json!(source);
    place.world.write("fake/status.json", &said.to_string());
}

/// What is wrong where `place` has `copies` that mise would deploy, and its check cannot run: a hook before an apply
/// and `ws apply`, with each of the variables and both. Whatever is set, neither goes on, what is in the way is named,
/// and no variable is offered.
fn goes_on_all_the_same(place: &Place, case: &str, copy: &Path) -> Vec<String> {
    let mut wrong = Vec::new();
    let before = place.everything();
    for variables in OVERRIDES {
        let variables = &[variables, &[AS_RELEASED]].concat();
        for (args, code) in [(&["baseline", "snapshot"][..], 3), (&["apply"], 1)] {
            let ended = place.ws(args, variables);
            let is_said = names_path(&ended.err, copy) && ended.err.contains("private files");
            let is_offered = ended.err.contains(WAY_PAST) || ended.err.contains(GOES_ON);
            let is_shown = ended.out.contains("synthetic") || ended.err.contains("synthetic");
            if ended.code != Some(code) || !is_said || is_offered || is_shown {
                wrong.push(format!("{case}: {args:?} {variables:?}: {ended:?}"));
            }
        }
    }
    if !place.changes_by_mise().is_empty() || place.everything() != before {
        wrong.push(format!("{case}: something was changed"));
    }
    wrong
}

/// And where there is none, each of them goes on as before with the variable that is for it, and where none is set, the
/// one that would help is named. (A release that is too old for the checkout does not stop a hook whose caller took the
/// copies.)
fn goes_on_as_before(place: &Place, case: &str) {
    let is_old = case.ends_with("older-ws");
    for (n, variables) in OVERRIDES.into_iter().enumerate() {
        let variables = &[variables, &[AS_RELEASED]].concat();
        let hook = place.ws(&["baseline", "snapshot"], variables);
        let code = if n > 0 { 0 } else { 3 };
        assert_eq!(hook.code, Some(code), "{case} {variables:?}: {hook:?}");
        let apply = place.ws(&["apply"], variables);
        assert_eq!(apply.ok(), n > 1, "{case} {variables:?}: {apply:?}");
        let is_said = [&hook, &apply].map(|ended| ended.err.contains(GOES_ON));
        assert_eq!(
            is_said,
            [n == 2 || n > 0 && !is_old, n > 1],
            "{case} {variables:?}: {hook:?} {apply:?}"
        );
        let is_offered = [&hook, &apply].map(|ended| ended.err.contains(WAY_PAST));
        assert_eq!(
            is_offered,
            [n == 0, n < 2],
            "{case} {variables:?}: {hook:?} {apply:?}"
        );
    }
}

/// One managed file that has nothing to do with it is enough for the check not to run, in each of several ways. A
/// variable then lets an apply go on without a backup. It is no word for what else the apply would do: the copies of
/// private files that an older `ws` left where mise deploys from are looked for all the same.
#[test]
fn no_variable_lets_private_files_out_where_the_check_cannot_run() {
    let mut wrong = Vec::new();
    for kind in ["backups", "blobs", "unfinished"] {
        for how in [
            "closed",
            "another kind",
            "a state",
            "a template",
            "an older ws",
        ] {
            let case = format!("unchecked-{kind}-{}", how.replace(' ', "-"));
            let place = agreed_with_a_directory(&case);
            let world = &place.world;
            let source = world.checkout().join("dotfiles/d");
            let copies = private_copies(&source.join("ws"), &[kind]);
            let mut said = std::fs::read_to_string(world.root.join("fake/status.json")).unwrap();
            let mut held = None;
            match how {
                #[cfg(unix)]
                "closed" if left::reads_anything(&world.root) => continue,
                "closed" => held = Some(close_to_readers(&world.home().join(".two"))),
                "another kind" => {
                    std::fs::remove_file(world.home().join(".two")).unwrap();
                    std::fs::create_dir(world.home().join(".two")).unwrap();
                }
                "a state" => said = said.replacen("\"applied\"", "\"half\"", 1),
                "a template" => {
                    let at = world.checkout().join("dotfiles/zshrc.tera");
                    std::fs::remove_file(&at).unwrap();
                    std::fs::create_dir(&at).unwrap();
                }
                _ => world.write("home/.config/mise/config.toml", NEWER_PIN),
            }
            world.write("fake/status.json", &said);
            wrong.extend(goes_on_all_the_same(&place, &case, &copies[0]));
            // (The same world without them.)
            std::fs::rename(source.join("ws"), world.root.join("private")).unwrap();
            goes_on_as_before(&place, &case);
            drop(held);
        }
    }
    assert!(wrong.is_empty(), "{} of them: {wrong:#?}", wrong.len());
}

/// A release, and no build of a developer, which may work with any checkout.
const AS_RELEASED: (&str, &str) = ("WS_ASSUME_RELEASE", "1");

/// A checkout that pins a later release than this one.
const NEWER_PIN: &str = "[tools]\n\"github:ArrushC/workstation\" = { version = \"99.0.0\", version_prefix = \"ws-v\" }\n\n[dotfiles]\n";

/// mise itself does not say what it manages: it ends with an error, says something that is no list, or leaves out where
/// the files of an entry are. Then nobody can tell what would be deployed, and from where: nothing is, whatever is set
/// and whether or not there are copies of private files, in the checkout or outside it.
#[test]
fn where_mise_does_not_say_what_it_manages_nothing_is_applied() {
    let mut wrong = Vec::new();
    for (n, (said, code, names)) in [
        ("{", 0, "mise dot status --json: unreadable output"),
        ("", 0, "mise dot status --json: unreadable output"),
        (
            "no list at all\n",
            0,
            "mise dot status --json: unreadable output",
        ),
        ("[]", 0, "mise lists no files"),
        ("{\"files\": null}", 0, "mise lists no files"),
        ("{\"files\": 3}", 0, "mise lists no files"),
        ("{\"files\": [3]}", 0, "mise names no source for null"),
        (
            "{\"files\": [{\"target\": \"~/d\", \"mode\": \"copy\", \"state\": \"differs\"}]}",
            0,
            "mise names no source for \"~/d\"",
        ),
        ("", 1, "mise dot status exited 1"),
        ("killed\n", 137, "killed"),
    ]
    .into_iter()
    .enumerate()
    {
        for copies_in in ["", "home/.config/mise/dotfiles/d/ws", "outside/d/ws"] {
            let case = format!("unlisted-{n}-{}", copies_in.replace('/', "-"));
            let place = agreed_with_a_directory(&case);
            let world = &place.world;
            world.write("fake/status.json", said);
            let rule = format!("dot status --json\tstatus.json\t{code}\n");
            world.write("fake/mise.rules", &rule);
            if !copies_in.is_empty() {
                private_copies(&world.root.join(copies_in), &["blobs", "backups"]);
            }
            let before = place.everything();
            wrong.extend(stops_without_an_answer(&place, &case, names));
            if place.everything() != before {
                wrong.push(format!("{case}: something was changed"));
            }
        }
    }
    assert!(wrong.is_empty(), "{} of them: {wrong:#?}", wrong.len());
}

/// A copy that cannot be read just now may be deployed a moment later: another program has it for itself, or a person has
/// taken it away from everyone first. Its name says what it is, also where it was moved to another directory. Something in
/// a source that is no file and no directory is not waited for.
#[test]
fn a_private_copy_that_cannot_be_read_is_known_by_its_name() {
    let place = agreed_with_a_directory("unreadable-copy");
    let world = &place.world;
    #[cfg(unix)]
    if left::reads_anything(&world.root) {
        return;
    }
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        let pipe = world.checkout().join("dotfiles/d/pipe");
        let pipe = std::ffi::CString::new(pipe.as_os_str().as_bytes()).unwrap();
        // SAFETY: `pipe` is a terminated string that outlives the call.
        assert_eq!(unsafe { libc::mkfifo(pipe.as_ptr(), 0o600) }, 0);
    }
    place.cannot_be_checked();
    goes_on_as_before(&place, "a pipe");
    let mut wrong = Vec::new();
    for dir in ["blobs", "contents"] {
        let state = world.checkout().join(format!("dotfiles/d/in-{dir}"));
        let mut copy = private_copies(&state, &["blobs"]).remove(0);
        if dir != "blobs" {
            let to = state.join(dir);
            std::fs::rename(copy.parent().unwrap(), &to).unwrap();
            copy = to.join(copy.file_name().unwrap());
        }
        let held = close_to_readers(&copy);
        for variables in OVERRIDES {
            for (args, code) in [(&["baseline", "snapshot"][..], 3), (&["apply"], 1)] {
                let ended = place.ws(args, variables);
                let is_said = names_path(&ended.err, &copy);
                if ended.code != Some(code) || !is_said {
                    wrong.push(format!("{dir}, {args:?} {variables:?}: {ended:?}"));
                }
            }
        }
        drop(held);
        std::fs::rename(&state, world.root.join(format!("away-{dir}"))).unwrap();
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// An entry's source can be anywhere. Where mise names it, it is looked at wherever it is. Where mise names nothing,
/// nobody can know of one outside the checkout: then nothing is applied.
#[test]
fn a_source_outside_the_checkout_is_looked_at_or_nothing_is_applied() {
    let place = agreed_with_a_directory("outside");
    let world = &place.world;
    let outside = world.root.join("outside/d");
    let copies = private_copies(&outside, &["backups"]);
    directory_from(&place, &outside);
    place.cannot_be_checked();
    let mut wrong = goes_on_all_the_same(&place, "outside", &copies[0]);
    world.write("fake/status.json", "{");
    let why = "mise dot status --json: unreadable output";
    wrong.extend(stops_without_an_answer(&place, "not named", why));
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// A file that cannot be read is no private copy, and nobody has read it before: where a variable lets an apply go on
/// without the check, it goes on. So does an edit that applies a file which mise does not manage yet, for which all of
/// the checkout is looked at.
#[test]
fn a_file_that_cannot_be_read_stops_nothing_where_the_check_cannot_run() {
    for at in ["dotfiles/d/closed", "notes/closed"] {
        let place = agreed_with_a_directory(&format!("closed-{}", at.replace('/', "-")));
        let world = &place.world;
        #[cfg(unix)]
        if left::reads_anything(&world.root) {
            return;
        }
        world.write(&format!("home/.config/mise/{at}"), "x\n");
        let _held = close_to_readers(&world.checkout().join(at));
        place.cannot_be_checked();
        goes_on_as_before(&place, at);
        let ended = place.ws(&["edit", "--apply", "--yes", "~/new"], &[]);
        assert!(ended.ok(), "{at}: {ended:?}");
    }
}

/// A stored content that is no longer just what was stored is private all the same: git may have changed its line ends as
/// it put it in this checkout, or it was cut short. Its name and where it lies say what it is, whoever looks.
#[test]
fn a_stored_content_that_was_changed_is_known_where_it_lies() {
    let mut wrong = Vec::new();
    for (n, holds) in [&b"synthetic private content\r\n"[..], b"synth", b""]
        .into_iter()
        .enumerate()
    {
        let place = agreed_with_a_directory(&format!("changed-content-{n}"));
        let source = place.world.checkout().join("dotfiles/d/ws");
        let copy = private_copies(&source, &["blobs"]).remove(0);
        std::fs::write(&copy, holds).unwrap();
        for (args, code) in [
            (&["baseline", "snapshot"][..], 3),
            (&["apply"], 1),
            (&["edit", "--apply", "~/d"], 1),
        ] {
            let ended = place.ws(args, &[]);
            if ended.code != Some(code) || !names_path(&ended.err, &copy) {
                wrong.push(format!("{args:?}, {n}: {ended:?}"));
            }
        }
        if !place.changes_by_mise().is_empty() {
            wrong.push(format!("{n}: {:?}", place.changes_by_mise()));
        }
    }
    assert!(wrong.is_empty(), "{} of them: {wrong:#?}", wrong.len());
}

/// mise knows an entry by other spellings of its target than `ws` does. Where a word is the target of none, any of the
/// sources that mise names may be meant, one outside the checkout too.
#[test]
fn an_edit_that_applies_is_looked_at_however_the_target_is_spelled() {
    let mut wrong = Vec::new();
    let place = agreed_with_a_directory("spelled");
    let outside = place.world.root.join("outside/d");
    let copies = private_copies(&outside, &["backups"]);
    directory_from(&place, &outside);
    let home = place.home();
    let dotted = format!("{home}/x/../d");
    for target in ["~/d", "~/x/../d", &dotted, "~/D", "~/d/a"] {
        for args in [
            &["edit", "--apply", target][..],
            &["edit", "--yes", "--apply", target],
        ] {
            let ended = place.ws(args, &[]);
            if ended.code != Some(1) || !names_path(&ended.err, &copies[0]) {
                wrong.push(format!("{args:?}: {ended:?}"));
            }
        }
    }
    assert!(wrong.is_empty(), "{} of them: {wrong:#?}", wrong.len());
    assert!(place.changes_by_mise().is_empty());
    // (An option is no word for an entry.)
    for args in [
        &["edit", "--apply", "~/.rc"][..],
        &["edit", "--apply", "--yes", "~/.rc"],
        &["edit", "-y", "--apply", "--prompt-secrets", "--", "~/.rc"],
    ] {
        let ended = place.ws(args, &[]);
        assert!(ended.ok(), "{args:?}: {ended:?}");
    }
}

/// With some options mise deploys from elsewhere than is looked at, or as another configuration has it. `ws edit --apply`
/// does not pass those on, wherever they stand and however they are written, as `ws apply` does not; nor does a variable
/// change that. Without `--apply` they are passed on as before, and so are all the others with it.
#[test]
fn an_edit_that_applies_takes_no_other_source_or_configuration() {
    let mut wrong = Vec::new();
    for (n, variables) in OVERRIDES.into_iter().enumerate() {
        let place = agreed_with_a_directory(&format!("elsewhere-{n}"));
        let elsewhere = place.world.root.join("elsewhere");
        private_copies(&elsewhere.join("ws"), &["backups"]);
        let at = elsewhere.to_str().unwrap();
        for (words, option) in [
            (vec!["--source", at], "--source"),
            (vec![&format!("--source={at}")], "--source"),
            (vec!["-s", at], "-s"),
            (vec![&format!("-s{at}")], "-s"),
            (vec![&format!("-ys{at}")], "-s"),
            (vec!["-C", at], "-C"),
            (vec![&format!("-C{at}")], "-C"),
            (vec!["--cd", at], "--cd"),
            (vec![&format!("--cd={at}")], "--cd"),
            (vec!["-j", "4", "-C", at], "-C"),
            (vec!["--jobs", "4", "--cd", at], "--cd"),
            (vec!["-m", "copy", "-C", at], "-C"),
            (vec!["-E", "other"], "-E"),
            (vec!["-Eother"], "-E"),
            (vec!["--env", "other"], "--env"),
            (vec!["--env=other"], "--env"),
            // (The name that it had before: mise takes it still, and no help shows it.)
            (vec!["-P", "other"], "-P"),
            (vec!["-Pother"], "-P"),
            (vec!["-yPother"], "-P"),
            (vec!["--profile", "other"], "--profile"),
            (vec!["--profile=other"], "--profile"),
        ] {
            let before = place.changes_by_mise().len();
            for args in [
                [&["edit", "--apply"], &words[..], &["~/d"]].concat(),
                [&["edit", "~/new"], &words[..], &["--yes", "--apply=true"]].concat(),
            ] {
                let ended = place.ws(&args, variables);
                let words = [
                    &format!("{option} changes what mise applies"),
                    "Leave it out, or --apply.",
                ];
                let is_said = words.iter().all(|it| ended.err.contains(*it));
                if ended.code != Some(1) || !is_said || place.changes_by_mise().len() != before {
                    wrong.push(format!("{args:?} {variables:?}: {ended:?}"));
                }
            }
            let args = [&["edit"], &words[..], &["~/d"]].concat();
            let ended = place.ws(&args, variables);
            assert!(ended.ok(), "{args:?} {variables:?}: {ended:?}");
        }
        for words in [
            &["--mode", "copy"][..],
            &["--mode=copy"],
            &["-m", "copy"],
            &["-msymlink"],
            &["--group", "one"],
            &["-j", "4"],
            &["-j4", "-qv", "-y"],
            &["--prompt-secrets", "--yes"],
        ] {
            let args = [&["edit", "--apply"], words, &["~/d"]].concat();
            let ended = place.ws(&args, variables);
            if !ended.ok() {
                wrong.push(format!("{args:?} {variables:?}: {ended:?}"));
            }
        }
    }
    assert!(wrong.is_empty(), "{} of them: {wrong:#?}", wrong.len());
}

/// `place`, where mise names one entry more.
fn with_an_entry(place: &Place, target: &str, source: &Path, mode: &str) {
    let world = &place.world;
    let at = world.root.join("fake/status.json");
    let mut said: serde_json::Value = serde_json::from_slice(&std::fs::read(&at).unwrap()).unwrap();
    let config = world.checkout().join("config.toml");
    said["files"]
        .as_array_mut()
        .unwrap()
        .push(serde_json::json!({
            "target": target, "source": source, "mode": mode, "state": "applied",
            "origin": {"config": config, "config_root": world.home(), "source": source},
        }));
    world.write("fake/status.json", &said.to_string());
}

/// An entry that makes links deploys no copies: what lies where it leads is as little a reason to stop as it is for an
/// apply. The same directory is looked at where an entry copies it.
#[test]
fn what_a_link_leads_to_is_no_source() {
    for mode in ["symlink", "symlink-each"] {
        let place = agreed_with_a_directory(&format!("leads-to-{mode}"));
        let content = "another program names its files so, too\n";
        let at = format!("other/{}", sha(content.as_bytes()));
        place.world.write(&at, content);
        let other = place.world.root.join("other");
        with_an_entry(&place, "~/other", &other, mode);
        for args in [&["edit", "--apply", "--yes", "~/new"][..], &["apply"]] {
            let ended = place.ws(args, &[]);
            assert!(ended.ok(), "{mode} {args:?}: {ended:?}");
        }
        let begun = place.changes_by_mise().len();
        with_an_entry(&place, "~/copied", &other, "copy");
        let ended = place.ws(&["edit", "--apply", "--yes", "~/new"], &[]);
        assert_eq!(ended.code, Some(1), "{mode}: {ended:?}");
        assert_eq!(place.changes_by_mise().len(), begun, "{mode}");
    }
}

/// Where mise does not say what it has, nobody can tell what an edit would deploy that applies, so it is not started, as
/// an apply is not. Without `--apply` it is: that is how a person repairs it. Where mise does say it, nothing is said.
#[test]
fn an_edit_that_applies_is_not_started_where_mise_gives_no_answer() {
    let place = agreed_with_a_directory("edit-without-an-answer");
    for (n, variables) in OVERRIDES.into_iter().enumerate() {
        place.world.write("fake/mise.rules", WITH_AN_ANSWER);
        for (args, is_started) in [
            (&["edit", "--apply", "~/d"][..], true),
            (&["edit", "~/d"], true),
        ] {
            let ended = place.ws(args, variables);
            assert_eq!(ended.ok(), is_started, "{args:?} {variables:?}: {ended:?}");
            assert!(!ended.err.contains(UNKNOWN), "{args:?}: {ended:?}");
        }
        let without = WITH_AN_ANSWER.replacen("\t0", "\t1", 1);
        place.world.write("fake/mise.rules", &without);
        let ended = place.ws(&["edit", "--apply", "~/d"], variables);
        assert_eq!(ended.code, Some(1), "{variables:?}: {ended:?}");
        assert!(ended.err.contains(UNKNOWN), "{variables:?}: {ended:?}");
        let ended = place.ws(&["edit", "~/d"], variables);
        assert!(ended.ok(), "{variables:?}: {ended:?}");
        assert_eq!(place.changes_by_mise().len(), 3 * (n + 1), "{variables:?}");
    }
}

/// What the stand-in for mise goes by where it says what it manages.
const WITH_AN_ANSWER: &str = "dot status --json\tstatus.json\t0\ndot diff\tdiff.txt\t0\n";

/// What git's LFS has of the checkout is no copy of a private file, though each content there has its digest for a name.
/// Where all of the checkout is looked at, that is passed over, and a copy is found all the same. So it is with what it
/// has of a submodule, beside a file that mise tracks, for which it names no source, and beside a link to the checkout.
#[test]
fn what_git_has_of_its_own_stops_nothing() {
    let place = agreed_with_a_directory("large-files");
    let world = &place.world;
    let name = sha(b"a large file\n");
    let at = format!("home/.config/mise/.git/lfs/objects/{}/{name}", &name[..2]);
    world.write(&at, "a large file\n");
    let goes_on = |case: &str| {
        let ended = place.ws(&["edit", "--apply", "--yes", "~/new"], &[]);
        assert!(ended.ok(), "{case}: {ended:?}");
    };
    goes_on("alone");
    let of_a_submodule = at.replace("/.git/", "/.git/modules/dotfiles/nvim/");
    world.write(&of_a_submodule, "a large file\n");
    goes_on("those of a submodule");
    with_an_entry(&place, "~/.tracked", Path::new(""), "track");
    goes_on("a file that is tracked");
    with_an_entry(&place, "~/link", &world.checkout(), "symlink");
    goes_on("a link to the checkout");
    with_an_entry(&place, "~/all", &world.checkout(), "copy");
    place.cannot_be_checked();
    goes_on_as_before(&place, "large files");
    let begun = place.changes_by_mise().len();
    let copy = private_copies(&world.checkout().join("notes"), &["blobs"]).remove(0);
    for args in [&["edit", "--apply", "~/new"][..], &["apply"]] {
        let ended = place.ws(args, &[("WS_NO_BACKUP", "1")]);
        assert_eq!(ended.code, Some(1), "{args:?}: {ended:?}");
        assert!(names_path(&ended.err, &copy), "{args:?}: {ended:?}");
    }
    assert_eq!(place.changes_by_mise().len(), begun);
}

/// `ws apply` takes another configuration by none of its names either: what it looked at would not be what is applied.
#[test]
fn an_apply_takes_no_other_configuration_by_its_old_name() {
    let mut wrong = Vec::new();
    for (n, variables) in OVERRIDES.into_iter().enumerate() {
        let place = agreed_with_a_directory(&format!("old-name-{n}"));
        for args in [
            &["apply", "-P", "other"][..],
            &["apply", "-Pother"],
            &["apply", "-nPother"],
            &["apply", "--profile", "other"],
            &["apply", "--profile=other"],
            &["apply", "-m", "status"],
            &["apply", "-m", "-C/x"],
        ] {
            let ended = place.ws(args, variables);
            if ended.code != Some(1) || !ended.err.contains("wsa: refusing: ") {
                wrong.push(format!("{args:?} {variables:?}: {ended:?}"));
            }
        }
        if !place.changes_by_mise().is_empty() {
            wrong.push(format!("{variables:?}: {:?}", place.changes_by_mise()));
        }
    }
    assert!(wrong.is_empty(), "{} of them: {wrong:#?}", wrong.len());
}

/// A directory with the name of git's in a source is deployed as every other one: mise copies it. A copy of a private file
/// in there is found, and so it is in one with the name of LFS's.
#[test]
fn a_git_directory_in_a_source_is_looked_at() {
    for (n, kind) in ["backups", "blobs", "unfinished"].into_iter().enumerate() {
        let place = agreed_with_a_directory(&format!("inner-git-{n}"));
        let source = place.world.checkout().join("dotfiles/d/.git/lfs/ws");
        let copy = private_copies(&source, &[kind]).remove(0);
        let refused = |args: &[&str], variables: &[(&str, &str)]| {
            let ended = place.ws(args, variables);
            assert_eq!(ended.code, Some(1), "{kind} {args:?}: {ended:?}");
            assert!(names_path(&ended.err, &copy), "{kind} {args:?}: {ended:?}");
        };
        refused(&["edit", "--apply", "~/d"], &[]);
        refused(&["edit", "--apply", "--yes", "~/new"], &[]);
        place.cannot_be_checked();
        refused(&["edit", "--apply", "~/d"], &[("WS_BACKED_UP", "1")]);
        refused(&["apply"], &[("WS_NO_BACKUP", "1")]);
        assert_eq!(place.changes_by_mise(), Vec::<String>::new(), "{kind}");
    }
}

/// Where the checkout is the source of an entry itself, or lies in one, mise copies what git has of it, too: a copy of a
/// private file in there is found, also where the check cannot run.
#[test]
fn what_git_has_of_a_checkout_that_is_a_source_is_looked_at() {
    for is_itself in [true, false] {
        let place = agreed_with_a_directory(&format!("a-source-itself-{is_itself}"));
        let world = &place.world;
        let checkout = world.checkout();
        let copy = private_copies(&checkout.join(".git/ws"), &["blobs"]).remove(0);
        let refused = |args: &[&str], variables: &[(&str, &str)]| {
            let ended = place.ws(args, variables);
            assert_eq!(ended.code, Some(1), "{is_itself} {args:?}: {ended:?}");
            assert!(
                names_path(&ended.err, &copy),
                "{is_itself} {args:?}: {ended:?}"
            );
        };
        // (A word that is the target of none means all of the checkout.)
        refused(&["edit", "--apply", "~/new"], &[]);
        let source = if is_itself {
            &checkout
        } else {
            checkout.parent().unwrap()
        };
        directory_from(&place, source);
        refused(&["edit", "--apply", "~/d"], &[]);
        refused(&["edit", "--apply", "~/new"], &[("WS_BACKED_UP", "1")]);
        place.cannot_be_checked();
        refused(&["edit", "--apply", "~/d"], &[]);
        refused(&["apply"], &[("WS_NO_BACKUP", "1")]);
        assert_eq!(place.changes_by_mise(), Vec::<String>::new());
    }
}

/// A word that is the target of no entry may mean any file in the checkout, also where mise says what it manages: a copy
/// of a private file is found wherever it lies there. One that is a target means that entry and no other.
#[test]
fn a_word_that_mise_does_not_know_means_all_of_the_checkout() {
    let place = agreed_with_a_directory("elsewhere-in-it");
    let copy = private_copies(&place.world.checkout().join("notes"), &["blobs"]).remove(0);
    let ended = place.ws(&["edit", "--apply", "~/new"], &[]);
    assert_eq!(ended.code, Some(1), "{ended:?}");
    assert!(names_path(&ended.err, &copy), "{ended:?}");
    assert_eq!(place.changes_by_mise(), Vec::<String>::new());
    let ended = place.ws(&["edit", "--apply", "~/d"], &[]);
    assert!(ended.ok(), "{ended:?}");
}

/// A directory that is linked in a source is none that mise copies: it stays a link. So it is not gone into, wherever it
/// leads, also back to where it lies.
#[cfg(unix)]
#[test]
fn a_directory_that_is_linked_in_a_source_is_not_gone_into() {
    let place = agreed_with_a_directory("linked-in-it");
    let world = &place.world;
    let (source, outside) = (world.checkout().join("dotfiles/d"), world.root.join("out"));
    private_copies(&outside, &["blobs", "backups"]);
    std::os::unix::fs::symlink(&outside, source.join("elsewhere")).unwrap();
    std::os::unix::fs::symlink("..", source.join("back")).unwrap();
    for target in ["~/d", "~/new"] {
        let ended = place.ws(&["edit", "--apply", target], &[]);
        assert!(ended.ok(), "{target}: {ended:?}");
    }
    // (Of a file that is linked there mise copies what it holds.)
    let copy = private_copies(&world.root.join("more"), &["blobs"]).remove(0);
    let link = source.join(copy.file_name().unwrap());
    std::os::unix::fs::symlink(&copy, &link).unwrap();
    for target in ["~/d", "~/new"] {
        let ended = place.ws(&["edit", "--apply", target], &[]);
        assert_eq!(ended.code, Some(1), "{target}: {ended:?}");
        assert!(names_path(&ended.err, &link), "{target}: {ended:?}");
    }
}

/// The source of an entry is the very copy, a single file: mise itself would deploy it for `ws reconcile`.
#[test]
fn a_reconcile_deploys_no_copy_that_is_an_entry_itself() {
    for (n, variables) in OVERRIDES.into_iter().enumerate() {
        let place = agreed_with_a_directory(&format!("an-entry-{n}"));
        let world = &place.world;
        let copy = private_copies(&world.checkout().join("dotfiles/ws"), &["blobs"]).remove(0);
        let at = world.root.join("fake/status.json");
        let mut said: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&at).unwrap()).unwrap();
        let (config, files) = (world.checkout().join("config.toml"), &mut said["files"]);
        files.as_array_mut().unwrap().push(serde_json::json!({
            "target": "~/.key", "source": copy, "mode": "copy", "state": "differs",
            "origin": {"config": config, "config_root": world.home(), "source": copy},
        }));
        world.write("fake/status.json", &said.to_string());
        world.write("home/.key", "mine\n");
        let args = ["reconcile", "--apply", "~/.key", "--yes"];
        let ended = place.ws(&args, variables);
        assert_eq!(ended.code, Some(1), "{variables:?}: {ended:?}");
        assert!(names_path(&ended.err, &copy), "{variables:?}: {ended:?}");
        assert_eq!(std::fs::read(world.home().join(".key")).unwrap(), b"mine\n");
        assert_eq!(place.changes_by_mise(), Vec::<String>::new());
    }
}

/// A source that is a pipe itself is not read: nobody may ever write to it.
#[cfg(unix)]
#[test]
fn a_source_that_is_a_pipe_is_not_waited_for() {
    use std::os::unix::ffi::OsStrExt;
    let place = agreed_with_a_directory("a-pipe");
    let at = place.world.root.join("outside-pipe");
    let pipe = std::ffi::CString::new(at.as_os_str().as_bytes()).unwrap();
    // SAFETY: `pipe` is a terminated string that outlives the call.
    assert_eq!(unsafe { libc::mkfifo(pipe.as_ptr(), 0o600) }, 0);
    directory_from(&place, &at);
    let ended = place.ws(&["edit", "--apply", "~/d"], &[]);
    assert!(ended.ok(), "{ended:?}");
}

/// `place`, where `~/d` has an edit and its source copies of private files, of which none is here; the copies.
fn to_deploy(case: &str) -> (Place, Vec<PathBuf>) {
    let place = agreed_with_a_directory(case);
    place.world.write("home/d/a", "an edit\n");
    let source = place.world.checkout().join("dotfiles/d/ws");
    let copies = private_copies(&source, &["backups", "blobs", "unfinished"]);
    (place, copies)
}

/// Which files in the home, the checkout apart, have what the private file held.
fn let_out(place: &Place) -> Vec<PathBuf> {
    let all = all_of(&place.world.home());
    let out = all
        .into_keys()
        .filter(|path| !path.starts_with(place.world.checkout()));
    out.filter(|path| std::fs::read(path).is_ok_and(|holds| holds == SECRET.as_bytes()))
        .collect()
}

/// A person has `ws reconcile` apply a directory, or the very copy, says yes to it beforehand or when asked, or picks it
/// in a session: none of that deploys a copy of a private file, nor does a variable. What else is in the directory is
/// applied as before, by itself and with the rest.
#[test]
fn a_reconcile_deploys_no_copy_of_a_private_file() {
    let mut wrong = Vec::new();
    for (n, variables) in OVERRIDES.into_iter().enumerate() {
        let (place, copies) = to_deploy(&format!("by-hand-{n}"));
        let home = place.world.home();
        let source = place.world.checkout().join("dotfiles");
        let live = |copy: &PathBuf| home.join(copy.strip_prefix(&source).unwrap());
        let target = |copy: &PathBuf| {
            let below = live(copy).strip_prefix(&home).unwrap().to_path_buf();
            format!("~/{}", below.to_str().unwrap().replace('\\', "/"))
        };
        let (tty, asked) = (("WS_DEBUG_TTY", "1"), ("WS_NONINTERACTIVE", "0"));
        for copy in &copies {
            let one = target(copy);
            for (args, typed) in [
                (&["reconcile", "--apply", &one, "--yes"][..], ""),
                (&["reconcile", "--apply", &one], "y\n"),
            ] {
                let mut more = variables.to_vec();
                more.extend([tty, asked]);
                let ended = left::start(place.command(args, &more), typed).finish();
                let is_said = names_path(&ended.err, copy);
                if ended.code != Some(1) || !is_said || live(copy).exists() {
                    wrong.push(format!("{args:?} {variables:?}: {ended:?}"));
                }
            }
            let pick = format!("!key:alt-a:{one}");
            let calls = place.world.root.join("fake/fzf.calls");
            let _ = std::fs::rename(&calls, calls.with_extension("before"));
            let ended = place.session(&pick, "y\n\n", variables);
            if !names_path(&ended.err, copy) || live(copy).exists() {
                wrong.push(format!("picked: {one} {variables:?}: {ended:?}"));
            }
        }
        assert_eq!(std::fs::read(home.join("d/a")).unwrap(), b"an edit\n");
        let all = ["reconcile", "--apply", "~/d", "--yes"];
        let ended = place.ws(&all, variables);
        if ended.code != Some(1) || !let_out(&place).is_empty() {
            wrong.push(format!("{all:?} {variables:?}: {ended:?}"));
        }
        assert_eq!(
            std::fs::read(home.join("d/a")).unwrap(),
            b"a\n",
            "{ended:?}"
        );
        place.world.write("home/d/a", "an edit\n");
        let ended = place.ws(&["reconcile", "--apply", "~/d/a", "--yes"], variables);
        assert!(ended.ok(), "{variables:?}: {ended:?}");
        assert_eq!(std::fs::read(home.join("d/a")).unwrap(), b"a\n");
    }
    assert!(wrong.is_empty(), "{} of them: {wrong:#?}", wrong.len());
}

/// A copy that was deployed before, and that the person has deleted here, can still be taken out of the repository:
/// that deploys nothing, and is one way to be rid of it.
#[test]
fn a_copy_that_was_deleted_here_can_be_taken_out_of_the_repository() {
    let place = agreed_with_a_directory("taken-out");
    let source = place.world.checkout().join("dotfiles/d/ws");
    let copy = private_copies(&source, &["blobs"]).remove(0);
    let below = copy
        .strip_prefix(place.world.checkout().join("dotfiles"))
        .unwrap();
    let live = place.world.home().join(below);
    std::fs::create_dir_all(live.parent().unwrap()).unwrap();
    std::fs::write(&live, SECRET).unwrap();
    let ended = place.ws(&["baseline", "record"], &[]);
    assert!(ended.ok(), "{ended:?}");
    std::fs::remove_file(&live).unwrap();
    let one = format!("~/{}", below.to_str().unwrap().replace('\\', "/"));
    let ended = place.ws(&["reconcile", "--record", &one, "--yes"], &[]);
    assert!(ended.ok() && !copy.exists() && !live.exists(), "{ended:?}");
}

/// `ws edit --apply` has mise deploy the whole entry once the editor is closed, and mise runs no hook before that. So
/// what the entry would deploy is looked at first, however it is named and wherever `--apply` stands. An entry that mise
/// does not know yet can have any source in the checkout. Another entry, an edit without `--apply`, help, and the same
/// entry without the copies are as before. Where mise does not say what it manages, it is not started, with or without
/// them.
#[test]
fn an_edit_that_applies_deploys_no_copy_of_a_private_file() {
    let mut wrong = Vec::new();
    for (n, variables) in OVERRIDES.into_iter().enumerate() {
        let (place, copies) = to_deploy(&format!("edit-{n}"));
        let home = place.home();
        let source = place.world.checkout().join("dotfiles/d");
        let absolute = format!("{home}/d");
        let dotted = format!("{home}/./d/");
        for args in [
            &["edit", "--apply", "~/d"][..],
            &["edit", "~/d", "--apply"],
            &["edit", "--apply=true", "~/d"],
            &["edit", "--yes", "--apply", &absolute],
            &["edit", "--apply", &dotted],
            &["edit", "--apply", "d"],
            &["edit", "--apply", "--yes", "--mode", "copy", "~/new"],
            // (One of the words is the target of an entry, and the other one of none.)
            &["edit", "--apply", "~/.rc", "~/new"],
        ] {
            let ended = place.ws(args, variables);
            let is_said = copies.iter().any(|copy| names_path(&ended.err, copy));
            if ended.code != Some(1) || !is_said {
                wrong.push(format!("{args:?} {variables:?}: {ended:?}"));
            }
        }
        if !place.changes_by_mise().is_empty() {
            wrong.push(format!("{variables:?}: {:?}", place.changes_by_mise()));
        }
        let begun = place.changes_by_mise().len();
        let as_before = [
            &["edit", "--apply", "~/.rc"][..],
            &["edit", "--apply", ".rc"],
            &["edit", "~/d"],
            &["edit", "--apply", "--help"],
        ];
        for args in as_before {
            let ended = place.ws(args, variables);
            assert!(ended.ok(), "{args:?} {variables:?}: {ended:?}");
        }
        assert_eq!(place.changes_by_mise().len(), begun + as_before.len());
        let status = place.world.root.join("fake/status.json");
        std::fs::rename(&status, status.with_extension("before")).unwrap();
        place.world.write("fake/status.json", "{");
        let ended = place.ws(&["edit", "--apply", "~/.rc"], variables);
        if ended.code != Some(1) {
            wrong.push(format!("mise names nothing, {variables:?}: {ended:?}"));
        }
        std::fs::rename(source.join("ws"), place.world.root.join("private")).unwrap();
        for code in [1, 0] {
            let ended = place.ws(&["edit", "--apply", "~/d"], variables);
            if ended.code != Some(code) {
                wrong.push(format!("without the copies, {variables:?}: {ended:?}"));
            }
            let _ = std::fs::rename(status.with_extension("before"), &status);
        }
    }
    assert!(wrong.is_empty(), "{} of them: {wrong:#?}", wrong.len());
}

/// mise makes text of the home that it is given. Of a path that is no UTF-8 that is another directory, which can have a
/// checkout of its own: its configuration would say which restic is run, with which repository and credentials. So
/// neither is started by these commands. (The palette still asks mise for its tasks there.) One that is valid is as
/// before, whatever letters it has.
#[cfg(target_os = "linux")]
#[test]
fn neither_mise_nor_restic_is_started_for_another_home() {
    use std::os::unix::ffi::OsStringExt;
    let mut wrong = Vec::new();
    for (n, args) in [
        &["backup", "snapshots"][..],
        &["backup", "check"],
        &["backup", "run"],
        &["backup", "restore", "latest", "--target", "restored"],
        &["edit", "~/.rc"],
        &["status"],
        &["update"],
        &["apply"],
        &["reconcile", "--list"],
        &["baseline", "snapshot"],
        &["complete", "edit", "~/"],
        &["health", "--report"],
    ]
    .into_iter()
    .enumerate()
    {
        for (is_text, name) in [
            (true, OsString::from("h\u{f6}m\u{e9} \u{5bb6}")),
            (false, OsString::from_vec(b"h\xffme".to_vec())),
        ] {
            let place = agreed(&format!("whose-{n}-{is_text}"));
            let world = &place.world;
            world.stand_in("restic");
            let restic = world.root.join("bin/restic");
            world.write("fake/restic-path", &format!("{}\n", restic.display()));
            let rules = world.root.join("fake/mise.rules");
            let rules = std::fs::read_to_string(rules).unwrap();
            let which = "which --tool restic restic\trestic-path\t0\n";
            world.write("fake/mise.rules", &format!("{which}{rules}"));
            world.write("fake/mise.exec-env", "\n");
            let repository = world.root.join("repository");
            let (repository, kept) = (repository.display(), world.root.join("cfg"));
            let config = format!(
                "repository = '{repository}'\npaths = ['{}']\n",
                kept.display()
            );
            world.write("cfg/backup.toml", &config);
            let home = world.root.join(&name);
            if is_text {
                moved_home(&place, name.to_str().unwrap());
            } else {
                std::fs::rename(world.home(), &home).unwrap();
            }
            let calls = world.root.join("fake/mise.calls");
            std::fs::rename(&calls, calls.with_extension("before")).unwrap();
            let ended = left::start(at_home(&place, &home, args), "").finish();
            let is_restic = place.was_started("restic");
            // (The stand-in for mise takes no such words: started, it panics.)
            let is_begun = place.was_started("mise") || is_restic || ended.err.contains("panicked");
            let is_backup = args[0] == "backup";
            if is_begun != is_text
                || is_restic != (is_backup && is_text)
                || is_backup && ended.ok() != is_text
            {
                wrong.push(format!("{args:?}, {name:?}: {ended:?}"));
            }
        }
    }
    assert!(wrong.is_empty(), "{} of them: {wrong:#?}", wrong.len());
}
