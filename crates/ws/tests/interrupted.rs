//! The workspace registry when its replacement was interrupted (0.3.1; the plan of the registry
//! correction): E0 to E6 of the investigation, each also with a process that was killed (E4k to
//! E6k), what else can lie beside a registry that is not there, and the recovery that the message
//! gives, run as it is given.
//!
//! **How a replacement is interrupted.** `WS_DEBUG_REPLACE=<how>:workspaces.json`, which only a
//! debug build reads. `refused`: the replacement fails and the old registry stays. `gone`: it fails
//! and the old name is gone. `killed`: so, and the process is ended right there. `late`: the name is
//! gone for 400 ms, and then the replacement succeeds.
//!
//! **Isolation.** Each `ws` is started in a world closed off from the machine (`only-world-path`,
//! and `World::refuse_unless_isolated` asked of what it really gets). The shell that runs a recovery
//! gets nothing of this machine's environment (`support/left.rs`).

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::Duration;

#[path = "support/left.rs"]
mod left;
#[path = "support/worlds.rs"]
mod worlds;

use left::{
    Ended, all_of, left_for, link, link_to_directory, recover, shells, the_command, what_is,
};
use worlds::World;
use ws::workspace::json::{self, Json};
use ws::workspace::registry;

const REGISTRY: &str = "workspaces.json";
const PROJECTS: [&str; 5] = ["alpha", "beta", "gamma", "delta", "epsilon"];
/// A state directory whose name has everything in it that a shell takes for something else.
const ODD: &str = if cfg!(windows) {
    "st ate 'q' \u{2019}s $(x) & [a]; `b %c%"
} else {
    "st ate 'q' \u{2019}s \"d\" $(x) & [a]* ; `b` \\n !! #"
};
/// Longer than what waits for nothing takes, and shorter than the lock is waited for.
const A_READERS_WAIT: Duration = Duration::from_millis(1500);
/// The two ways in which the old name is lost.
const LOST: [&str; 2] = ["gone", "killed"];

// --- a world with a registry ------------------------------------------------------------------

struct Place {
    world: World,
    state: PathBuf,
    /// What a `ws` that looked for a Python would start: it is never started.
    trap: PathBuf,
}

fn place(case: &str) -> Place {
    let world = World::build("left", case, &|world: &World| {
        world.write("only-world-path", "");
        world.write("no-ws-out", "");
        for name in PROJECTS {
            world.project(&format!("home/projects/{name}"));
        }
        // (`ws resume` asks it whether a project has changes: none.)
        world.stand_in("git");
    });
    let state = world.root.join(ODD);
    std::fs::create_dir(&state).unwrap();
    let trap = world.stand_in("python-trap");
    Place { world, state, trap }
}

impl Place {
    fn registry(&self) -> PathBuf {
        self.state.join(REGISTRY)
    }

    fn project(&self, name: &str) -> String {
        let dir = self.world.root.join("home").join("projects").join(name);
        dir.to_str().unwrap().to_string()
    }

    fn command(
        &self,
        program: &Path,
        args: &[&str],
        more: &[(&str, &str)],
    ) -> std::process::Command {
        let words: Vec<OsString> = args.iter().map(OsString::from).collect();
        let mut command = self
            .world
            .released_command(program, &self.trap, "zsh", &words);
        command.env("WS_STATE_DIR", &self.state);
        for (name, value) in more {
            command.env(name, value);
        }
        self.world.refuse_unless_isolated(&command);
        command
    }

    fn start(&self, args: &[&str], more: &[(&str, &str)]) -> left::Running {
        left::start(self.command(Path::new(worlds::WS), args, more), "")
    }

    fn ws(&self, args: &[&str], more: &[(&str, &str)]) -> Ended {
        self.start(args, more).finish()
    }

    /// `ws open --cd -- <project>`, which records it and hands back a `cd`.
    fn open(&self, name: &str, more: &[(&str, &str)]) -> Ended {
        self.ws(&["open", "--cd", "--", &self.project(name)], more)
    }

    /// The directories that the registry at `file` has entries for, by the project's name, sorted.
    fn entries(&self, file: &Path) -> Vec<String> {
        let text = std::fs::read_to_string(file).unwrap_or_else(|error| panic!("{error}"));
        let doc: serde_json::Value = serde_json::from_str(&text).expect("a whole registry");
        let mut names: Vec<String> = doc["workspaces"]
            .as_object()
            .unwrap()
            .values()
            .map(|entry| {
                let path = PathBuf::from(entry["path"].as_str().unwrap());
                path.file_name().unwrap().to_str().unwrap().to_string()
            })
            .collect();
        names.sort();
        names
    }

    /// Alpha, beta and gamma opened, and then delta with a replacement that fails as `how` says.
    fn interrupted(&self, how: &str) -> Ended {
        for name in ["alpha", "beta", "gamma"] {
            let ended = self.open(name, &[]);
            assert!(ended.ok(), "{ended:?}");
        }
        let ended = self.open(
            "delta",
            &[("WS_DEBUG_REPLACE", &format!("{how}:{REGISTRY}"))],
        );
        assert!(!ended.ok(), "{how}: {ended:?}");
        assert!(
            !ended.out.contains("cd "),
            "{how}: a project was opened: {ended:?}"
        );
        ended
    }

    /// A whole registry with these projects, as a file that was to be the registry.
    fn candidate(&self, end: &str, names: &[&str]) -> PathBuf {
        let path = self.state.join(format!(".{REGISTRY}.ws-tmp-{end}"));
        std::fs::write(&path, self.document(names)).unwrap();
        path
    }

    fn document(&self, names: &[&str]) -> String {
        let entry = |name: &&str| {
            let path = self.project(name);
            let session = ws::workspace::identity::session_name(Path::new(&path), name.as_ref());
            let members = [
                ("path", path),
                ("opened", "2026-01-01T00:00:00+00:00".to_string()),
            ];
            let members = members.map(|(name, value)| (name.to_string(), Json::String(value)));
            (session.unwrap(), Json::Object(members.into()))
        };
        json::write(&Json::Object(vec![
            ("version".to_string(), Json::Number("1".to_string())),
            (
                "workspaces".to_string(),
                Json::Object(names.iter().map(entry).collect()),
            ),
        ]))
        .unwrap()
    }
}

/// Each case in a thread of its own (a reader waits a second and a half in each); every one is
/// done before the test fails.
fn each<T: Sync>(cases: &[T], name: fn(&T) -> String, held: impl Fn(&T) + Sync) {
    let wrong: Vec<String> = std::thread::scope(|scope| {
        let all: Vec<_> = cases
            .iter()
            .map(|case| (name(case), scope.spawn(|| held(case))))
            .collect();
        all.into_iter()
            .filter_map(|(name, thread)| thread.join().is_err().then_some(name))
            .collect()
    });
    assert!(wrong.is_empty(), "these do not hold: {wrong:?}");
}

/// The message calls the registry missing, and says what lies there.
fn says_interrupted(ended: &Ended, file: &Path) {
    let said = &ended.err;
    assert!(said.contains("of the workspace registry"), "{ended:?}");
    assert!(said.contains(&file.display().to_string()), "{ended:?}");
}

// --- E0 to E6 ---------------------------------------------------------------------------------

#[test]
fn e0_nothing_fails() {
    let place = place("e0");
    for name in ["alpha", "beta", "gamma"] {
        let ended = place.open(name, &[]);
        assert!(ended.ok() && ended.out.contains("cd "), "{ended:?}");
        assert_eq!(ended.err, "");
    }
    assert_eq!(place.entries(&place.registry()), ["alpha", "beta", "gamma"]);
    assert_eq!(left_for(&place.state, REGISTRY), Vec::<PathBuf>::new());
}

/// E2: every attempt fails, and the old registry is still there. (E1, some attempts that fail and
/// then one that succeeds, is Windows' alone: elsewhere there is one attempt. `replacement.rs`
/// makes both with a file that another program really holds.)
#[test]
fn e2_every_attempt_fails_and_the_old_one_stays() {
    let place = place("e2");
    assert!(place.open("alpha", &[]).ok());
    let before = what_is(&place.registry());
    let ended = place.open("beta", &[("WS_DEBUG_REPLACE", "refused:workspaces.json")]);
    assert_eq!(ended.code, Some(1), "{ended:?}");
    assert!(ended.err.contains("Nothing was opened"), "{ended:?}");
    assert!(!ended.err.contains("kept:"), "{ended:?}");
    assert_eq!(what_is(&place.registry()), before);
    assert_eq!(left_for(&place.state, REGISTRY), Vec::<PathBuf>::new());
}

/// A writer whose replacement leaves the name gone for a moment, and what `ws resume --json` said in
/// that moment.
fn while_it_is_gone(case: &str) -> (Place, Ended, Ended) {
    let place = place(case);
    for name in ["alpha", "beta"] {
        assert!(place.open(name, &[]).ok());
    }
    let project = place.project("gamma");
    let mut writer = place.start(
        &["open", "--cd", "--", &project],
        &[("WS_DEBUG_REPLACE", "late:workspaces.json")],
    );
    while place.registry().exists() && matches!(writer.child.try_wait(), Ok(None)) {
        std::thread::sleep(Duration::from_micros(200));
    }
    let reader = place.ws(&["resume", "--json"], &[]);
    (place, writer.finish(), reader)
}

/// E3: the writer ends well.
#[test]
fn e3_the_name_is_gone_for_a_moment() {
    let (place, writer, _) = while_it_is_gone("e3");
    assert!(writer.ok() && writer.err.is_empty(), "{writer:?}");
    assert_eq!(place.entries(&place.registry()), ["alpha", "beta", "gamma"]);
    assert_eq!(left_for(&place.state, REGISTRY), Vec::<PathBuf>::new());
}

/// Criterion 9: a reader in that moment shows everything, and says nothing.
#[test]
fn a_reader_while_the_name_is_gone_for_a_moment() {
    let (_place, _, reader) = while_it_is_gone("e3-reader");
    assert_eq!(
        (reader.code, reader.err.as_str()),
        (Some(0), ""),
        "{reader:?}"
    );
    let rows: serde_json::Value = serde_json::from_str(&reader.out).unwrap();
    let is_dated =
        |row: &&serde_json::Value| row["opened"].as_str().is_some_and(|at| !at.is_empty());
    let recorded = rows.as_array().unwrap().iter().filter(is_dated).count();
    assert!(recorded >= 2, "entries are missing from the list: {rows}");
}

#[test]
fn e4_every_attempt_fails_and_the_old_name_is_gone() {
    each(
        &LOST,
        |how| how.to_string(),
        |how| {
            let place = place(&format!("e4-{how}"));
            let ended = place.interrupted(how);
            assert!(!place.registry().exists());
            let left = left_for(&place.state, REGISTRY);
            assert_eq!(left.len(), 1, "no whole registry is left: {ended:?}");
            assert_eq!(place.entries(&left[0]), ["alpha", "beta", "delta", "gamma"]);
            if *how == "gone" {
                assert_eq!(ended.code, Some(1), "{ended:?}");
                let kept = format!("what was to replace it is kept: {}", left[0].display());
                assert!(ended.err.contains(&kept), "{ended:?}");
                assert!(ended.err.contains("Nothing was opened"), "{ended:?}");
            }
        },
    );
}

/// E5: the next open refuses; the command in its message puts the kept registry back; then the
/// next one succeeds, and every entry is there.
#[test]
fn e5_the_next_open_refuses_and_the_recovery_works() {
    each(
        &LOST,
        |how| how.to_string(),
        |how| {
            let place = place(&format!("e5-{how}"));
            place.interrupted(how);
            let before = all_of(&place.state);
            let ended = place.open("epsilon", &[]);
            assert_eq!(ended.code, Some(1), "it began a new registry: {ended:?}");
            assert!(!ended.out.contains("cd "), "{ended:?}");
            assert!(ended.err.contains("nothing was opened"), "{ended:?}");
            assert_eq!(all_of(&place.state), before, "something was changed");
            let kept = &left_for(&place.state, REGISTRY)[0];
            says_interrupted(&ended, kept);
            assert!(ended.err.contains("whole, 4 entries"), "{ended:?}");

            let line = the_command(&ended.err, kept).expect("a command to put it back");
            let before = what_is(kept);
            let recovered = recover(&shells()[0], &line, &place.world.root, &place.state);
            assert!(recovered.ok(), "{line}: {recovered:?}");
            assert_eq!(what_is(kept), before, "what was kept is not as it was");
            let ended = place.open("epsilon", &[]);
            assert!(ended.ok() && ended.err.is_empty(), "{ended:?}");
            let all = ["alpha", "beta", "delta", "epsilon", "gamma"];
            assert_eq!(place.entries(&place.registry()), all);
            assert_eq!(
                &left_for(&place.state, REGISTRY)[..],
                std::slice::from_ref(kept)
            );
        },
    );
}

/// E6: a list says that it is incomplete, why, and the file. For a person it ends with 0; as JSON,
/// with 1 and the rows that there are. Nothing is changed by it.
#[test]
fn e6_lists_say_that_they_are_incomplete() {
    each(
        &LOST,
        |how| how.to_string(),
        |how| {
            let place = place(&format!("e6-{how}"));
            place.interrupted(how);
            let before = all_of(&place.state);
            let lists: [(&[&str], i32); 6] = [
                (&["resume"], 0),
                (&["resume", "--list"], 0),
                (&["open"], 0),
                (&["open", "--list"], 0),
                (&["open", "--names"], 0),
                (&["resume", "--json"], 1),
            ];
            each(
                &lists,
                |(args, _)| args.join(" "),
                |(args, code)| {
                    let ended = place.ws(args, &[]);
                    assert_eq!(ended.code, Some(*code), "{ended:?}");
                    assert!(ended.err.contains("incomplete"), "{ended:?}");
                    // (The lock is free: no writer is at it, and none is waited for.)
                    assert!(ended.took < A_READERS_WAIT, "{ended:?}");
                    says_interrupted(&ended, &place.registry());
                    for kept in left_for(&place.state, REGISTRY) {
                        says_interrupted(&ended, &kept);
                    }
                    if args.contains(&"--json") {
                        let rows: serde_json::Value = serde_json::from_str(&ended.out).unwrap();
                        assert!(rows.is_array(), "{ended:?}");
                    } else {
                        assert!(
                            ended.out.contains("alpha"),
                            "the list is not shown: {ended:?}"
                        );
                    }
                },
            );
            assert_eq!(all_of(&place.state), before, "a list changed something");
        },
    );
}

/// Completion is asked at every key: it says nothing and waits for nothing.
#[test]
fn completion_is_silent_and_does_not_wait() {
    let place = place("complete");
    place.interrupted("killed");
    for words in [["complete", "open", ""], ["complete", "resume", ""]] {
        let ended = place.ws(&words, &[]);
        assert_eq!((ended.code, ended.err.as_str()), (Some(0), ""), "{ended:?}");
        assert!(ended.took < A_READERS_WAIT, "{ended:?}");
    }
}

/// Every command that would record something refuses, and so does an open or a resume that would
/// begin with a picker: before the picker.
#[test]
fn what_would_change_the_registry_refuses() {
    let place = place("refuse");
    place.interrupted("killed");
    place.world.person(&["alpha"], "");
    let before = all_of(&place.state);
    let alpha = place.project("alpha");
    let cases: [(&[&str], bool); 6] = [
        (&["open", "--cd", "--", &alpha], false),
        (&["open", "--", &alpha], false),
        (&["resume", "--cd", "--", &alpha], false),
        (&["resume", "--note", "a note", "--", &alpha], false),
        (&["open", "--cd"], true),
        (&["resume", "--cd"], true),
    ];
    each(
        &cases,
        |(args, _)| args.join(" "),
        |(args, at_a_terminal)| {
            let person: &[(&str, &str)] = if *at_a_terminal {
                &[]
            } else {
                &[("WS_NONINTERACTIVE", "1"), ("WS_DEBUG_TTY", "0")]
            };
            let ended = place.ws(args, person);
            assert_eq!(ended.code, Some(1), "{ended:?}");
            assert!(!ended.out.contains("cd "), "{ended:?}");
            let said = ended.err.to_lowercase();
            assert!(said.contains("nothing was"), "{ended:?}");
            for kept in left_for(&place.state, REGISTRY) {
                says_interrupted(&ended, &kept);
            }
        },
    );
    assert_eq!(all_of(&place.state), before, "something was recorded");
    let picker = place.world.root.join("fake").join("fzf.calls");
    assert!(!picker.exists(), "a picker was started");
}

// --- what is not an interrupted replacement ----------------------------------------------------

/// Criteria 1 and 2: a new host, and a leftover beside a registry that is there. Nothing is said,
/// nothing is waited for, and the leftover is not touched.
#[test]
fn a_new_host_and_a_leftover_beside_a_registry_are_as_before() {
    let place = place("quiet");
    let quiet = |args: &[&str]| {
        let ended = place.ws(args, &[]);
        assert_eq!(
            (ended.code, ended.err.as_str()),
            (Some(0), ""),
            "{args:?}: {ended:?}"
        );
        assert!(ended.took < A_READERS_WAIT, "{args:?}: {ended:?}");
    };
    let lists: [&[&str]; 4] = [
        &["resume", "--list"],
        &["resume", "--json"],
        &["open", "--list"],
        &["open", "--names"],
    ];
    lists.iter().for_each(|args| quiet(args));
    assert!(place.open("alpha", &[]).ok());
    let leftover = place.candidate("77", &["gamma"]);
    let before = what_is(&leftover);
    lists.iter().for_each(|args| quiet(args));
    let ended = place.open("beta", &[]);
    assert_eq!((ended.code, ended.err.as_str()), (Some(0), ""), "{ended:?}");
    assert_eq!(place.entries(&place.registry()), ["alpha", "beta"]);
    assert_eq!(what_is(&leftover), before);
}

/// A name that only looks like one of ours is not one: the first open goes on.
#[test]
fn a_file_with_another_name_is_not_taken_for_one() {
    let place = place("others");
    for name in [
        ".workspaces.json.ws-tmp-",
        ".workspaces.json.ws-tmp-notes",
        ".workspaces.json.ws-tmp-12-short",
        ".workspaces.json.swp",
        "workspaces.json.ws-tmp-12",
        ".other.json.ws-tmp-12",
    ] {
        std::fs::write(place.state.join(name), place.document(&["gamma"])).unwrap();
    }
    let ended = place.open("alpha", &[]);
    assert_eq!((ended.code, ended.err.as_str()), (Some(0), ""), "{ended:?}");
    assert_eq!(place.entries(&place.registry()), ["alpha"]);
}

// --- criterion 3: files that nobody vouches for --------------------------------------------------

const MARK: &str = "marker-that-is-never-shown";

/// What can lie under such a name, how it is made there, and what is said of it.
type Untrusted = (&'static str, fn(&Place, &Path) -> bool, &'static str);

const UNTRUSTED: &[Untrusted] = &[
    (
        "damaged",
        |place, at| {
            let text = place.document(&["alpha"]).replacen("\"path\"", MARK, 1);
            std::fs::write(at, text).is_ok()
        },
        "not usable",
    ),
    (
        "empty",
        |_, at| std::fs::write(at, b"").is_ok(),
        "not usable",
    ),
    (
        "not text",
        |_, at| std::fs::write(at, b"\xff\xfe\x00").is_ok(),
        "not usable",
    ),
    (
        "a link to a whole one",
        |place, at| {
            let real = place.world.root.join("elsewhere.json");
            std::fs::write(&real, place.document(&["alpha"])).unwrap();
            link(at, &real)
        },
        "not usable",
    ),
    (
        "a link to nothing",
        |place, at| link(at, &place.world.root.join("nowhere")),
        "not usable",
    ),
    (
        "a junction or a link to a directory",
        |place, at| {
            link_to_directory(at, &place.world.root.join("home"));
            true
        },
        "not usable",
    ),
    (
        "a directory",
        |_, at| std::fs::create_dir(at).is_ok(),
        "not usable",
    ),
    (
        "over the limit",
        |place, at| {
            let text = place.document(&["alpha"]) + &" ".repeat(1 << 20);
            std::fs::write(at, text).is_ok()
        },
        "it has more than 1048576 bytes",
    ),
    #[cfg(unix)]
    (
        "a pipe that nobody writes to",
        |_, at| {
            use std::os::unix::ffi::OsStrExt;
            let name = std::ffi::CString::new(at.as_os_str().as_bytes()).unwrap();
            // SAFETY: a NUL-terminated path.
            unsafe { libc::mkfifo(name.as_ptr(), 0o600) == 0 }
        },
        "not usable",
    ),
    #[cfg(unix)]
    (
        "not readable",
        |place, at| {
            use std::os::unix::fs::PermissionsExt;
            std::fs::write(at, place.document(&["alpha"])).unwrap();
            std::fs::set_permissions(at, std::fs::Permissions::from_mode(0o000)).unwrap();
            !left::reads_anything(&place.world.root)
        },
        "not usable",
    ),
];

#[test]
fn a_file_that_nobody_vouches_for_is_named_and_not_used() {
    each(
        UNTRUSTED,
        |(name, _, _)| name.to_string(),
        |(name, make, says)| {
            let place = place(&name.replace(' ', "-"));
            let at = place.state.join(".workspaces.json.ws-tmp-77");
            if !make(&place, &at) {
                println!("not shown here: {name}");
                return;
            }
            let before = (what_is(&at), all_of(&place.world.root.join("home")));
            let ended = place.open("beta", &[]);
            assert_eq!(ended.code, Some(1), "{ended:?}");
            assert!(
                ended.took < A_READERS_WAIT * 10,
                "it waited for it: {ended:?}"
            );
            says_interrupted(&ended, &at);
            assert!(ended.err.contains(says), "{ended:?}");
            assert_eq!(
                the_command(&ended.err, &at),
                None,
                "a command for it: {ended:?}"
            );
            assert!(!ended.err.contains(MARK), "its content is shown: {ended:?}");
            // (Nor is it put back for a person who worked its digest out.)
            if at.is_file()
                && let Ok(bytes) = std::fs::read(&at)
            {
                let digest = ws::core::fs::digest(&bytes);
                let ended = place.ws(&["baseline", "put-back", &digest], &[]);
                assert_eq!(ended.code, Some(1), "{ended:?}");
                assert!(ended.err.contains("nothing was put back"), "{ended:?}");
                assert!(!ended.err.contains(MARK), "its content is shown: {ended:?}");
            }
            assert!(
                !place.registry().exists(),
                "it was put back, or one was begun"
            );
            let after = (what_is(&at), all_of(&place.world.root.join("home")));
            assert_eq!(after, before);
        },
    );
}

/// More of them than are looked at: that is said, and nothing is chosen.
#[test]
fn more_than_are_looked_at_are_counted() {
    let place = place("many");
    for n in 1000..1040 {
        place.candidate(&n.to_string(), &["alpha"]);
    }
    let ended = place.open("beta", &[]);
    assert_eq!(ended.code, Some(1), "{ended:?}");
    assert_eq!(
        ended.err.matches("whole, 1 entries").count(),
        32,
        "{ended:?}"
    );
    assert!(ended.err.contains("and 8 more"), "{ended:?}");
    assert_eq!(left_for(&place.state, REGISTRY).len(), 40);
}

/// A directory that cannot be listed may hold one: a writer does not take that for "none".
#[cfg(unix)]
#[test]
fn a_directory_that_cannot_be_listed_is_not_an_empty_one() {
    use std::os::unix::fs::PermissionsExt;
    let place = place("closed");
    if left::reads_anything(&place.world.root) {
        return;
    }
    place.candidate("77", &["alpha"]);
    let mode = |mode| std::fs::set_permissions(&place.state, std::fs::Permissions::from_mode(mode));
    mode(0o300).unwrap();
    let (open, list) = (
        place.open("beta", &[]),
        place.ws(&["resume", "--list"], &[]),
    );
    mode(0o700).unwrap();
    assert_eq!(open.code, Some(1), "it began a new registry: {open:?}");
    assert!(open.err.contains("cannot be told"), "{open:?}");
    assert_eq!(list.code, Some(0), "{list:?}");
    assert!(list.err.contains("incomplete"), "{list:?}");
    assert!(!place.registry().exists());
}

/// Beside a registry that is there it does not matter what else such a directory holds: the lists are
/// whole, and nothing is said.
#[cfg(unix)]
#[test]
fn a_directory_that_cannot_be_listed_is_no_matter_beside_a_registry() {
    use std::os::unix::fs::PermissionsExt;
    let place = place("closed-whole");
    if left::reads_anything(&place.world.root) {
        return;
    }
    assert!(place.open("alpha", &[]).ok());
    let mode = |mode| std::fs::set_permissions(&place.state, std::fs::Permissions::from_mode(mode));
    mode(0o300).unwrap();
    let list = place.ws(&["resume", "--list"], &[]);
    mode(0o700).unwrap();
    assert_eq!((list.code, list.err.as_str()), (Some(0), ""), "{list:?}");
}

/// Listed, and gone when it is opened (a clean-up that was itself interrupted): Windows keeps the
/// name of a file that was removed until the last handle to it is closed.
#[cfg(windows)]
#[test]
fn one_that_is_being_removed_is_no_absence() {
    let place = place("removed");
    let at = place.candidate("77", &["alpha"]);
    let held = left::being_removed(&at);
    let ended = place.open("beta", &[]);
    drop(held);
    assert_eq!(ended.code, Some(1), "it began a new registry: {ended:?}");
    says_interrupted(&ended, &at);
    assert!(ended.err.contains("not usable"), "{ended:?}");
    assert!(!place.registry().exists());
}

// --- criterion 8: the recovery, by the command in the message ------------------------------------

/// Several: each is named with a command of its own, none is chosen, and each choice works. An
/// older one's name and a newer one's are there together, and one has the id of a living process.
#[test]
fn of_several_the_person_chooses() {
    let choices: [usize; 3] = [0, 1, 2];
    each(&choices, usize::to_string, |choice| {
        let place = place(&format!("several-{choice}"));
        let alive = std::process::id().to_string();
        let contents: [&[&str]; 3] = [&["alpha"], &["alpha", "beta"], &["gamma"]];
        let left = [
            place.candidate("77", contents[0]),
            place.candidate(&alive, contents[1]),
            place.candidate("78-0123456789abcdef", contents[2]),
        ];
        let ended = place.open("epsilon", &[]);
        assert_eq!(ended.code, Some(1), "{ended:?}");
        let lines = left
            .each_ref()
            .map(|file| the_command(&ended.err, file).unwrap());
        let before: Vec<String> = left.iter().map(|file| what_is(file)).collect();
        let recovered = recover(
            &shells()[0],
            &lines[*choice],
            &place.world.root,
            &place.state,
        );
        assert!(recovered.ok(), "{recovered:?}");
        // All of them are as they were, and mean nothing beside a registry that is there.
        for (file, before) in left.iter().zip(&before) {
            assert_eq!(&what_is(file), before);
        }
        let ended = place.open("epsilon", &[]);
        assert!(ended.ok() && ended.err.is_empty(), "{ended:?}");
        let mut names = contents[*choice].to_vec();
        names.push("epsilon");
        names.sort();
        assert_eq!(place.entries(&place.registry()), names);
        // And another choice, made after all, does not write over it.
        let second = recover(
            &shells()[0],
            &lines[(choice + 1) % 3],
            &place.world.root,
            &place.state,
        );
        assert!(!second.ok(), "{second:?}");
        assert_eq!(place.entries(&place.registry()), names);
    });
}

/// What the destination, or the file itself, can have become since the message was printed; and
/// whether the command puts the registry back.
type Since = (&'static str, fn(&Path, &Path) -> bool, bool);

const SINCE: &[Since] = &[
    ("nothing", |_, _| true, true),
    (
        "a file at the destination",
        |_, to| std::fs::write(to, b"mine").is_ok(),
        false,
    ),
    (
        "the same content at the destination",
        |from, to| std::fs::copy(from, to).is_ok(),
        false,
    ),
    (
        "a directory there",
        |_, to| std::fs::create_dir(to).is_ok(),
        false,
    ),
    (
        "a link to a file there",
        |_, to| {
            let other = to.with_file_name("other");
            std::fs::write(&other, b"mine").unwrap();
            link(to, &other)
        },
        false,
    ),
    (
        "a link to the kept file there",
        |from, to| link(to, from),
        false,
    ),
    (
        "a dangling link there",
        |_, to| link(to, &to.with_file_name("nowhere")),
        false,
    ),
    (
        "a junction or a link to a directory there",
        |_, to| {
            let other = to.with_file_name("a directory");
            std::fs::create_dir(&other).unwrap();
            link_to_directory(to, &other);
            true
        },
        false,
    ),
    (
        "the kept file has other bytes",
        |from, _| std::fs::write(from, b"{}").is_ok(),
        false,
    ),
    (
        "another file has its name",
        |from, _| {
            let other = from.with_file_name("other");
            std::fs::write(&other, b"{\"version\": 1, \"workspaces\": {}}").unwrap();
            std::fs::rename(&other, from).is_ok()
        },
        false,
    ),
    (
        "the kept file is gone",
        |from, _| std::fs::remove_file(from).is_ok(),
        false,
    ),
    (
        "its name is a link to a copy",
        |from, _| {
            let copy = from.with_file_name("copy");
            std::fs::rename(from, &copy).unwrap();
            link(from, &copy)
        },
        false,
    ),
    (
        "its name is a directory",
        |from, _| {
            std::fs::remove_file(from).unwrap();
            std::fs::create_dir(from).is_ok()
        },
        false,
    ),
    (
        "its name is a junction or a link to a directory",
        |from, _| {
            let other = from.with_file_name("a directory");
            std::fs::create_dir(&other).unwrap();
            std::fs::remove_file(from).unwrap();
            link_to_directory(from, &other);
            true
        },
        false,
    ),
];

/// The command, in each shell that a person here may use, after each of those: it puts the registry
/// at exactly its place, or it says no and nothing is different.
#[test]
fn the_recovery_puts_it_at_its_place_or_changes_nothing() {
    let shells = shells();
    let cases: Vec<(&PathBuf, &Since)> = shells
        .iter()
        .flat_map(|shell| SINCE.iter().map(move |since| (shell, since)))
        .collect();
    let named = |(shell, since): &(&PathBuf, &Since)| {
        format!("{}: {}", shell.file_name().unwrap().display(), since.0)
    };
    // (A few at a time: each waits in `ws` first, and on Windows PowerShell takes a while.)
    for some in cases.chunks(8) {
        each(some, named, |(shell, (what, change, works))| {
            let shown = shell.file_stem().unwrap().display().to_string();
            let place = place(&format!("since-{shown}-{}", what.replace(' ', "-")));
            let from = place.candidate("77", &["alpha", "beta"]);
            let ended = place.open("gamma", &[]);
            let line = the_command(&ended.err, &from).expect("a command to put it back");
            if !change(&from, &place.registry()) {
                println!("not shown here: {what}");
                return;
            }
            let before = all_of(&place.state);
            let ended = recover(shell, &line, &place.world.root, &place.state);
            assert_eq!(ended.ok(), *works, "{ended:?}");
            let mut now = all_of(&place.state);
            if *works {
                assert_eq!(place.entries(&place.registry()), ["alpha", "beta"]);
                // (A file of its own, for its owner alone; and what was kept is as it was.)
                let same = |path: &Path| ws::core::owned::identity(path).unwrap();
                assert_ne!(same(&from), same(&place.registry()));
                #[cfg(unix)]
                {
                    use std::os::unix::fs::MetadataExt;
                    let meta = place.registry().metadata().unwrap();
                    assert_eq!((meta.mode() & 0o7777, meta.nlink()), (0o600, 1));
                }
                assert!(now.remove(&place.registry()).is_some());
            } else {
                assert_ne!(ended.err, "", "it does not say why");
            }
            assert_eq!(now, before, "{ended:?}");
        });
    }
}

/// A file that Windows does not let anyone read: another program holds it open for itself. Nothing is
/// changed, it is said, and the same command works once that program has let go.
#[cfg(windows)]
#[test]
fn a_recovery_that_the_system_refuses_changes_nothing() {
    use std::os::windows::fs::OpenOptionsExt;
    each(
        &shells(),
        |shell| shell.display().to_string(),
        |shell| {
            let place = place(&format!("held-{}", shell.file_stem().unwrap().display()));
            let from = place.candidate("77", &["alpha", "beta"]);
            let ended = place.open("gamma", &[]);
            let line = the_command(&ended.err, &from).expect("a command to put it back");
            let before = all_of(&place.state);
            let mut options = std::fs::OpenOptions::new();
            let held = options.read(true).share_mode(0).open(&from).unwrap();
            let ended = recover(shell, &line, &place.world.root, &place.state);
            assert!(!ended.ok() && !ended.err.is_empty(), "{ended:?}");
            drop(held);
            assert_eq!(all_of(&place.state), before);
            assert!(recover(shell, &line, &place.world.root, &place.state).ok());
            assert_eq!(place.entries(&place.registry()), ["alpha", "beta"]);
        },
    );
}

// --- a recovery that is stopped, or that something else gets into -------------------------------

/// One that is ended right before it has put the registry back has changed nothing that matters: what was
/// kept is as it was, the copy it had made is another one of those, and the same line works.
#[test]
fn a_recovery_that_is_ended_halfway_loses_nothing() {
    let place = place("halfway");
    let from = place.candidate("77", &["alpha", "beta"]);
    let line = the_command(&place.open("gamma", &[]).err, &from).unwrap();
    let before = what_is(&from);
    let mut command = left::as_a_person_would(&shells()[0], &line, &place.world.root, &place.state);
    command.env("WS_DEBUG_REPLACE", format!("killed:{REGISTRY}"));
    let ended = left::start(command, "").finish();
    assert!(!ended.ok() && !place.registry().exists(), "{ended:?}");
    assert_eq!(what_is(&from), before);
    let left = left_for(&place.state, REGISTRY);
    assert_eq!(left.len(), 2, "{ended:?}");
    for file in &left {
        assert_eq!(place.entries(file), ["alpha", "beta"]);
    }
    let said = place.open("gamma", &[]);
    assert_eq!(said.err.matches(&line).count(), 2, "{said:?}");
    let ended = recover(&shells()[0], &line, &place.world.root, &place.state);
    assert!(ended.ok(), "{ended:?}");
    assert_eq!(place.entries(&place.registry()), ["alpha", "beta"]);
    assert_eq!(left_for(&place.state, REGISTRY), left);
    let ended = place.open("gamma", &[]);
    assert!(ended.ok() && ended.err.is_empty(), "{ended:?}");
}

/// Finding 28, for the registry: two whole ones, and another program that has the second one put back.
#[test]
fn another_registry_is_not_put_back_for_the_one_that_was_chosen() {
    let theirs = place("theirs").document(&["gamma", "delta"]);
    left::another_whole_one_is_not_put_back(theirs.as_bytes(), |case| {
        let place = place(&format!("another-{case}"));
        // (Of one world each: the same projects, so that the other one is whole in every one of them.)
        let kept = place.candidate("77", &["alpha", "beta"]);
        let line = the_command(&place.open("epsilon", &[]).err, &kept).unwrap();
        let (at, root) = (place.registry(), place.world.root.clone());
        (place, at, kept, line, root)
    });
}

#[test]
fn of_two_registries_put_back_at_once_one_is() {
    let place = place("at-once");
    let (one, two) = (
        place.candidate("77", &["alpha", "beta"]),
        place.candidate("78", &["gamma"]),
    );
    let said = place.open("epsilon", &[]).err;
    let lines = [&one, &two].map(|file| the_command(&said, file).unwrap());
    left::only_one_of_two_is_put_back(
        &place.registry(),
        [&one, &two],
        [&lines[0], &lines[1]],
        &place.world.root,
        &place.state,
    );
}

/// What other `ws` do in the same moment: each open either refuses, because it came before, or records its
/// project beside everything that was put back. The recovery works whatever they do: none of them begins a
/// registry, and each has the lock for a moment only.
#[test]
fn a_recovery_among_other_ws_at_work() {
    for round in 0..4 {
        let place = place(&format!("at-work-{round}"));
        let from = place.candidate("77", &["alpha", "beta"]);
        let line = the_command(&place.open("gamma", &[]).err, &from).unwrap();
        let (shell, root) = (&shells()[0], &place.world.root);
        let opens = |names: &[&'static str]| -> Vec<(&'static str, left::Running)> {
            let open = |name: &&'static str| {
                (
                    *name,
                    place.start(&["open", "--cd", "--", &place.project(name)], &[]),
                )
            };
            names.iter().map(open).collect()
        };
        let mut running = opens(&["gamma", "delta"]);
        let recovery = left::start(
            left::as_a_person_would(shell, &line, root, &place.state),
            "",
        );
        running.extend(opens(&["epsilon"]));
        let recovery = recovery.finish();
        assert!(recovery.ok(), "{recovery:?}");
        let mut all = vec!["alpha", "beta"];
        for (name, open) in running {
            let ended = open.finish();
            let is_refused = ended.err.contains("of the workspace registry");
            assert!(ended.ok() || is_refused, "{name}: {ended:?}");
            if ended.ok() {
                all.push(name);
            }
        }
        all.sort();
        assert_eq!(place.entries(&place.registry()), all);
    }
}

/// An older `ws` that is given the old process id again opens that name to write and empties it first.
/// A real one (the released 0.1.19, where `WS_RACE_REFERENCE_BIN` names it) is started with exactly the
/// process id that the kept file's name has: a shell makes the name with its own id and then becomes that
/// `ws`. What it empties is the kept file, which is another one than the registry.
#[cfg(unix)]
#[test]
fn a_released_older_ws_with_the_same_process_id() {
    let Some(older) = std::env::var_os("WS_RACE_REFERENCE_BIN").map(PathBuf::from) else {
        println!(
            "no released older ws is named (WS_RACE_REFERENCE_BIN): that a registry that was put back is \
             another file than the kept one is shown by the_recovery_puts_it_at_its_place_or_changes_nothing"
        );
        return;
    };
    for is_kept in [false, true] {
        let place = place(&format!("older-released-{is_kept}"));
        std::fs::write(place.registry(), place.document(&["alpha", "beta"])).unwrap();
        let project = place.project("gamma");
        let ws = place.command(&older, &["open", "--cd", "--", &project], &[]);
        // (The very command, with a shell before it that keeps its process id.)
        let mut command = std::process::Command::new("/usr/bin/sh");
        let made = if is_kept {
            "cp -- \"$1\" \"$2$$\""
        } else {
            ":"
        };
        let script = format!("{made}; shift 2; exec \"$@\"");
        command.args(["-c", &script, "sh"]);
        command.arg(place.registry());
        command.arg(place.state.join(".workspaces.json.ws-tmp-"));
        command.arg(ws.get_program()).args(ws.get_args());
        command.current_dir(ws.get_current_dir().unwrap());
        for (name, value) in ws.get_envs() {
            match value {
                Some(value) => command.env(name, value),
                None => command.env_remove(name),
            };
        }
        // (`cp` alone is the machine's, by the shell's own path; the `ws` gets the world's.)
        std::os::unix::fs::symlink("/usr/bin/cp", place.world.root.join("bin/cp")).unwrap();
        // (Held open: what became of that very file, whatever has its name afterwards.)
        let before = place.document(&["alpha", "beta"]);
        let mut held = std::fs::File::open(place.registry()).unwrap();
        let ended = left::start(command, "").finish();
        assert!(ended.ok(), "{ended:?}");
        assert_eq!(place.entries(&place.registry()), ["alpha", "beta", "gamma"]);
        let mut now = String::new();
        std::io::Read::read_to_string(&mut held, &mut now).unwrap();
        assert_eq!(now, before, "the registry's own file was written into");
        assert_eq!(left_for(&place.state, REGISTRY), Vec::<PathBuf>::new());
    }
}

// --- criterion 7: what the shared function keeps elsewhere ----------------------------------------

/// A note: the message is true in both cases, and names what was kept.
#[test]
fn a_note_whose_replacement_fails() {
    let place = place("note");
    let alpha = place.project("alpha");
    let note = |text: &str, more: &[(&str, &str)]| {
        place.ws(&["resume", "--note", text, "--", &alpha], more)
    };
    let ended = note("the first one", &[]);
    assert!(ended.ok(), "{ended:?}");
    let notes = place.state.join("notes");
    let names: Vec<PathBuf> = std::fs::read_dir(&notes)
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();
    let file = &names[0];
    let name = file.file_name().unwrap().to_str().unwrap();
    let first = std::fs::read(file).unwrap();

    let ended = note(
        "refused",
        &[("WS_DEBUG_REPLACE", &format!("refused:{name}"))],
    );
    assert_eq!(ended.code, Some(1), "{ended:?}");
    assert!(!ended.err.contains("kept:"), "{ended:?}");
    assert_eq!(std::fs::read(file).unwrap(), first);
    assert_eq!(left_for(&notes, name), Vec::<PathBuf>::new());

    let ended = note(
        "the second one",
        &[("WS_DEBUG_REPLACE", &format!("gone:{name}"))],
    );
    assert_eq!(ended.code, Some(1), "{ended:?}");
    let left = left_for(&notes, name);
    assert_eq!(left.len(), 1, "both notes are lost: {ended:?}");
    assert!(
        ended.err.contains(&left[0].display().to_string()),
        "{ended:?}"
    );
    let kept = std::fs::read_to_string(&left[0]).unwrap();
    assert!(kept.contains("the second one"), "{kept:?}");
}

/// A run's and a benchmark's record.
#[test]
fn a_record_whose_replacement_fails() {
    let place = place("records");
    for tool in ["job", "hyperfine"] {
        place.world.stand_in(tool);
    }
    let gone = [("WS_DEBUG_REPLACE", "gone:record.json")];
    let cases: [(&str, &[&str]); 2] = [
        ("runs", &["runs", "start", "--", "job"]),
        ("bench", &["bench", "run", "job"]),
    ];
    for (kind, args) in cases {
        let ended = place.ws(args, &gone);
        assert_eq!(ended.code, Some(1), "{ended:?}");
        let left: Vec<PathBuf> = std::fs::read_dir(place.state.join(kind))
            .unwrap_or_else(|error| panic!("{kind}: {error}: {ended:?}"))
            .flat_map(|dir| left_for(&dir.unwrap().path(), "record.json"))
            .collect();
        assert_eq!(left.len(), 1, "the record is lost: {ended:?}");
        assert!(
            ended.err.contains(&left[0].display().to_string()),
            "{ended:?}"
        );
        let record: BTreeMap<String, serde_json::Value> =
            serde_json::from_slice(&std::fs::read(&left[0]).unwrap()).unwrap();
        assert_eq!(record["status"], "running");
    }
}

/// The last save of a run fails, and its record is not what it was: the message does not say that
/// it still says that the run is running. (Without a seam: the run itself puts a directory there.)
#[cfg(unix)]
#[test]
fn a_finished_run_whose_record_is_gone_is_not_called_running() {
    use std::os::unix::fs::PermissionsExt;
    let place = place("finished");
    let job = place.world.root.join("bin/job");
    std::fs::write(&job, "#!/bin/sh\nfor at in \"$WS_STATE_DIR\"/runs/*/record.json; do\n  /usr/bin/rm -- \"$at\" && /usr/bin/mkdir -- \"$at\"\ndone\n").unwrap();
    std::fs::set_permissions(&job, std::fs::Permissions::from_mode(0o755)).unwrap();
    let ended = place.ws(&["runs", "start", "--", "job"], &[]);
    assert_eq!(ended.code, Some(1), "{ended:?}");
    assert!(
        ended.err.contains("record could not be finished"),
        "{ended:?}"
    );
    assert!(
        !ended.err.contains("still says"),
        "that is not so: {ended:?}"
    );
    let run = std::fs::read_dir(place.state.join("runs"))
        .unwrap()
        .next()
        .unwrap()
        .unwrap();
    let left = left_for(&run.path(), "record.json");
    assert_eq!(left.len(), 1, "the finished record is lost: {ended:?}");
    assert!(
        ended.err.contains(&left[0].display().to_string()),
        "{ended:?}"
    );
}

/// What 0.3.1 writes is what `ws` wrote before, byte for byte but for the times.
#[test]
fn the_registry_is_written_as_before() {
    let place = place("format");
    assert!(place.open("alpha", &[]).ok());
    let text = std::fs::read_to_string(place.registry()).unwrap();
    let registry = registry::load(&place.registry()).unwrap().unwrap();
    let session = registry.names().next().unwrap().to_string();
    let opened = registry.opened_of(&session).unwrap();
    let as_before = place
        .document(&["alpha"])
        .replace("2026-01-01T00:00:00+00:00", opened);
    assert_eq!(text, as_before);
}

// --- what the review of 0.3.1 found -----------------------------------------------------------------

/// A word that names nothing without the registry's entries: that they are missing is said, and not
/// only that no project matches.
#[test]
fn a_word_that_only_the_registry_knows_is_not_simply_unknown() {
    let place = place("only-there");
    // (Not below a directory that is looked through for projects.)
    place.world.project("elsewhere/omega-9");
    let omega = place.world.root.join("elsewhere").join("omega-9");
    let open = |word: &str, more: &[(&str, &str)]| place.ws(&["open", "--cd", "--", word], more);
    let ended = open(omega.to_str().unwrap(), &[]);
    assert!(ended.ok(), "{ended:?}");
    let ended = open("omega-9", &[]);
    assert!(ended.ok(), "the registry does not name it: {ended:?}");
    let left = place.state.join(format!(".{REGISTRY}.ws-tmp-77"));
    std::fs::rename(place.registry(), &left).unwrap();
    let ended = open("omega-9", &[]);
    assert_eq!(ended.code, Some(1), "{ended:?}");
    says_interrupted(&ended, &left);
    // (Nor for a note.)
    let ended = place.ws(&["resume", "--note", "a note", "--", "omega-9"], &[]);
    assert!(
        !ended.ok() && !place.state.join("notes").exists(),
        "{ended:?}"
    );
    says_interrupted(&ended, &left);
}

/// The registry goes right after it was looked at, while zoxide is asked for its directories, and is
/// back before anything is recorded: the word is still looked up with what the one look found.
#[test]
fn a_registry_that_goes_while_a_word_is_looked_up_names_no_other_project() {
    let mut wrong = Vec::new();
    for args in [
        &["open", "--cd", "--", "omega"][..],
        &["resume", "--note", "a note", "--", "omega"],
    ] {
        let place = place(&format!("goes-{}", args[0]));
        place.world.project("elsewhere/omega");
        place.world.project("home/projects/omega-two");
        place.world.stand_in("zoxide");
        let omega = place.world.root.join("elsewhere").join("omega");
        let ended = place.ws(&["open", "--cd", "--", omega.to_str().unwrap()], &[]);
        assert!(ended.ok(), "{ended:?}");
        place.world.write("fake/zoxide.hold", "20");
        let mut running = place.start(args, &[]);
        let ready = place.world.root.join("work").join("zoxide.ready");
        while !ready.exists() {
            let ended = running.child.try_wait().unwrap();
            assert!(ended.is_none(), "zoxide was not asked");
            std::thread::sleep(Duration::from_millis(2));
        }
        // (Nothing is recorded before it is back: this has the lock until then.)
        let lock = std::fs::File::open(place.state.join("workspaces.lock")).unwrap();
        lock.lock().unwrap();
        let away = place.world.root.join("away.json");
        std::fs::rename(place.registry(), &away).unwrap();
        place.world.write("work/stop", "");
        std::thread::sleep(Duration::from_millis(700));
        std::fs::rename(&away, place.registry()).unwrap();
        drop(lock);
        let ended = running.finish();
        let entries = place.entries(&place.registry());
        if !ended.ok() || entries != ["omega"] || ended.out.contains("omega-two") {
            println!("{args:?}: {entries:?}: {ended:?}");
            wrong.push(args[0]);
        }
    }
    assert!(wrong.is_empty(), "these took another project: {wrong:?}");
}

/// Nor is it taken for another project's: the registry is put back right after it was found to be
/// interrupted, when the word was looked up without it.
#[test]
fn a_word_that_only_the_registry_knows_is_not_taken_for_another() {
    for args in [
        &["open", "--cd", "--", "omega"][..],
        &["resume", "--note", "a note", "--", "omega"],
    ] {
        let place = place(&format!("another-{}", args[0]));
        place.world.project("elsewhere/omega");
        place.world.project("home/projects/omega-two");
        place.world.stand_in("zoxide");
        let omega = place.world.root.join("elsewhere").join("omega");
        let ended = place.ws(&["open", "--cd", "--", omega.to_str().unwrap()], &[]);
        assert!(ended.ok(), "{ended:?}");
        let before = std::fs::read(place.registry()).unwrap();
        let left = place.state.join(format!(".{REGISTRY}.ws-tmp-77"));
        std::fs::rename(place.registry(), &left).unwrap();
        // (zoxide is asked once the registry was looked at, and answers once it is back: a program that looks
        // again then finds it. One that refuses at once does not ask.)
        place.world.write("fake/zoxide.hold", "20");
        let asked = place.world.root.join("work").join("zoxide.ready");
        let mut running = place.start(args, &[]);
        while !asked.exists() && matches!(running.child.try_wait(), Ok(None)) {
            std::thread::sleep(Duration::from_millis(2));
        }
        std::fs::rename(&left, place.registry()).unwrap();
        place.world.write("work/stop", "");
        let ended = running.finish();
        assert!(!ended.ok(), "{args:?}: {ended:?}");
        assert!(
            ended.err.contains("nothing was opened"),
            "{args:?}: {ended:?}"
        );
        assert_eq!(std::fs::read(place.registry()).unwrap(), before, "{args:?}");
        assert!(!place.state.join("notes").exists(), "{args:?}: {ended:?}");
    }
}

/// A list of nothing at all is as incomplete as any other.
#[test]
fn an_empty_list_says_that_it_is_incomplete() {
    let place = place("empty");
    std::fs::remove_dir_all(place.world.root.join("home").join("projects")).unwrap();
    let left = place.candidate("77", &["alpha"]);
    let ended = place.ws(&["open"], &[]);
    assert_eq!(ended.code, Some(0), "{ended:?}");
    assert!(ended.out.contains("no projects found"), "{ended:?}");
    says_interrupted(&ended, &left);
    // With a person at it, it is refused as every other open is then.
    place.world.person(&[], "");
    let ended = place.ws(&["open"], &[]);
    assert_eq!(ended.code, Some(1), "{ended:?}");
    says_interrupted(&ended, &left);
}

/// A note whose replacement failed and whose new text was kept was written: that is not denied.
#[test]
fn a_note_that_was_kept_is_not_said_to_be_unwritten() {
    let place = place("note-kept");
    let alpha = place.project("alpha");
    let note = |text: &str, more: &[(&str, &str)]| {
        place.ws(&["resume", "--note", text, "--", &alpha], more)
    };
    assert!(note("the first one", &[]).ok());
    let notes = place.state.join("notes");
    let file = std::fs::read_dir(&notes).unwrap().next().unwrap().unwrap();
    let name = file.file_name().into_string().unwrap();
    let ended = note(
        "refused",
        &[("WS_DEBUG_REPLACE", &format!("refused:{name}"))],
    );
    assert!(ended.err.contains("Nothing was"), "{ended:?}");
    let ended = note("kept", &[("WS_DEBUG_REPLACE", &format!("gone:{name}"))]);
    assert_eq!(left_for(&notes, &name).len(), 1, "{ended:?}");
    assert!(!ended.err.contains("Nothing was written"), "{ended:?}");
}

/// A project that only the registry knows, and another one whose name begins alike and is found without
/// it: `omega` is the first one's whole name, and a part of the second one's.
fn two_that_begin_alike(case: &str) -> (Place, PathBuf) {
    let place = place(case);
    place.world.project("elsewhere/omega");
    place.world.project("home/projects/omega-two");
    let omega = place.world.root.join("elsewhere").join("omega");
    let ended = place.ws(&["open", "--cd", "--", omega.to_str().unwrap()], &[]);
    assert!(ended.ok(), "{ended:?}");
    (place, omega)
}

/// Every way to name a project by a word.
const BY_A_WORD: [&[&str]; 4] = [
    &["open", "--cd", "--", "omega"],
    &["open", "--", "omega"],
    &["resume", "--cd", "--", "omega"],
    &["resume", "--note", "a note", "--", "omega"],
];

/// The registry is there and cannot be read (another program holds it, or a mode), all the time or only
/// while the word is looked up: which project an exact name is of cannot be told, so none is taken.
#[test]
fn a_word_is_not_taken_for_another_while_the_registry_cannot_be_read() {
    let cases = [true, false].map(|always| BY_A_WORD.map(|args| (always, args)));
    for (n, (always, args)) in cases.into_iter().flatten().enumerate() {
        let (place, _) = two_that_begin_alike(&format!("closed-{n}"));
        let before = std::fs::read(place.registry()).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            if left::reads_anything(&place.world.root) {
                return;
            }
            let mode = std::fs::Permissions::from_mode;
            std::fs::set_permissions(place.registry(), mode(0o000)).unwrap();
        }
        #[cfg(windows)]
        let held = {
            use std::os::windows::fs::OpenOptionsExt;
            let mut options = std::fs::OpenOptions::new();
            options
                .read(true)
                .share_mode(0)
                .open(place.registry())
                .unwrap()
        };
        let asked = place.world.root.join("fake/zoxide.calls");
        std::fs::remove_file(&asked).unwrap();
        let mut running = place.start(args, &[]);
        // (zoxide is asked right after the registry was looked at.)
        while (always || !asked.exists()) && matches!(running.child.try_wait(), Ok(None)) {
            std::thread::sleep(Duration::from_millis(1));
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::Permissions::from_mode;
            std::fs::set_permissions(place.registry(), mode(0o600)).unwrap();
        }
        #[cfg(windows)]
        drop(held);
        let ended = running.finish();
        assert!(!ended.ok(), "{args:?}: {ended:?}");
        assert!(!ended.out.contains("omega-two"), "{args:?}: {ended:?}");
        assert!(ended.err.contains("cannot be read"), "{args:?}: {ended:?}");
        assert_eq!(std::fs::read(place.registry()).unwrap(), before);
        assert!(!place.state.join("notes").exists(), "{args:?}: {ended:?}");
    }
}

/// The state directory is a link, and what it leads to is away while a word is looked up, and there again right
/// after it: nothing says that a registry was there, and none is made; and no other project is taken.
#[test]
fn a_word_is_not_taken_for_another_while_the_state_directory_is_away() {
    for (n, args) in BY_A_WORD.into_iter().enumerate() {
        let (place, _) = two_that_begin_alike(&format!("away-{n}"));
        let before = std::fs::read(place.registry()).unwrap();
        let real = place.world.root.join("real-state");
        let away = place.world.root.join("away");
        std::fs::rename(&place.state, &real).unwrap();
        left::link_to_directory(&place.state, &real);
        assert_eq!(std::fs::read(place.registry()).unwrap(), before);
        std::fs::rename(&real, &away).unwrap();
        let asked = place.world.root.join("fake/zoxide.calls");
        std::fs::remove_file(&asked).unwrap();
        let mut running = place.start(args, &[]);
        while !asked.exists() && matches!(running.child.try_wait(), Ok(None)) {
            std::thread::sleep(Duration::from_millis(1));
        }
        std::fs::rename(&away, &real).unwrap();
        let ended = running.finish();
        assert!(!ended.ok(), "{args:?}: {ended:?}");
        assert!(!ended.out.contains("omega-two"), "{args:?}: {ended:?}");
        assert!(
            ended.err.contains("leads nowhere that can be used"),
            "{args:?}: {ended:?}"
        );
        assert_eq!(std::fs::read(place.registry()).unwrap(), before);
        assert!(!place.state.join("notes").exists(), "{args:?}: {ended:?}");
    }
}

/// The registry itself is a link, and what it leads to is away: that is no registry without entries.
#[cfg(unix)]
#[test]
fn a_word_is_not_taken_for_another_while_a_linked_registry_is_away() {
    for (n, args) in BY_A_WORD.into_iter().enumerate() {
        let (place, _) = two_that_begin_alike(&format!("linked-{n}"));
        std::fs::remove_file(place.registry()).unwrap();
        std::os::unix::fs::symlink(place.world.root.join("away.json"), place.registry()).unwrap();
        let ended = place.ws(args, &[]);
        assert!(!ended.ok(), "{args:?}: {ended:?}");
        assert!(ended.err.contains("cannot be read"), "{args:?}: {ended:?}");
        assert!(!ended.out.contains("omega-two"), "{args:?}: {ended:?}");
    }
    // A list says it, and goes on.
    let (place, _) = two_that_begin_alike("linked-list");
    std::fs::remove_file(place.registry()).unwrap();
    std::os::unix::fs::symlink(place.world.root.join("away.json"), place.registry()).unwrap();
    let ended = place.ws(&["open", "--list"], &[]);
    assert!(ended.ok(), "{ended:?}");
    assert!(ended.err.contains("is incomplete"), "{ended:?}");
}

/// `ws resume` lists what it finds without the registry too, and says then that this may not be all there is.
/// Where nobody can tell whether there is a registry, a program that reads the JSON is told by the status, and
/// a person has nothing to pick from. (Of one that is there and cannot be used the status is on record: 0.)
#[test]
fn a_resume_whose_registry_cannot_be_read_is_incomplete() {
    type Lose = fn(&Place) -> Option<Box<dyn std::any::Any>>;
    let cases: &[(&str, bool, Lose)] = &[
        ("closed", true, |place| {
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let mode = std::fs::Permissions::from_mode(0o000);
                std::fs::set_permissions(place.registry(), mode).unwrap();
                (!left::reads_anything(&place.world.root)).then(|| Box::new(()) as _)
            }
            #[cfg(windows)]
            {
                use std::os::windows::fs::OpenOptionsExt;
                let mut options = std::fs::OpenOptions::new();
                let options = options.read(true).share_mode(0);
                Some(Box::new(options.open(place.registry()).unwrap()))
            }
        }),
        ("a link to nowhere", true, |place| {
            std::fs::remove_file(place.registry()).unwrap();
            let away = place.world.root.join("away.json");
            link(&place.registry(), &away).then(|| Box::new(()) as _)
        }),
        ("its directory is away", false, |place| {
            let away = place.world.root.join("away");
            std::fs::rename(&place.state, &away).unwrap();
            link_to_directory(&place.state, &away);
            std::fs::rename(&away, place.world.root.join("further")).unwrap();
            Some(Box::new(()))
        }),
    ];
    each(
        cases,
        |(what, _, _)| what.to_string(),
        |(what, is_there, lose)| {
            let (place, _) = two_that_begin_alike(&format!("resume-{}", what.len()));
            let Some(_held) = lose(&place) else {
                println!("not shown here: {what}");
                return;
            };
            let ended = place.ws(&["resume", "--json"], &[]);
            assert_eq!(ended.code, Some(i32::from(!is_there)), "{ended:?}");
            let listed: serde_json::Value = serde_json::from_str(&ended.out).expect("JSON");
            assert!(listed.is_array(), "{ended:?}");
            assert!(ended.err.contains("incomplete"), "{ended:?}");
            let ended = place.ws(&["resume", "--list"], &[]);
            assert_eq!(ended.code, Some(0), "{ended:?}");
            assert!(ended.err.contains("incomplete"), "{ended:?}");
            place.world.person(&[], "");
            let ended = place.ws(&["resume"], &[]);
            assert!(ended.err.contains("incomplete"), "{ended:?}");
            assert_eq!(
                ended
                    .err
                    .contains("what there is to pick from is incomplete"),
                !is_there,
                "{ended:?}"
            );
        },
    );
}

/// The registry goes after it was read, under the lock, and before its replacement is begun (an older `ws`
/// that fails at its own, or a person): what was read is not lost, and no other registry is begun.
#[test]
fn a_registry_that_goes_right_after_it_was_read_is_not_begun_anew() {
    let place = place("goes-when-read");
    let file = place.registry();
    std::fs::write(&file, place.document(&["alpha", "beta"])).unwrap();
    let gamma = place.project("gamma");
    let ended = registry::record_at(
        &file,
        "gamma",
        &gamma,
        "2026-01-01T00:00:00+00:00",
        &|_| Ok(()),
        &mut |_| {
            let _ = std::fs::remove_file(&file);
        },
    );
    assert!(!file.exists(), "another was begun: {ended:?}");
    let left = left_for(&place.state, REGISTRY);
    assert_eq!(left.len(), 1, "{ended:?}");
    assert_eq!(place.entries(&left[0]), ["alpha", "beta", "gamma"]);
    let said = ended.unwrap_err();
    assert!(said.contains(&left[0].display().to_string()), "{said}");
    // (And the next one knows of it.)
    says_interrupted(&place.open("delta", &[]), &left[0]);
}

/// What the registry has become between the look that a word was looked up with and the moment when it is
/// written: the project is the one that was meant, or nothing is done. Its other entries stay.
#[test]
fn a_registry_that_changes_after_a_word_was_looked_up() {
    // (What it is then: as `omega` was recorded, for another directory; without it; interrupted.)
    for (what, works) in [
        ("another's", false),
        ("without it", true),
        ("interrupted", false),
    ] {
        for (n, args) in BY_A_WORD.into_iter().enumerate() {
            // (Not the one that would start a session: this world has no program for that.)
            if args[1] == "--" {
                continue;
            }
            let (place, omega) = two_that_begin_alike(&format!("changes-{}-{n}", what.len()));
            place.world.stand_in("zoxide");
            let whole = std::fs::read_to_string(place.registry()).unwrap();
            place.world.write("fake/zoxide.hold", "20");
            let mut running = place.start(args, &[]);
            let ready = place.world.root.join("work").join("zoxide.ready");
            while !ready.exists() {
                assert!(
                    running.child.try_wait().unwrap().is_none(),
                    "zoxide was not asked"
                );
                std::thread::sleep(Duration::from_millis(2));
            }
            // (The word is looked up with what was read before. Nothing is written while this has the lock.)
            let lock = std::fs::File::open(place.state.join("workspaces.lock")).unwrap();
            lock.lock().unwrap();
            place.world.write("work/stop", "");
            std::thread::sleep(Duration::from_millis(500));
            let theirs = place.project("alpha");
            let named = json::write(&Json::String(omega.to_str().unwrap().to_string())).unwrap();
            let other = json::write(&Json::String(theirs)).unwrap();
            match what {
                "another's" => {
                    let text = whole.replace(named.trim(), other.trim());
                    assert_ne!(text, whole);
                    std::fs::write(place.registry(), text).unwrap();
                }
                "without it" => {
                    std::fs::write(place.registry(), place.document(&["alpha", "beta"])).unwrap();
                }
                _ => {
                    let left = place.state.join(format!(".{REGISTRY}.ws-tmp-77"));
                    std::fs::rename(place.registry(), left).unwrap();
                }
            }
            let before = std::fs::read(place.registry()).ok();
            drop(lock);
            let ended = running.finish();
            assert_eq!(ended.ok(), works, "{what}, {args:?}: {ended:?}");
            assert!(
                !ended.out.contains("omega-two"),
                "{what}, {args:?}: {ended:?}"
            );
            if works {
                assert_eq!(place.entries(&place.registry()), ["alpha", "beta", "omega"]);
            } else {
                assert_eq!(std::fs::read(place.registry()).ok(), before, "{ended:?}");
                assert!(!place.state.join("notes").exists(), "{args:?}: {ended:?}");
                assert!(!ended.out.contains("cd "), "{ended:?}");
            }
        }
    }
}

/// The registry goes, or becomes another, while a picker is up: what is picked is opened as the project that
/// was offered, or not at all.
#[test]
fn a_registry_that_changes_while_a_picker_is_up() {
    for (n, args) in [["open", "--cd"], ["resume", "--cd"]]
        .into_iter()
        .enumerate()
    {
        for (what, works) in [
            ("interrupted", false),
            ("another's", false),
            ("without it", true),
        ] {
            let (place, omega) = two_that_begin_alike(&format!("picker-{n}-{}", what.len()));
            place.world.person(&["omega "], "");
            let to = if what == "interrupted" {
                format!("{ODD}/.{REGISTRY}.ws-tmp-77")
            } else {
                "before.json".to_string()
            };
            let mut steps = format!("move-away\t{ODD}/{REGISTRY}\t{to}\n");
            let whole = std::fs::read_to_string(place.registry()).unwrap();
            if what != "interrupted" {
                let named =
                    json::write(&Json::String(omega.to_str().unwrap().to_string())).unwrap();
                let other = json::write(&Json::String(place.project("alpha"))).unwrap();
                let text = match what {
                    "another's" => whole.replace(named.trim(), other.trim()),
                    _ => place.document(&["alpha", "beta"]),
                };
                assert_ne!(text, whole);
                place.world.write("other.json", &text);
                steps.push_str(&format!("move-away\tother.json\t{ODD}/{REGISTRY}\n"));
            }
            place.world.write("fake/fzf.between", &steps);
            let ended = place.ws(&args, &[]);
            let done = place.world.root.join("fake").join("between.done");
            assert!(done.exists(), "nothing was changed meanwhile: {ended:?}");
            assert_eq!(ended.ok(), works, "{what}, {args:?}: {ended:?}");
            if works {
                assert!(
                    ended.out.contains("omega") && !ended.out.contains("omega-two"),
                    "{ended:?}"
                );
                assert_eq!(place.entries(&place.registry()), ["alpha", "beta", "omega"]);
            } else {
                assert!(!ended.out.contains("cd "), "{ended:?}");
                assert_eq!(
                    place.registry().exists(),
                    what != "interrupted",
                    "{ended:?}"
                );
            }
        }
    }
}

/// What a person is shown of what lies there is where it is, its size, its date and how many entries it has:
/// nothing that is in it.
#[test]
fn nothing_that_is_in_a_kept_file_is_shown() {
    let place = place("private");
    place.world.project(&format!("home/projects/{MARK}"));
    let left = place.candidate("77", &["alpha", MARK]);
    for args in [
        &["open", "--cd", "--", "alpha"][..],
        &["resume", "--note", "a note", "--", "alpha"],
    ] {
        let ended = place.ws(args, &[]);
        says_interrupted(&ended, &left);
        assert!(ended.err.contains("whole, 2 entries"), "{ended:?}");
        assert!(!ended.err.contains(MARK), "{ended:?}");
    }
}

/// A registry that this program cannot use, but whose directories are known all the same, comes and goes
/// while the projects are listed: a list without them says that it is incomplete.
#[cfg(unix)]
#[test]
fn a_list_without_what_the_registry_knows_says_so_while_that_comes_and_goes() {
    use std::sync::atomic::{AtomicBool, Ordering};
    /// Ends the coming and going, also where a start fails.
    struct Over<'a>(&'a AtomicBool);
    impl Drop for Over<'_> {
        fn drop(&mut self) {
            self.0.store(true, Ordering::Relaxed);
        }
    }
    let (place, _) = two_that_begin_alike("comes-and-goes");
    let mut doc: serde_json::Value =
        serde_json::from_slice(&std::fs::read(place.registry()).unwrap()).unwrap();
    for entry in doc["workspaces"].as_object_mut().unwrap().values_mut() {
        entry["opened"] = serde_json::json!(1); // (not text: it is not used)
    }
    std::fs::write(place.registry(), doc.to_string()).unwrap();
    // (One that was to replace it: so a look that finds nothing waits.)
    let beside = place.state.join(".workspaces.json.ws-tmp-77");
    std::fs::copy(place.registry(), beside).unwrap();
    let list = || place.ws(&["open", "--list"], &[]);
    let is_known = |ended: &Ended| ended.out.contains("elsewhere");
    let ended = list();
    assert!(is_known(&ended) && ended.err.is_empty(), "{ended:?}");
    let aside = place.state.join("aside");
    let is_over = AtomicBool::new(false);
    let mut wrong = Vec::new();
    std::thread::scope(|scope| {
        scope.spawn(|| {
            while !is_over.load(Ordering::Relaxed) {
                std::fs::rename(place.registry(), &aside).unwrap();
                std::fs::rename(&aside, place.registry()).unwrap();
            }
        });
        let _over = Over(&is_over);
        for _ in 0..60 {
            let ended = list();
            if !is_known(&ended) && !ended.err.contains("incomplete") {
                wrong.push(ended);
            }
        }
    });
    assert!(wrong.is_empty(), "{} of 60: {:?}", wrong.len(), wrong[0]);
}

/// The state directory lies below a file: there is no registry, and nothing says that one is away.
#[test]
fn below_a_file_there_is_no_registry() {
    let place = place("below-a-file");
    let file = place.world.root.join("a-file");
    std::fs::write(&file, "").unwrap();
    for state in [file.clone(), file.join("state")] {
        let set = [("WS_STATE_DIR", state.to_str().unwrap())];
        let ended = place.ws(&["open", "--list"], &set);
        assert!(ended.ok() && ended.err.is_empty(), "{state:?}: {ended:?}");
        assert!(ended.out.contains("alpha"), "{ended:?}");
    }
}

/// The state directory is a link that was made as one to a file (Windows: `mklink` without `/D`; elsewhere
/// there is one kind). Files are found through it. Whether it can be listed or not, what was to replace
/// the registry is not missed: a list says so, an open refuses, and no other registry is begun.
#[test]
fn a_state_directory_behind_a_link_of_the_other_kind_hides_nothing() {
    let place = place("other-kind");
    place.interrupted("gone");
    let real = place.world.root.join("the-state");
    std::fs::rename(&place.state, &real).unwrap();
    if !link(&place.state, &real) {
        return;
    }
    let before = left_for(&real, REGISTRY);
    assert_eq!(before.len(), 1);
    let list = place.ws(&["open", "--list"], &[]);
    let json = place.ws(&["resume", "--json"], &[]);
    let opened = place.open("epsilon", &[]);
    assert!(list.err.contains("incomplete"), "{list:?}");
    assert_eq!(json.code, Some(1), "{json:?}");
    assert!(!opened.ok() && !opened.out.contains("cd "), "{opened:?}");
    assert!(!real.join(REGISTRY).exists(), "another one was begun");
    assert_eq!(left_for(&real, REGISTRY), before);
}

/// Windows: a registry that another program holds for a moment (endpoint protection reads what was written as soon as
/// it has its name) is one that is there: the next `ws` waits for it. (It waits for a second at most. One that
/// takes longer to start than the file is held here shows nothing.)
#[cfg(windows)]
#[test]
fn a_registry_that_is_held_for_a_moment_is_waited_for() {
    use std::os::windows::fs::OpenOptionsExt;
    let place = place("held-registry");
    assert!(place.open("alpha", &[]).ok());
    let mut options = std::fs::OpenOptions::new();
    let options = options.read(true).share_mode(0);
    let held = options.open(place.registry()).unwrap();
    let running = place.start(&["open", "--cd", "--", &place.project("beta")], &[]);
    std::thread::sleep(Duration::from_millis(600));
    drop(held);
    let ended = running.finish();
    assert!(ended.ok(), "{ended:?}");
    assert_eq!(place.entries(&place.registry()), ["alpha", "beta"]);
}

/// Whether the process has the file open by a handle of its own (Linux; elsewhere nobody says). A child that is only
/// just started can still have this test's, until its program begins: that one is told by its position
/// (`while_it_is_replaced` moves it). Taken for the child's, the registry was back before the child had looked for it.
fn has_open(id: u32, file: &Path) -> bool {
    let process = PathBuf::from(format!("/proc/{id}"));
    let is_its_own = |handle: OsString| {
        let said = std::fs::read_to_string(process.join("fdinfo").join(handle));
        said.is_ok_and(|said| said.lines().next() == Some("pos:\t0"))
    };
    std::fs::read_dir(process.join("fd")).is_ok_and(|all| {
        all.flatten().any(|one| {
            std::fs::read_link(one.path()).is_ok_and(|to| to == file) && is_its_own(one.file_name())
        })
    })
}

/// A `ws` replaces the registry, and until it is done no other process finds one: on a disk of Windows WSL 2 does not
/// find what was renamed as long as anything holds it, and there is nothing beside it that says so. This is that
/// writer: it has the lock, and the registry is not there until `running` has gone as far as it can without it.
fn is_replaced_beside(place: &Place, running: &mut left::Running, away: &Path, is_back: bool) {
    let asked = place.world.root.join("fake/zoxide.calls");
    let lock = place.state.join("workspaces.lock");
    let started = std::time::Instant::now();
    let is_at_it = |id| asked.exists() || has_open(id, &lock);
    while !is_at_it(running.child.id())
        && matches!(running.child.try_wait(), Ok(None))
        && started.elapsed() < Duration::from_secs(2)
    {
        std::thread::sleep(Duration::from_millis(1));
    }
    if is_back {
        std::fs::rename(away, place.registry()).unwrap();
    } else {
        while matches!(running.child.try_wait(), Ok(None)) {
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

/// `two_that_begin_alike`, and the lock taken and the registry gone, as `is_replaced_beside` needs them.
fn while_it_is_replaced(case: &str) -> (Place, PathBuf, std::fs::File) {
    let (place, _) = two_that_begin_alike(case);
    let mut lock = std::fs::File::open(place.state.join("workspaces.lock")).unwrap();
    std::io::Seek::seek(&mut lock, std::io::SeekFrom::Start(1)).unwrap(); // (`has_open`)
    lock.lock().unwrap();
    let away = place.world.root.join("away.json");
    std::fs::rename(place.registry(), &away).unwrap();
    std::fs::remove_file(place.world.root.join("fake/zoxide.calls")).unwrap();
    (place, away, lock)
}

/// The registry comes back as soon as another project was found for the word, or the lock is waited for: it is the
/// project with just that name that is opened, recorded or gets the note, and no other.
#[test]
fn while_a_writer_replaces_the_registry_a_word_names_no_other_project() {
    let mut wrong = Vec::new();
    for args in BY_A_WORD {
        // (Not the one that would start a session: this world has no program for that.)
        if args[1] == "--" {
            continue;
        }
        let case = format!("replaced-{}{}", args[0], args[1]);
        let (place, away, lock) = while_it_is_replaced(&case);
        let mut running = place.start(args, &[]);
        is_replaced_beside(&place, &mut running, &away, true);
        drop(lock);
        let ended = running.finish();
        let entries = place.entries(&place.registry());
        let notes = std::fs::read_dir(place.state.join("notes"));
        let notes: Vec<_> = notes.into_iter().flatten().flatten().collect();
        let notes: Vec<_> = notes.iter().map(|it| it.file_name()).collect();
        let is_of_another = |name: &OsString| name.to_string_lossy().contains("omega-two");
        let is_other = ended.out.contains("omega-two") || notes.iter().any(is_of_another);
        if !ended.ok() || entries != ["omega"] || is_other {
            wrong.push(format!("{args:?}: {entries:?}, {notes:?}: {ended:?}"));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// So also where what is to be the registry lies beside its place, as it does while a writer is at it: that is no
/// interrupted replacement as long as the lock is held.
#[test]
fn what_a_writer_at_work_has_beside_the_registry_is_not_interrupted() {
    let mut wrong = Vec::new();
    for args in [
        &["open", "--cd", "--", "omega"][..],
        &["resume", "--note", "a note", "--", "omega"],
        &["open", "--list"],
        &["resume", "--json"],
    ] {
        let case = format!("at-work-{}{}", args[0], args[1]);
        let (place, away, lock) = while_it_is_replaced(&case);
        let beside = place.state.join(format!(".{REGISTRY}.ws-tmp-77"));
        std::fs::rename(&away, &beside).unwrap();
        let mut running = place.start(args, &[]);
        is_replaced_beside(&place, &mut running, &beside, true);
        drop(lock);
        let ended = running.finish();
        let entries = place.entries(&place.registry());
        if !ended.ok() || !ended.err.is_empty() || entries != ["omega"] {
            wrong.push(format!("{args:?}: {entries:?}: {ended:?}"));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// What it finds then is read to the end while it has the lock: another writer could be at it right after. (The
/// registry is a large one here, so that this takes long enough to be seen.)
#[cfg(target_os = "linux")]
#[test]
fn a_reader_has_the_lock_for_as_long_as_it_reads() {
    let (place, away, lock) = while_it_is_replaced("reads-locked");
    let said = std::fs::read(&away).unwrap();
    let mut said: serde_json::Value = serde_json::from_slice(&said).unwrap();
    said["workspaces"]["omega"]["of-another-version"] = serde_json::json!("x".repeat(24 << 20));
    std::fs::write(&away, said.to_string()).unwrap();
    let mut running = place.start(&["open", "--list"], &[]);
    is_replaced_beside(&place, &mut running, &away, true);
    lock.unlock().unwrap();
    let mut held = Duration::ZERO;
    while matches!(running.child.try_wait(), Ok(None)) {
        let at = std::time::Instant::now();
        let is_held = lock.try_lock().is_err();
        if !is_held {
            lock.unlock().unwrap();
        }
        std::thread::sleep(Duration::from_millis(1));
        if is_held {
            held += at.elapsed();
        }
    }
    let ended = running.finish();
    assert!(ended.ok() && ended.err.is_empty(), "{:?}", ended.err);
    println!("the reader was seen with the lock for {held:?}");
    assert!(held > Duration::from_millis(50), "only for {held:?}");
}

/// Where no registry is found and the lock cannot be had at all (a lock file of another account, a disk that is
/// read-only), nobody can tell whether there is one: that is said, and no project is taken for a word.
#[cfg(unix)]
#[test]
fn where_the_lock_cannot_be_had_no_registry_is_not_none_yet() {
    use std::os::unix::fs::PermissionsExt;
    let (place, _) = two_that_begin_alike("lock-of-another");
    if left::reads_anything(&place.world.root) {
        return; // (this account may open everything)
    }
    std::fs::remove_file(place.registry()).unwrap();
    let lock = place.state.join("workspaces.lock");
    std::fs::set_permissions(&lock, PermissionsExt::from_mode(0o400)).unwrap();
    let before = all_of(&place.state);
    let mut wrong = Vec::new();
    for (args, code) in [
        (&["open", "--cd", "--", "omega"][..], 1),
        (&["resume", "--note", "a note", "--", "omega"], 1),
        (&["resume", "--json"], 1),
        (&["open", "--list"], 0),
    ] {
        let ended = place.ws(args, &[]);
        let is_said = ended.err.contains(&lock.display().to_string());
        let is_a_list = args[1] == "--list";
        let is_incomplete = ended.err.contains("is incomplete, and") == is_a_list;
        if ended.code != Some(code) || !is_said || (is_a_list && !is_incomplete) {
            wrong.push(format!("{args:?}: {ended:?}"));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
    assert_eq!(all_of(&place.state), before);
    let ended = place.ws(&["complete", "open", ""], &[]);
    assert!(ended.ok() && ended.err.is_empty(), "{ended:?}");
}

/// It does not come back for as long as the lock is waited for: then nobody can tell which project a word names.
/// None is taken, and nothing is changed, and the lock's own words say why; a list says that it is incomplete.
#[test]
fn while_a_writer_does_not_end_no_project_is_taken_for_a_word() {
    let mut wrong = Vec::new();
    let short = [("WS_DEBUG_REGISTRY_LOCK_MS", "300")];
    let lists: [(&[&str], i32); 4] = [
        (&["open", "--list"], 0),
        (&["open", "--names"], 0),
        (&["resume", "--list"], 0),
        (&["resume", "--json"], 1),
    ];
    let words = BY_A_WORD.map(|args| (args, 1));
    for (n, (args, code)) in words.into_iter().chain(lists).enumerate() {
        let (place, away, _lock) = while_it_is_replaced(&format!("does-not-end-{n}"));
        let before = all_of(&place.state);
        let mut running = place.start(args, &short);
        is_replaced_beside(&place, &mut running, &away, false);
        let ended = running.finish();
        let is_a_list = n >= BY_A_WORD.len();
        let why = "another ws has been updating the workspace registry for 300 ms: it holds the lock file ";
        let first = match is_a_list {
            true => "the list of projects is incomplete, and ",
            false => "",
        };
        let is_said = ended.err.contains(&format!("{first}{why}"));
        let is_other = !is_a_list && ended.out.contains("omega-two");
        if ended.code != Some(code) || !is_said || is_other || all_of(&place.state) != before {
            wrong.push(format!("{args:?}: {ended:?}"));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// Where no `ws` has written a registry (there is no lock file) nothing is waited for, and none is made by what only
/// looks. Where a person has removed it, the lock is free: that is no registry, at once, and a word names what is found.
#[test]
fn a_registry_that_was_never_there_or_was_removed_is_not_waited_for() {
    let place = place("never-there");
    let lock = place.state.join("workspaces.lock");
    let at_once = |ended: &Ended| {
        assert!(ended.ok() && ended.err.is_empty(), "{ended:?}");
        assert!(ended.took < A_READERS_WAIT, "{ended:?}");
    };
    for args in [
        &["open", "--list"][..],
        &["resume", "--json"],
        &["complete", "open", ""],
    ] {
        at_once(&place.ws(args, &[]));
        assert!(!lock.exists(), "{args:?}: a lock file was made");
    }
    at_once(&place.ws(&["open", "--cd", "--", "alpha"], &[]));
    assert_eq!(place.entries(&place.registry()), ["alpha"]);

    let (place, _) = two_that_begin_alike("removed");
    std::fs::remove_file(place.registry()).unwrap();
    at_once(&place.ws(&["open", "--list"], &[]));
    at_once(&place.ws(&["resume", "--json"], &[]));
    let ended = place.ws(&["open", "--cd", "--", "omega"], &[]);
    at_once(&ended);
    assert!(ended.out.contains("omega-two"), "{ended:?}");
    assert_eq!(place.entries(&place.registry()), ["omega-two"]);
}

/// Completion is asked at every key: it does not wait for the lock either.
#[test]
fn completion_waits_for_no_writer() {
    let (place, _away, _lock) = while_it_is_replaced("complete-locked");
    for words in [["complete", "open", ""], ["complete", "resume", ""]] {
        let ended = place.ws(&words, &[]);
        assert_eq!((ended.code, ended.err.as_str()), (Some(0), ""), "{ended:?}");
        assert!(ended.took < A_READERS_WAIT, "{ended:?}");
    }
}
