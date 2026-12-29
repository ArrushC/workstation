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
    let writer = left::start(place.command(&["baseline", "record"], &late), "");
    while place.index().exists() {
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
    place
        .world
        .write("fake/mise.rules", "dot status --json\tstatus.json\t1\n");
    let ended = place.ws(&["apply"], &no_backup);
    assert!(ended.ok(), "as a rule it goes ahead: {ended:?}");
    assert_eq!(place.changes_by_mise().len(), 1);
    let left = place.interrupt();
    for more in OVERRIDES {
        let ended = place.ws(&["apply"], more);
        assert_eq!(ended.code, Some(1), "{more:?}: {ended:?}");
        says_interrupted(&ended, &left);
        assert_eq!(place.changes_by_mise().len(), 1, "{more:?}: it was applied");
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
}

/// Beside a damaged index each variable does what it did: one passes the hook by without a word, and
/// the other lets the apply go ahead after a backup.
#[test]
fn beside_a_damaged_index_the_two_variables_are_as_before() {
    let place = edited("damaged");
    std::fs::write(place.index(), b"{").unwrap();
    for more in [OVERRIDES[1], OVERRIDES[3]] {
        let ended = place.ws(&["baseline", "snapshot"], more);
        let said = (ended.code, ended.out.as_str(), ended.err.as_str());
        assert_eq!(said, (Some(0), "", ""), "{more:?}");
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
    let left = left_for(&place.world.home(), ".both");
    assert_eq!(left.len(), 1, "the merged file is lost: {ended:?}");
    assert_eq!(std::fs::read(&left[0]).unwrap(), b"A\nb\nc\nd\nE\n");
    assert!(ended.err.contains("it is not there now"), "{ended:?}");
    assert!(
        ended.err.contains(&left[0].display().to_string()),
        "{ended:?}"
    );
    assert!(ended.out.contains("restore:"), "{ended:?}");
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
        let left = [&one, &two];
        let keys = [".one", ".two-of-them"];

        let ended = place.ws(&["baseline", "status"], &[]);
        let lines = left.map(|file| the_command(&ended.err, file).expect("a command for each"));
        let recovered = recover(shell, &lines[first], &place.world.root);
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
        let recovered = recover(shell, &lines[second], &place.world.root);
        assert!(recovered.ok(), "{recovered:?}");
        let store = Store::open_waiting(&place.dotfiles(), &place.home(), WAIT);
        assert_eq!(
            store.content(keys[second]).as_deref(),
            Some(contents[second])
        );
        assert_eq!(left_for(&place.dotfiles(), INDEX), Vec::<PathBuf>::new());
    }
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
    }
}

/// After the recovery everything that was refused works again, and every record is there.
#[test]
fn after_the_recovery_all_goes_on() {
    let place = edited("recovered");
    let left = place.interrupt();
    let ended = place.ws(&["baseline", "status"], &[]);
    assert!(ended.err.contains("whole, 5 entries"), "{ended:?}");
    let line = the_command(&ended.err, &left).expect("a command to put it back");
    assert!(recover(&shells()[0], &line, &place.world.root).ok());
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

/// A recovery of the index that stopped before the old name was taken away is said too, and the
/// hook then stops nothing: the index is whole and at its place.
#[cfg(unix)]
#[test]
fn half_a_recovery_of_the_index_is_said() {
    let place = agreed("half");
    let left = place.interrupt();
    std::fs::hard_link(&left, place.index()).unwrap();
    let ended = place.ws(&["baseline", "status"], &[]);
    assert_eq!(ended.code, Some(0), "{ended:?}");
    assert!(ended.out.contains("5 file(s) recorded"), "{ended:?}");
    assert!(
        ended.err.contains("second name"),
        "it is not said: {ended:?}"
    );
    assert!(ended.err.contains(&left.display().to_string()), "{ended:?}");
    assert_eq!(place.ws(&["baseline", "snapshot"], &[]).code, Some(0));
}
