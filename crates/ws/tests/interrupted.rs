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
/// How long a reader may wait for a writer that is replacing the registry just now.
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
    let writer = place.start(
        &["open", "--cd", "--", &project],
        &[("WS_DEBUG_REPLACE", "late:workspaces.json")],
    );
    while place.registry().exists() {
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
            let recovered = recover(&shells()[0], &line, &place.world.root);
            assert!(recovered.ok(), "{line}: {recovered:?}");
            assert!(!kept.exists(), "the old name is still there");
            let ended = place.open("epsilon", &[]);
            assert!(ended.ok() && ended.err.is_empty(), "{ended:?}");
            let all = ["alpha", "beta", "delta", "epsilon", "gamma"];
            assert_eq!(place.entries(&place.registry()), all);
            assert_eq!(left_for(&place.state, REGISTRY), Vec::<PathBuf>::new());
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
                    assert!(
                        ended.took >= A_READERS_WAIT,
                        "it did not look again: {ended:?}"
                    );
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
            assert!(ended.err.contains("nothing was"), "{ended:?}");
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

/// Beside a registry that is there such a directory hides whether it has a second name: the lists are
/// whole, and that is said.
#[cfg(unix)]
#[test]
fn a_directory_that_cannot_be_listed_hides_a_second_name() {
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
    assert_eq!(list.code, Some(0), "{list:?}");
    assert!(list.err.contains("cannot be told"), "{list:?}");
    assert!(!list.err.contains("incomplete"), "{list:?}");
}

/// Listed, and gone when it is opened (a clean-up that was itself interrupted): Windows keeps the
/// name of a file that was removed until the last handle to it is closed.
#[cfg(windows)]
#[test]
fn one_that_is_being_removed_is_no_absence() {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{
        FILE_DISPOSITION_INFO, FileDispositionInfo, SetFileInformationByHandle,
    };
    let place = place("removed");
    let at = place.candidate("77", &["alpha"]);
    let held = {
        use std::os::windows::fs::OpenOptionsExt;
        const DELETE: u32 = 0x0001_0000;
        let mut options = std::fs::OpenOptions::new();
        options.access_mode(DELETE).share_mode(7).open(&at).unwrap()
    };
    let info = FILE_DISPOSITION_INFO { DeleteFile: 1 };
    // SAFETY: an open handle, and a structure of the size that is given.
    let marked = unsafe {
        SetFileInformationByHandle(
            held.as_raw_handle(),
            FileDispositionInfo,
            std::ptr::from_ref(&info).cast(),
            size_of::<FILE_DISPOSITION_INFO>() as u32,
        )
    };
    assert_ne!(marked, 0, "{}", std::io::Error::last_os_error());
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
        let recovered = recover(&shells()[0], &lines[*choice], &place.world.root);
        assert!(recovered.ok(), "{recovered:?}");
        // The others are as they were, and mean nothing beside a registry that is there.
        for (n, file) in left.iter().enumerate() {
            let now = what_is(file);
            assert_eq!(now, if n == *choice { "nothing" } else { &before[n] });
        }
        let ended = place.open("epsilon", &[]);
        assert!(ended.ok() && ended.err.is_empty(), "{ended:?}");
        let mut names = contents[*choice].to_vec();
        names.push("epsilon");
        names.sort();
        assert_eq!(place.entries(&place.registry()), names);
        // And another choice, made after all, does not write over it.
        let second = recover(&shells()[0], &lines[(choice + 1) % 3], &place.world.root);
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
            let identity = ws::core::owned::identity(&from);
            let ended = recover(shell, &line, &place.world.root);
            assert_eq!(ended.ok(), *works, "{ended:?}");
            if *works {
                assert_eq!(left_for(&place.state, REGISTRY), Vec::<PathBuf>::new());
                let there = ws::core::owned::identity(&place.registry());
                assert_eq!(there.unwrap(), identity.unwrap(), "it is another file");
                assert_eq!(place.entries(&place.registry()), ["alpha", "beta"]);
            } else {
                assert_ne!(ended.err, "", "it does not say why");
                assert_eq!(all_of(&place.state), before, "{ended:?}");
            }
        });
    }
}

/// A move that Windows refuses: another program holds the kept file open. Nothing is changed, it is
/// said, and the same command works once that program has let go.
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
            let held = options.read(true).share_mode(0x1).open(&from).unwrap();
            let ended = recover(shell, &line, &place.world.root);
            assert!(!ended.ok() && !ended.err.is_empty(), "{ended:?}");
            drop(held);
            assert_eq!(all_of(&place.state), before);
            assert!(recover(shell, &line, &place.world.root).ok());
            assert_eq!(place.entries(&place.registry()), ["alpha", "beta"]);
        },
    );
}

// --- a recovery that stopped halfway (Linux: two names of one file) -------------------------------

/// A program named `name` in a directory of its own, which does `body`: it comes before the
/// system's when a recovery is run.
#[cfg(unix)]
fn instead(place: &Place, name: &str, body: &str) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let dir = place.world.root.join("instead");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(name);
    std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    dir
}

/// How the recovery stops between giving the registry its name and taking the old one away.
#[cfg(unix)]
#[derive(Clone, Copy, Debug)]
enum Stops {
    /// The old name cannot be removed, now or later.
    CannotRemove,
    /// The shell is ended while it waits for the removal.
    IsEnded,
}

#[cfg(unix)]
fn halfway(place: &Place, line: &str, stops: Stops) {
    let shell = &shells()[0];
    match stops {
        Stops::CannotRemove => {
            let first = instead(place, "rm", "echo \"rm: it cannot be removed\" >&2\nexit 1");
            let command = left::as_a_person_would(shell, line, &place.world.root, Some(&first));
            let ended = left::start(command, "").finish();
            assert!(!ended.ok(), "it reports success: {ended:?}");
            assert!(ended.err.contains("cannot be removed"), "{ended:?}");
        }
        Stops::IsEnded => {
            // (The stand-in says that it was started, and ends by itself without removing.)
            let first = instead(place, "rm", ": >\"$HOME/asked\"\nsleep 1\nexit 1");
            let command = left::as_a_person_would(shell, line, &place.world.root, Some(&first));
            let mut running = left::start(command, "");
            let asked = place.world.root.join("asked");
            while !asked.exists() {
                assert!(
                    running.child.try_wait().unwrap().is_none(),
                    "it ended before"
                );
                std::thread::sleep(Duration::from_millis(1));
            }
            running.child.kill().unwrap();
            assert_eq!(running.finish().code, None, "it was not ended");
        }
    }
}

/// Between the two steps the registry is whole and at its place, but the old name is still a second
/// name of the same file. Until it is gone, `ws` does not pass that over in silence; the same
/// command, run again, finishes it.
#[cfg(unix)]
#[test]
fn a_recovery_that_stopped_halfway_is_said_and_can_be_finished() {
    let ways = [Stops::CannotRemove, Stops::IsEnded];
    each(
        &ways,
        |way| format!("{way:?}"),
        |way| {
            let place = place(&format!("halfway-{way:?}"));
            let from = place.candidate("77", &["alpha", "beta"]);
            let line = the_command(&place.open("gamma", &[]).err, &from).unwrap();
            halfway(&place, &line, *way);
            let same = |a: &Path, b: &Path| {
                ws::core::owned::identity(a).unwrap() == ws::core::owned::identity(b).unwrap()
            };
            assert!(
                same(&from, &place.registry()),
                "they are two names of one file"
            );
            let before = all_of(&place.state);
            for args in [
                &["resume", "--list"][..],
                &["resume", "--json"],
                &["open", "--list"],
            ] {
                let ended = place.ws(args, &[]);
                assert_eq!(ended.code, Some(0), "every entry is there: {ended:?}");
                assert!(
                    ended.err.contains("second name"),
                    "it is not said: {ended:?}"
                );
                says_interrupted(&ended, &from);
            }
            assert_eq!(all_of(&place.state), before);
            let again = recover(&shells()[0], &line, &place.world.root);
            assert!(again.ok(), "{again:?}");
            assert_eq!(what_is(&from), "nothing");
            assert_eq!(place.entries(&place.registry()), ["alpha", "beta"]);
            let ended = place.ws(&["resume", "--list"], &[]);
            assert_eq!((ended.code, ended.err.as_str()), (Some(0), ""), "{ended:?}");
        },
    );
}

/// Why that matters. An older `ws` that is given the old process id again opens that name to write
/// and empties it first: before 0.3.1 `create`, `truncate` and then the rename. With a second name
/// of the registry there it empties the registry. After a whole recovery it does not, and neither
/// once 0.3.1 has written the registry anew.
#[cfg(unix)]
#[test]
fn an_older_writer_that_takes_the_old_name_again() {
    let first_step = |name: &Path| {
        let mut options = std::fs::OpenOptions::new();
        options
            .write(true)
            .create(true)
            .truncate(true)
            .open(name)
            .unwrap()
    };
    let recovered = |case: &str, whole: bool| {
        let place = place(case);
        let from = place.candidate("77", &["alpha", "beta"]);
        let line = the_command(&place.open("gamma", &[]).err, &from).unwrap();
        if whole {
            assert!(recover(&shells()[0], &line, &place.world.root).ok());
        } else {
            halfway(&place, &line, Stops::CannotRemove);
        }
        (place, from)
    };
    // The danger, as it is: the registry is empty.
    let (place, from) = recovered("older-half", false);
    drop(first_step(&from));
    assert_eq!(std::fs::read(place.registry()).unwrap(), b"");
    // After a whole recovery.
    let (place, from) = recovered("older-whole", true);
    drop(first_step(&from));
    assert_eq!(place.entries(&place.registry()), ["alpha", "beta"]);
    // After half a one, and then an open: the registry is a file of its own again.
    let (place, from) = recovered("older-opened", false);
    assert!(place.open("gamma", &[]).ok());
    drop(first_step(&from));
    assert_eq!(place.entries(&place.registry()), ["alpha", "beta", "gamma"]);
}

/// The same with a real older `ws` (the released 0.1.19, where `WS_RACE_REFERENCE_BIN` names it),
/// which is started with exactly the process id that the kept file's name has: a shell makes the
/// name with its own id and then becomes that `ws`. It ends well here (it looks again before its
/// rename, sees that the registry has changed, by itself, and starts anew), but only after it has
/// emptied the registry and written into it.
#[cfg(unix)]
#[test]
fn a_released_older_ws_with_the_same_process_id() {
    let Some(older) = std::env::var_os("WS_RACE_REFERENCE_BIN").map(PathBuf::from) else {
        println!(
            "no released older ws is named (WS_RACE_REFERENCE_BIN): the test before this one stands for it"
        );
        return;
    };
    for whole in [true, false] {
        let place = place(&format!("older-released-{whole}"));
        std::fs::write(place.registry(), place.document(&["alpha", "beta"])).unwrap();
        let project = place.project("gamma");
        let ws = place.command(&older, &["open", "--cd", "--", &project], &[]);
        // (The very command, with a shell before it that keeps its process id.)
        let mut command = std::process::Command::new("/usr/bin/sh");
        let made = if whole {
            ":"
        } else {
            "ln -T -- \"$1\" \"$2$$\""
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
        // (`ln` alone is the machine's, by the shell's own path; the `ws` gets the world's.)
        std::os::unix::fs::symlink("/usr/bin/ln", place.world.root.join("bin/ln")).unwrap();
        // (Held open: what became of that very file, whatever has its name afterwards.)
        let before = place.document(&["alpha", "beta"]);
        let mut held = std::fs::File::open(place.registry()).unwrap();
        let ended = left::start(command, "").finish();
        assert!(ended.ok(), "{ended:?}");
        assert_eq!(place.entries(&place.registry()), ["alpha", "beta", "gamma"]);
        let mut now = String::new();
        std::io::Read::read_to_string(&mut held, &mut now).unwrap();
        println!(
            "a released older ws, the old name {}: the registry's own file {}",
            if whole {
                "gone"
            } else {
                "a second name of the registry"
            },
            if now == before {
                "was not written into"
            } else {
                "was emptied and written into, with nothing to fall back on had it been stopped then"
            },
        );
        assert_eq!(now == before, whole, "{now}");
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
