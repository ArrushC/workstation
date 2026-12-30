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
        #[cfg(windows)]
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
/// named by a variable: an interrupted index stops a change all the same. A whole one, and none yet, stop nothing.
#[test]
fn an_interrupted_index_stops_a_change_where_no_home_is_known() {
    let hook = ["baseline", "snapshot"];
    let mut wrong = Vec::new();
    for (index, code) in [("interrupted", 3), ("whole", 0), ("none yet", 0)] {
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
                if ended.code != Some(code) {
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
