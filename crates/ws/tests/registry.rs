//! Stage 2.4b: the workspace registry's writer.
//!
//! - Held to the Python's own bytes (`fixtures/phase2/registry_reference.json`, written by
//!   the Python): every case that is a transaction leaves exactly the Python's file; every
//!   case the owner decided against (`refused`) leaves the file byte for byte as it was
//!   and writes nothing.
//! - A registry that is not there is created; one that is there and cannot be read whole
//!   is never rewritten, whatever is wrong with it.
//! - The look before the replacement: another writer arriving after the replacement was
//!   prepared is seen, everything is done again on a fresh read, and after three tries it
//!   fails without replacing anything.
//! - Several writers at once, Rust and Python, in processes of their own.
//! - The Windows boundary for an identity, as text.
//!
//! Every file is in a scratch directory of the test's own; no workspace is opened and no
//! tool is started. The writers that are processes are this test's (`wsstore`, and the
//! Python's `remember` by itself), each waited for under a limit and ended by its handle.

#[path = "support/worlds.rs"]
mod worlds;

use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use worlds::{World, python};
use ws::workspace::identity::{self, Drive};
use ws::workspace::registry::{self, Found};

const WHEN: &str = "2026-12-11T09:08:07+00:00";
const STORE: &str = env!("CARGO_BIN_EXE_wsstore");

fn scratch(name: &str) -> (World, PathBuf) {
    let world = World::build("registry", name, &|_| {});
    let file = world.root.join("state").join("workspaces.json");
    (world, file)
}

fn bytes(hex: &str) -> Vec<u8> {
    (0..hex.len())
        .step_by(2)
        .map(|at| u8::from_str_radix(&hex[at..at + 2], 16).unwrap())
        .collect()
}

fn reference() -> Vec<serde_json::Value> {
    let file =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/phase2/registry_reference.json");
    let mut cases: Vec<serde_json::Value> =
        serde_json::from_str(&std::fs::read_to_string(file).unwrap()).unwrap();
    cases.remove(0);
    cases
}

fn record(file: &Path, session: &str, path: &str) -> Result<(), String> {
    registry::record_at(file, session, path, WHEN, &|_| Ok(()), &mut |_| {})
}

fn left_in(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

/// The path a case records, when it is text (one case's is not: a lone surrogate).
fn path_of(case: &serde_json::Value) -> Option<String> {
    case["path_code_points"]
        .as_array()
        .unwrap()
        .iter()
        .map(|point| char::from_u32(point.as_u64().unwrap() as u32))
        .collect()
}

#[test]
fn every_transaction_leaves_the_pythons_bytes_and_every_refusal_leaves_the_file() {
    let (mut transactions, mut refusals, mut formatter) = (0, 0, 0);
    for case in reference() {
        let name = case["case"].as_str().unwrap();
        let (_world, file) = scratch("reference");
        let before = case["before"].as_str().map(bytes);
        if let Some(before) = &before {
            std::fs::write(&file, before).unwrap();
        }
        let session = case["session"].as_str().unwrap();
        let after = bytes(case["after"].as_str().unwrap());
        match case["kind"].as_str().unwrap() {
            "transaction" => {
                transactions += 1;
                let path = path_of(&case).unwrap();
                record(&file, session, &path).unwrap_or_else(|why| panic!("{name}: {why}"));
                let ours = std::fs::read(&file).unwrap();
                assert_eq!(
                    String::from_utf8_lossy(&ours),
                    String::from_utf8_lossy(&after),
                    "{name}"
                );
                assert_eq!(ours, after, "{name}");
            }
            // The formatter alone: a path with control characters is never opened (the
            // plan refuses it before this is reached), and what the formatter writes for
            // such text is still the Python's.
            "serializer reference" => {
                formatter += 1;
                let path = path_of(&case).unwrap();
                record(&file, session, &path).unwrap();
                assert_eq!(std::fs::read(&file).unwrap(), after, "{name}");
            }
            "refused" => {
                refusals += 1;
                let before = before.unwrap_or_else(|| panic!("{name}: a refusal of no file"));
                match path_of(&case) {
                    Some(path) => {
                        let why = record(&file, session, &path)
                            .expect_err(&format!("{name}: it was rewritten"));
                        assert!(
                            why.contains("Nothing was changed") || why.contains("left as it is"),
                            "{name}: {why}"
                        );
                    }
                    // The path itself is not text (H5): it never reaches the writer. What
                    // the Python left behind for it is a registry this does not rewrite.
                    None => {
                        std::fs::write(&file, &after).unwrap();
                        assert!(
                            matches!(registry::read(&file).0, Found::Refused(why) if why.contains("not Unicode")),
                            "{name}"
                        );
                        assert!(record(&file, "other-000000", "/other").is_err(), "{name}");
                        assert_eq!(std::fs::read(&file).unwrap(), after, "{name}");
                        continue;
                    }
                }
                assert_eq!(
                    std::fs::read(&file).unwrap(),
                    before,
                    "{name}: the file was changed"
                );
            }
            other => panic!("{name}: {other}"),
        }
        assert_eq!(
            left_in(file.parent().unwrap()),
            ["workspaces.json"],
            "{name}: something else was left"
        );
    }
    assert_eq!((transactions, formatter, refusals), (11, 1, 12));
}

/// What the Python's writer left for a refused case is, in most cases, a registry that
/// reads: the refusal is of the file as it WAS. And what it left for the two it wrote
/// non-JSON for is refused too.
#[test]
fn what_is_there_is_read_whole_or_not_rewritten() {
    let (_world, file) = scratch("found");
    assert_eq!(registry::read(&file).0, Found::Absent);
    assert_eq!(registry::load(&file), Ok(None));
    let refused = |content: &[u8], word: &str| {
        std::fs::write(&file, content).unwrap();
        let found = registry::read(&file).0;
        assert!(
            matches!(&found, Found::Refused(why) if why.contains(word)),
            "{:?}: {found:?}",
            String::from_utf8_lossy(content)
        );
        let why = record(&file, "alpha-0a1b2c", "/p").unwrap_err();
        assert!(
            why.contains("left as it is and nothing was opened"),
            "{why}"
        );
        assert!(registry::load(&file).is_err());
        assert_eq!(std::fs::read(&file).unwrap(), content, "it was changed");
        assert_eq!(left_in(file.parent().unwrap()), ["workspaces.json"]);
    };
    refused(b"", "empty");
    refused(b"   \n", "not JSON");
    refused(
        b"\xef\xbb\xbf{\"version\": 1, \"workspaces\": {}}\n",
        "byte order mark",
    );
    refused(
        b"{\"version\": 1, \"workspaces\": {\"a\": {\"path\": \"/a\xff\"}}}",
        "not UTF-8",
    );
    refused(b"{\"version\": 1}\n", "no `workspaces`");
    refused(b"{\"workspaces\": {}}\n", "no `version`");
    refused(b"{\"version\": 2, \"workspaces\": {}}\n", "version 2");
    refused(b"{\"version\": 1.0, \"workspaces\": {}}\n", "version 1.0");
    refused(
        b"{\"version\": \"1\", \"workspaces\": {}}\n",
        "not a number",
    );
    refused(
        b"{\"version\": 1, \"workspaces\": {}, \"future\": 1}\n",
        "`future`",
    );
    refused(b"{\"version\": 1, \"workspaces\": []}\n", "not a table");
    refused(
        b"{\"version\": 1, \"workspaces\": \"none\"}\n",
        "not a table",
    );
    refused(b"[1, 2]\n", "root is not a table");
    refused(
        b"{\"version\": 1, \"workspaces\": {\"a\": \"text\"}}\n",
        "entry `a` is not a table",
    );
    refused(
        b"{\"version\": 1, \"workspaces\": {\"a\": {\"path\": 5}}}\n",
        "`path` that is not text",
    );
    refused(
        b"{\"version\": 1, \"workspaces\": {\"a\": {\"path\": \"/a\", \"opened\": null}}}\n",
        "`opened` that is not text",
    );
    refused(b"{\"version\": 1, \"workspaces\": {\"a\": {\"path\": \"/a\"}, \"a\": {\"path\": \"/b\"}}}\n", "written twice");
    refused(b"{\"version\": 1, \"workspaces\": {\"a\": {\"path\": \"/a\", \"x\": {\"k\": 1, \"k\": 2}}}}\n", "written twice");
    refused(
        b"{\"version\": 1, \"version\": 1, \"workspaces\": {}}\n",
        "written twice",
    );
    refused(
        b"{\"version\": 1, \"workspaces\": {\"a\": {\"path\": \"/a\", \"n\": NaN}}}\n",
        "NaN",
    );
    refused(
        b"{\"version\": 1, \"workspaces\": {\"a\": {\"path\": \"/a\", \"n\": 1e999}}}\n",
        "beyond what can be carried",
    );
    refused(
        b"{\"version\": 1, \"workspaces\": {\"a\": {\"path\": \"/a\\udce9\"}}}\n",
        "not Unicode",
    );
    refused(b"{\"version\": 1, \"workspaces\": {", "not JSON");

    // Something that is not a file is not a missing file.
    std::fs::remove_file(&file).unwrap();
    std::fs::create_dir(&file).unwrap();
    assert!(matches!(registry::read(&file).0, Found::Refused(why) if why.contains("not a file")));
    assert!(record(&file, "alpha-0a1b2c", "/p").is_err());
    assert!(file.is_dir());
    std::fs::remove_dir(&file).unwrap();

    // A file that cannot be read is not a missing file either.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::write(&file, b"{\"version\": 1, \"workspaces\": {}}\n").unwrap();
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o000)).unwrap();
        // (Root reads anything: the case is then not one that can be made.)
        if std::fs::read(&file).is_err() {
            assert!(
                matches!(registry::read(&file).0, Found::Refused(why) if why.contains("cannot be read"))
            );
            assert!(record(&file, "alpha-0a1b2c", "/p").is_err());
        }
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o644)).unwrap();
        std::fs::remove_file(&file).unwrap();

        // A state directory that cannot be written: the write fails, and says so.
        let dir = file.parent().unwrap();
        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o555)).unwrap();
        if std::fs::write(dir.join("probe"), b"").is_err() {
            let why = record(&file, "alpha-0a1b2c", "/p").unwrap_err();
            assert!(why.contains("could not be written"), "{why}");
            assert!(!file.exists());
        }
        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o755)).unwrap();
        let _ = std::fs::remove_file(dir.join("probe"));
    }

    // And a registry that is not there is made, in a state directory that is not there.
    let fresh = file
        .parent()
        .unwrap()
        .join("deeper")
        .join("workspaces.json");
    record(&fresh, "alpha-0a1b2c", "/p").unwrap();
    assert_eq!(
        std::fs::read_to_string(&fresh).unwrap(),
        format!(
            "{{\n \"version\": 1,\n \"workspaces\": {{\n  \"alpha-0a1b2c\": {{\n   \"path\": \"/p\",\n   \"opened\": \"{WHEN}\"\n  }}\n }}\n}}\n"
        )
    );
}

/// A registry that is a link to a file is read through the link, and a write replaces the
/// link itself with the new file, leaving what it pointed at as it was: what the Python's
/// writer does too (it reads the path and `os.replace`s it). Stated, not hidden: a
/// person who keeps the registry elsewhere through a link finds a file there after the
/// first open, by either program.
#[cfg(unix)]
#[test]
fn a_registry_that_is_a_link_is_read_and_then_replaced_by_a_file() {
    let (_world, file) = scratch("linked");
    let dir = file.parent().unwrap().to_path_buf();
    std::fs::create_dir_all(&dir).unwrap();
    let target = dir.join("elsewhere.json");
    let before = "{\n \"version\": 1,\n \"workspaces\": {\n  \"old-000000\": {\n   \"path\": \"/old\",\n   \"opened\": \"2026-12-01T10:00:00+00:00\"\n  }\n }\n}\n";
    std::fs::write(&target, before).unwrap();
    std::os::unix::fs::symlink(&target, &file).unwrap();
    record(&file, "new-111111", "/new").unwrap();
    let after = std::fs::read_to_string(&file).unwrap();
    assert!(
        after.contains("old-000000") && after.contains("new-111111"),
        "the linked registry was not read: {after}"
    );
    assert!(
        !std::fs::symlink_metadata(&file)
            .unwrap()
            .file_type()
            .is_symlink(),
        "the link is still a link"
    );
    assert_eq!(std::fs::read_to_string(&target).unwrap(), before);
    // A link to something that is no file is refused and left.
    let dangling = dir.join("dangling.json");
    std::os::unix::fs::symlink(dir.join("nothing-there"), &dangling).unwrap();
    assert!(record(&dangling, "new-111111", "/new").is_err());
    assert!(
        std::fs::symlink_metadata(&dangling)
            .unwrap()
            .file_type()
            .is_symlink()
    );
}

#[test]
fn a_name_is_never_taken_over() {
    let (_world, file) = scratch("taken");
    let one = "{\n \"version\": 1,\n \"workspaces\": {\n  \"alpha-0a1b2c\": {\n   \"path\": \"/somewhere/else\",\n   \"opened\": \"2026-12-01T10:00:00+00:00\"\n  },\n  \"nopath-111111\": {\n   \"opened\": \"x\"\n  }\n }\n}\n";
    std::fs::write(&file, one).unwrap();
    let why = record(&file, "alpha-0a1b2c", "/home/u/alpha").unwrap_err();
    assert!(
        why.contains("already recorded for another directory (/somewhere/else)")
            && why.contains("/home/u/alpha"),
        "{why}"
    );
    // An entry with no directory is nobody's to take.
    let why = record(&file, "nopath-111111", "/home/u/x").unwrap_err();
    assert!(why.contains("recorded with no directory"), "{why}");
    assert_eq!(std::fs::read_to_string(&file).unwrap(), one);
    // The same directory again is its own entry.
    record(&file, "alpha-0a1b2c", "/somewhere/else").unwrap();
    let registry = registry::load(&file).unwrap().unwrap();
    assert_eq!(
        registry.path_of("alpha-0a1b2c"),
        Some(Some("/somewhere/else"))
    );
    assert_eq!(registry.path_of("nopath-111111"), Some(None));
    assert_eq!(registry.path_of("nobody"), None);
    assert_eq!(
        registry.names().collect::<Vec<_>>(),
        ["alpha-0a1b2c", "nopath-111111"]
    );
}

fn other_writer(file: &Path, name: &str) {
    // Another writer's whole transaction, as the Python's would be: read, add, replace.
    let mut text = std::fs::read_to_string(file)
        .unwrap_or_else(|_| "{\n \"version\": 1,\n \"workspaces\": {\n }\n}\n".to_string());
    let entry = format!("  \"{name}\": {{\n   \"path\": \"/{name}\"\n  }}\n }}\n}}\n");
    let at = text.rfind("\n }\n}").unwrap();
    let has_entries = text[..at].trim_end().ends_with('}');
    text.truncate(at);
    text.push_str(if has_entries { ",\n" } else { "\n" });
    text.push_str(&entry);
    std::fs::write(file, text).unwrap();
}

#[test]
fn a_writer_that_arrives_before_the_replacement_is_seen_and_merged_with() {
    let (_world, file) = scratch("merge");
    record(&file, "seed-000000", "/seed").unwrap();
    let checks = Cell::new(0);
    let seen_other = Cell::new(false);
    registry::record_at(
        &file,
        "alpha-0a1b2c",
        "/alpha",
        WHEN,
        &|registry| {
            checks.set(checks.get() + 1);
            // The caller's own check is asked about what was just read: the second time,
            // the other writer's entry is in it.
            if registry.is_some_and(|r| r.path_of("other-1").is_some()) {
                seen_other.set(true);
            }
            Ok(())
        },
        &mut |attempt| {
            if attempt == 1 {
                other_writer(&file, "other-1");
            }
        },
    )
    .unwrap();
    assert_eq!(checks.get(), 2, "the check is made again on the fresh read");
    assert!(seen_other.get());
    let registry = registry::load(&file).unwrap().unwrap();
    assert_eq!(
        registry.names().collect::<Vec<_>>(),
        ["seed-000000", "other-1", "alpha-0a1b2c"],
        "the other writer's entry is kept"
    );
    assert_eq!(left_in(file.parent().unwrap()), ["workspaces.json"]);

    // The same for a registry that was not there when this writer first looked.
    let (_world, file) = scratch("merge-absent");
    registry::record_at(
        &file,
        "alpha-0a1b2c",
        "/alpha",
        WHEN,
        &|_| Ok(()),
        &mut |attempt| {
            if attempt == 1 {
                other_writer(&file, "other-1");
            }
        },
    )
    .unwrap();
    assert_eq!(
        registry::load(&file)
            .unwrap()
            .unwrap()
            .names()
            .collect::<Vec<_>>(),
        ["other-1", "alpha-0a1b2c"]
    );
}

/// The caller's check is asked again on every read the transaction makes, so a
/// precondition on what the registry holds (an attach rests on the workspace's own entry
/// being there) is held against the registry as it is when it is written, not as it was
/// when the open was decided: an entry another writer removed in between is not written
/// back. Here the other writer replaces the file, without the entry, after the first
/// look; the second look's check sees that and stops the transaction.
#[test]
fn a_precondition_is_asked_again_of_the_registry_as_it_is_when_written() {
    let (_world, file) = scratch("precondition");
    record(&file, "alpha-0a1b2c", "/alpha").unwrap();
    record(&file, "beta-111111", "/beta").unwrap();
    let without_alpha = "{\n \"version\": 1,\n \"workspaces\": {\n  \"beta-111111\": {\n   \"path\": \"/beta\",\n   \"opened\": \"2026-12-01T10:00:00+00:00\"\n  }\n }\n}\n";
    let checks = std::cell::Cell::new(0);
    let still_there = |registry: Option<&registry::Registry>| {
        checks.set(checks.get() + 1);
        match registry.and_then(|registry| registry.path_of("alpha-0a1b2c")) {
            Some(Some("/alpha")) => Ok(()),
            _ => Err("the entry is gone".to_string()),
        }
    };
    let said = registry::record_at(
        &file,
        "alpha-0a1b2c",
        "/alpha",
        WHEN,
        &still_there,
        &mut |attempt| {
            if attempt == 1 {
                std::fs::write(&file, without_alpha).unwrap();
            }
        },
    );
    assert_eq!(said, Err("the entry is gone".to_string()));
    assert_eq!(
        checks.get(),
        2,
        "asked on the first read and again on the second"
    );
    assert_eq!(
        std::fs::read_to_string(&file).unwrap(),
        without_alpha,
        "the entry was written back"
    );
    assert_eq!(left_in(file.parent().unwrap()), ["workspaces.json"]);
}

#[test]
fn a_registry_that_keeps_changing_is_not_replaced_unseen() {
    let (_world, file) = scratch("exhausted");
    record(&file, "seed-000000", "/seed").unwrap();
    // Another writer's temporary file, left behind: it is not this writer's to remove.
    let foreign = file
        .parent()
        .unwrap()
        .join(".workspaces.json.ws-tmp-4194304");
    std::fs::write(&foreign, b"another writer's").unwrap();
    let (checks, tries) = (Cell::new(0), Cell::new(0));
    let why = registry::record_at(
        &file,
        "alpha-0a1b2c",
        "/alpha",
        WHEN,
        &|_| {
            checks.set(checks.get() + 1);
            Ok(())
        },
        &mut |attempt| {
            tries.set(attempt);
            other_writer(&file, &format!("other-{attempt}"));
        },
    )
    .unwrap_err();
    assert!(
        why.contains("kept being changed") && why.contains("nothing was opened"),
        "{why}"
    );
    assert_eq!((checks.get(), tries.get()), (3, 3));
    // The file is the last other writer's, whole: this writer's entry is not in it, and
    // none of theirs was lost.
    let registry = registry::load(&file).unwrap().unwrap();
    assert_eq!(
        registry.names().collect::<Vec<_>>(),
        ["seed-000000", "other-1", "other-2", "other-3"]
    );
    assert_eq!(
        left_in(file.parent().unwrap()),
        [".workspaces.json.ws-tmp-4194304", "workspaces.json"]
    );
    assert_eq!(std::fs::read(&foreign).unwrap(), b"another writer's");

    // A check that refuses stops it before anything is written.
    let before = std::fs::read(&file).unwrap();
    let why = registry::record_at(
        &file,
        "alpha-0a1b2c",
        "/alpha",
        WHEN,
        &|_| Err("the caller said no".to_string()),
        &mut |_| panic!("a replacement was prepared"),
    )
    .unwrap_err();
    assert_eq!(why, "the caller said no");
    assert_eq!(std::fs::read(&file).unwrap(), before);

    // A registry that turns unreadable between two tries is refused, not replaced.
    let why = registry::record_at(
        &file,
        "alpha-0a1b2c",
        "/alpha",
        WHEN,
        &|_| Ok(()),
        &mut |_| {
            std::fs::write(&file, b"{\"version\": 9, \"workspaces\": {}}\n").unwrap();
        },
    )
    .unwrap_err();
    assert!(why.contains("version 9"), "{why}");
    assert_eq!(
        std::fs::read(&file).unwrap(),
        b"{\"version\": 9, \"workspaces\": {}}\n"
    );
}

/// A writer process of this test's: waited for under a limit, ended by its own handle.
fn finish(mut child: std::process::Child) -> (bool, String) {
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        match child.try_wait().unwrap() {
            Some(status) => {
                let mut err = String::new();
                if let Some(mut pipe) = child.stderr.take() {
                    use std::io::Read;
                    let _ = pipe.read_to_string(&mut err);
                }
                return (status.success(), err);
            }
            None if Instant::now() > deadline => {
                let _ = child.kill();
                let _ = child.wait();
                panic!("a registry writer did not finish in 60 s");
            }
            None => std::thread::sleep(Duration::from_millis(5)),
        }
    }
}

fn rust_writer(file: &Path, n: usize) -> std::process::Child {
    Command::new(STORE)
        .arg(file)
        .args([
            "-",
            "registry",
            &format!("rust{n}-00000{n}"),
            &format!("/rust/{n}"),
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap()
}

const SEED: &str = "{\n \"version\": 1,\n \"workspaces\": {\n  \"seed-000000\": {\n   \"path\": \"/seed\",\n   \"opened\": \"2026-01-01T00:00:00+00:00\"\n  }\n }\n}\n";

/// What a round of writers left: (entries that are not the seed, temporary files).
fn after_a_round(file: &Path) -> (Vec<String>, usize) {
    let registry = registry::load(file)
        .unwrap_or_else(|why| panic!("the file is not whole: {why}"))
        .expect("the file is there");
    assert_eq!(
        registry.path_of("seed-000000"),
        Some(Some("/seed")),
        "the earlier entry is gone"
    );
    // What the Rust reads, the Python's reader reads: it is strict JSON.
    let text = std::fs::read_to_string(file).unwrap();
    serde_json::from_str::<serde_json::Value>(&text).unwrap();
    let names: Vec<String> = registry
        .names()
        .filter(|name| *name != "seed-000000")
        .map(str::to_string)
        .collect();
    let temporary = left_in(file.parent().unwrap())
        .iter()
        .filter(|name| name.contains(".ws-tmp-"))
        .count();
    (names, temporary)
}

/// Rust writers started in the same instant, each a process. Held: the file is always
/// whole, the entry that was there stays, no temporary file is left, and nothing is in
/// the file that no writer wrote. NOT held, because it is not true: that every writer's
/// entry is there. Writers that start together prepare together and look together, each
/// sees the file unchanged, and the last rename wins: the count is printed, and it is
/// large (more than half, measured). That is the limit of looking without a lock, and it
/// is stated in `registry.rs`; the case the look does catch (a writer arriving while
/// this one works) is held exactly by the two tests above.
#[test]
fn rust_writers_at_the_same_moment() {
    for (at_once, rounds) in [(2, 20), (4, 15)] {
        rust_writers(at_once, rounds);
    }
}

fn rust_writers(at_once: usize, rounds: usize) {
    let (_world, file) = scratch("rust-writers");
    let (mut recorded, mut gave_up, mut lost) = (0, 0, 0);
    for _ in 0..rounds {
        std::fs::write(&file, SEED).unwrap();
        let writers: Vec<_> = (0..at_once).map(|n| rust_writer(&file, n)).collect();
        let mut said_recorded = Vec::new();
        for (n, writer) in writers.into_iter().enumerate() {
            let (ok, err) = finish(writer);
            if ok {
                said_recorded.push(format!("rust{n}-00000{n}"));
            } else {
                assert!(err.contains("kept being changed"), "{err}");
                gave_up += 1;
            }
        }
        let (names, temporary) = after_a_round(&file);
        assert_eq!(temporary, 0, "a temporary file was left");
        // Nothing is there that no writer wrote.
        assert!(
            names.iter().all(|name| said_recorded.contains(name)),
            "{names:?}"
        );
        recorded += said_recorded.len();
        lost += said_recorded
            .iter()
            .filter(|name| !names.contains(name))
            .count();
    }
    println!(
        "registry: {at_once} Rust writers at once, {rounds} rounds: {recorded} said recorded, \
         {lost} of those not there afterwards (started in the same instant, they look at \
         the same instant), {gave_up} gave up after three tries"
    );
    assert!(recorded > 0);
}

/// One Rust writer and one Python writer at the same moment (the Python's `remember` by
/// itself, in the test's own state directory). The Python looks at nothing before it
/// replaces: a Rust entry can be lost to it, and is counted. Held: the file is whole and
/// read by both, and the earlier entry stays.
#[test]
fn a_rust_writer_and_a_python_writer_at_the_same_moment() {
    let Some(python) = python() else {
        eprintln!("no Python: the mixed writers were not run");
        return;
    };
    let (world, file) = scratch("mixed-writers");
    let project = world.root.join("home").join("p");
    std::fs::create_dir_all(&project).unwrap();
    let one = "import sys; sys.path.insert(0, sys.argv[1]); from pathlib import Path; \
               from wslib import workspace; workspace.remember(workspace.describe(Path(sys.argv[2])))";
    let (mut rust_lost, mut python_lost, mut rust_gave_up, mut python_failed) = (0, 0, 0, 0);
    let rounds = 25;
    for round in 0..rounds {
        std::fs::write(&file, SEED).unwrap();
        let spawn_python = || {
            Command::new(&python)
                .arg("-c")
                .arg(one)
                .arg(world.ws_py().parent().unwrap())
                .arg(&project)
                .env("WS_STATE_DIR", file.parent().unwrap())
                .env("HOME", world.home())
                .env("USERPROFILE", world.home())
                .env("PYTHONDONTWRITEBYTECODE", "1")
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::piped())
                .spawn()
                .unwrap()
        };
        // Who starts first alternates.
        let (rust, py) = if round % 2 == 0 {
            let rust = rust_writer(&file, 1);
            (rust, spawn_python())
        } else {
            let py = spawn_python();
            (rust_writer(&file, 1), py)
        };
        let (rust_ok, rust_err) = finish(rust);
        let (python_ok, python_err) = finish(py);
        if !rust_ok {
            assert!(rust_err.contains("kept being changed"), "{rust_err}");
            rust_gave_up += 1;
        }
        if !python_ok {
            // (On Windows the Python's replace can be refused: step 0's measurement.)
            if cfg!(unix) {
                panic!("{python_err}");
            }
            python_failed += 1;
        }
        let (names, temporary) = after_a_round(&file);
        if cfg!(unix) {
            assert_eq!(temporary, 0);
        }
        for stray in left_in(file.parent().unwrap()) {
            if stray.contains(".ws-tmp-") {
                std::fs::remove_file(file.parent().unwrap().join(stray)).unwrap();
            }
        }
        let has = |prefix: &str| names.iter().any(|name| name.starts_with(prefix));
        if rust_ok && !has("rust1-") {
            rust_lost += 1;
        }
        if python_ok && !has("p-") {
            python_lost += 1;
        }
    }
    println!(
        "registry: one Rust and one Python writer at once, {rounds} rounds: the Rust's \
         entry lost {rust_lost} (to the Python, which replaces without looking), the \
         Python's lost {python_lost} (the Rust's check-to-rename instant), the Rust gave up \
         {rust_gave_up}, the Python failed {python_failed}"
    );
}

/// A file the Python wrote is read by the Rust and the reverse, entry for entry.
#[test]
fn each_reads_what_the_other_wrote() {
    let Some(python) = python() else { return };
    let (world, file) = scratch("both-ways");
    record(&file, "rust-0a1b2c", "/r/caf\u{e9} \u{1f600}").unwrap();
    let project = world.root.join("home").join("p");
    std::fs::create_dir_all(&project).unwrap();
    let one = "import sys, json; sys.path.insert(0, sys.argv[1]); from pathlib import Path; \
               from wslib import workspace; workspace.remember(workspace.describe(Path(sys.argv[2]))); \
               print(json.dumps(workspace.load_registry()))";
    let out = Command::new(&python)
        .arg("-c")
        .arg(one)
        .arg(world.ws_py().parent().unwrap())
        .arg(&project)
        .env("WS_STATE_DIR", file.parent().unwrap())
        .env("HOME", world.home())
        .env("USERPROFILE", world.home())
        .env("PYTHONDONTWRITEBYTECODE", "1")
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let theirs: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(theirs["rust-0a1b2c"]["path"], "/r/caf\u{e9} \u{1f600}");
    assert_eq!(theirs["rust-0a1b2c"]["opened"], WHEN);
    let registry = registry::load(&file).unwrap().unwrap();
    let names: Vec<&str> = registry.names().collect();
    assert_eq!(names.len(), 2);
    assert_eq!(names[0], "rust-0a1b2c");
    assert!(names[1].starts_with("p-"));
    // And the Rust writes over the Python's file without changing the Python's entry.
    let before = std::fs::read_to_string(&file).unwrap();
    record(&file, "rust-0a1b2c", "/r/caf\u{e9} \u{1f600}").unwrap();
    assert_eq!(std::fs::read_to_string(&file).unwrap(), before);
}

/// The boundary for a Windows path's identity, as text (the same on every system).
#[test]
fn a_windows_path_is_opened_only_where_its_name_is_established() {
    let ok = |asked: Option<&str>, resolved: &str| {
        identity::windows_boundary(asked, resolved, r"C:\Users\u", Drive::Local)
    };
    // Established: a local drive path, however it was spelled when asked for.
    for (asked, resolved) in [
        (None, r"C:\Users\u\projects\alpha"),
        (
            Some(r"C:\Users\u\projects\alpha"),
            r"C:\Users\u\projects\alpha",
        ),
        (
            Some(r"c:\users\U\PROJECTS\alpha"),
            r"C:\Users\u\projects\alpha",
        ),
        (
            Some("C:/Users/u/projects/alpha/"),
            r"C:\Users\u\projects\alpha",
        ),
        (Some(r"projects\alpha"), r"C:\Users\u\projects\alpha"),
        (Some("."), r"C:\Users\u\projects\alpha"),
        (
            Some(r"C:\Users\u\projects\jn"),
            r"C:\Users\u\projects\alpha",
        ),
        (
            Some(r"C:\Users\U~1\PROJEC~1\alpha"),
            r"C:\Users\u\projects\alpha",
        ),
        (Some(r"D:\x"), r"D:\x"),
    ] {
        assert_eq!(ok(asked, resolved), Ok(()), "{asked:?} {resolved}");
    }
    let refused = |asked: Option<&str>, resolved: &str, here: &str, drive: Drive, word: &str| {
        let why = identity::windows_boundary(asked, resolved, here, drive)
            .expect_err(&format!("{asked:?} {resolved} was accepted"));
        assert!(why.contains(word), "{asked:?} {resolved}: {why}");
    };
    let here = r"C:\Users\u";
    // The form asked for, even where resolution would give an ordinary path.
    refused(
        Some(r"\\?\C:\Users\u\projects\alpha"),
        r"C:\Users\u\projects\alpha",
        here,
        Drive::Local,
        "extended form",
    );
    refused(
        Some("//?/C:/Users/u/projects/alpha"),
        r"C:\Users\u\projects\alpha",
        here,
        Drive::Local,
        "extended form",
    );
    refused(
        Some(r"\\.\C:\x"),
        r"C:\x",
        here,
        Drive::Local,
        "extended form",
    );
    refused(
        Some(r"projects\alpha"),
        r"C:\Users\u\projects\alpha",
        r"\\?\C:\Users\u",
        Drive::Local,
        "relative path",
    );
    // What it resolves to.
    refused(
        Some(r"Z:\proj"),
        r"\\server\share\proj",
        here,
        Drive::Local,
        "not a path on a drive",
    );
    refused(
        Some(r"\\server\share\proj"),
        r"\\server\share\proj",
        here,
        Drive::Local,
        "not a path on a drive",
    );
    refused(
        None,
        r"\\?\UNC\server\share\proj",
        here,
        Drive::Local,
        "not a path on a drive",
    );
    refused(
        None,
        r"\\?\Volume{1b3b1146-4076-11e1-84aa-806e6f6e6963}\x",
        here,
        Drive::Local,
        "not a path on a drive",
    );
    refused(
        Some("nul"),
        r"\\.\nul",
        here,
        Drive::Local,
        "not a path on a drive",
    );
    refused(
        None,
        r"\\?\C:\long",
        here,
        Drive::Local,
        "not a path on a drive",
    );
    refused(
        None,
        "C:relative",
        here,
        Drive::Local,
        "not a path on a drive",
    );
    refused(
        None,
        "/unix/path",
        here,
        Drive::Local,
        "not a path on a drive",
    );
    // The drive.
    refused(
        None,
        r"Z:\proj",
        here,
        Drive::Remote,
        "network or redirected drive",
    );
    refused(None, r"Q:\proj", here, Drive::Unknown, "could not be read");
    // The length, in UTF-16 units: 259 is in, 260 is out, and a character outside the
    // BMP is two.
    let of = |units: usize, tail: &str| {
        let tail_units = tail.encode_utf16().count();
        format!(r"C:\{}{tail}", "c".repeat(units - 3 - tail_units))
    };
    assert_eq!(of(259, "").encode_utf16().count(), 259);
    assert_eq!(ok(None, &of(259, "")), Ok(()));
    assert_eq!(ok(None, &of(259, "\u{1f600}")), Ok(()));
    refused(None, &of(260, ""), here, Drive::Local, "260 UTF-16 units");
    // 259 characters, 260 units: out (the released 0.1.15 counted characters here).
    let astral = of(260, "\u{1f600}");
    assert_eq!(
        (astral.chars().count(), astral.encode_utf16().count()),
        (259, 260)
    );
    refused(None, &astral, here, Drive::Local, "260 UTF-16 units");
    refused(None, &of(400, ""), here, Drive::Local, "400 UTF-16 units");
}

/// Unix: every path has its name; what cannot be done with one that is not UTF-8 is
/// record it (H5).
#[cfg(unix)]
#[test]
fn a_path_that_is_not_utf8_is_not_opened_as_a_workspace() {
    use std::os::unix::ffi::OsStringExt;
    let odd = PathBuf::from(std::ffi::OsString::from_vec(
        b"/home/u/caf\xe9-latin1".to_vec(),
    ));
    let why = identity::established(None, &odd).unwrap_err();
    assert!(why.contains("cannot be recorded faithfully"), "{why}");
    assert_eq!(
        identity::established(None, Path::new("/home/u/caf\u{e9} \u{1f600}")),
        Ok(())
    );
    assert_eq!(
        identity::established(
            Some(std::ffi::OsStr::new("../x y")),
            Path::new("/home/u/x y")
        ),
        Ok(())
    );
}

/// Windows: the system's own word on a drive, for this machine's system drive (nothing
/// on a drive is opened, and no other drive is asked about).
#[cfg(windows)]
#[test]
fn the_system_drive_is_this_machines_own() {
    let root = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".to_string()) + "\\";
    assert_eq!(identity::drive_of(&root), Drive::Local);
    // A letter with nothing behind it is not taken for local.
    assert_ne!(identity::drive_of("1:\\"), Drive::Local);
    let world = World::build("registry", "boundary", &|_| {});
    let project = world.root.join("home").join("projects").join("alpha");
    std::fs::create_dir_all(&project).unwrap();
    assert_eq!(identity::established(None, &project), Ok(()));
    let extended = format!(r"\\?\{}", project.display());
    assert!(identity::established(Some(std::ffi::OsStr::new(&extended)), &project).is_err());
}
