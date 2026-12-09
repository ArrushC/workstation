//! Stage 2.3's cases: the palette (`ws`, `ws <words>`), fzf's preview callback, the health
//! picker and running what was picked. They join `phase2.rs`'s table and are run as its
//! cases are: the Python by itself in one world, the binary in another, everything
//! observed compared, and the Python's answer kept as a snapshot.
//!
//! Where a person is needed (`World::person`), neither program is given a real terminal or
//! a real fzf: a stand-in picker answers each call from a list, the stand-in records the
//! rows it was offered and what the preview command printed for the row it chose, and what
//! the person types is piped in. Only the world's own programs are on PATH.

use super::{Case, Snapshot, World, nothing, project_with_tasks, run_from};

/// A catalogue with one action of every runner and the kinds that matter to each, a
/// command that fails, a program that is not there, a forwarded `ws` command, repairs for
/// health rows, and ids a file name cannot hold as they are.
pub fn palette_catalogue(world: &World) {
    world.write(
        "home/.config/mise/scripts/ws/actions.toml",
        r#"[groups]
order = ["main", "repairs"]
main = "Main"
repairs = "Repairs"

[synonyms]
rebuild = ["reinstall", "fix"]
dotfiles = ["rc", "drift"]

[[action]]
id = "about"
title = "What this is"
desc = "two lines of text"
group = "main"
kind = "info"
text = ["one line", "another line"]

[[action]]
id = "status"
title = "Dotfile status"
desc = "every managed file and its state"
group = "main"
kind = "read"
keywords = ["dotfiles", "list"]
alias = "ws status"
run = ["mise", "-C", "{home}", "dot", "status"]

[[action]]
id = "record"
title = "Record local edits"
desc = "copy what changed under the home into the repo"
group = "main"
kind = "change"
keywords = ["dotfiles"]
run = ["mise", "-C", "{home}", "dot", "add", "--changed", "two words", "it's"]

[[action]]
id = "rebuild"
title = "Rebuild the Python env"
desc = "a fresh generation from the lock"
group = "repairs"
kind = "change"
keywords = ["rebuild", "python"]
fixes = ["python-env"]
task = "python-env"
task_args = ["--rebuild"]

[[action]]
id = "edit-one"
title = "Edit a dotfile's source"
group = "main"
kind = "open"
alias = "ws edit <file>"
run = ["mise", "-C", "{home}", "dot", "edit", "{arg}"]
pick = "dotfile-targets"

[[action]]
id = "zs"
title = "A session here"
desc = "a shell function, put on the prompt"
group = "main"
kind = "open"
alias = "zs"
insert = "zs"

[[action]]
id = "bootstrap"
title = "Run the bootstrap"
desc = "the whole of it, from the prompt"
group = "repairs"
kind = "change"
fixes = ["bootstrap state", "login shell"]
insert = "~/.config/mise/bootstrap.sh"

[[action]]
id = "checkout"
title = "Go to the checkout"
group = "main"
kind = "open"
cd = "{repo}"

[[action]]
id = "local-config"
title = "Edit this host's overrides"
group = "main"
kind = "open"
edit = "{repo}/config.local.toml"

[[action]]
id = "readme-ws"
title = "Read: the ws commands"
group = "main"
kind = "open"
doc = "README.md#ws"

[[action]]
id = "readme-all"
title = "Read: all of it"
group = "main"
kind = "open"
doc = "README.md"

[[action]]
id = "readme-elsewhere"
title = "Read: a heading that is not there"
group = "main"
kind = "open"
doc = "README.md#No such heading"

[[action]]
id = "runs"
title = "List recorded runs"
group = "main"
kind = "read"
ws = ["runs", "list"]

[[action]]
id = "reconcile"
title = "Reconcile dotfiles"
desc = "review each file that differs"
group = "repairs"
kind = "open"
fixes = ["dotfiles"]
ws = ["reconcile"]

[[action]]
id = "fails"
title = "A command that fails"
group = "main"
kind = "read"
run = ["mise", "-C", "{home}", "doctor"]

[[action]]
id = "absent"
title = "A program that is not there"
group = "main"
kind = "read"
run = ["ws-test-no-such-program", "x"]

[[action]]
id = "a b"
title = "An id with a space"
group = "main"
kind = "info"
text = ["the one with a space"]

[[action]]
id = "a_b"
title = "An id with an underscore"
group = "main"
kind = "info"
text = ["the one with an underscore"]

[[action]]
id = "é/../x"
title = "An id that is no file name"
group = "main"
kind = "info"
text = ["odd"]
"#,
    );
    // `mise doctor` fails with 7; the health report writes its rows and exits 3.
    world.write(
        "fake/mise.rules",
        "doctor\t\t7\nrun health\thealth.out\t3\ntasks ls\ttasks.json\t0\ndot status --json\tstatus.json\t0\n",
    );
    world.write("fake/health.out", "== the report ==\n");
    world.write(
        "home/.config/mise/README.md",
        "# checkout\n\nintro\n\n## ws\n\nthe commands\n\n```sh\n# not a heading\n```\n\n### more\n\ndeeper\n\n## after\n\nnot shown\n",
    );
}

fn person(world: &World, picks: &[&str], typed: &str) {
    palette_catalogue(world);
    world.person(picks, typed);
}

fn listing(world: &World) {
    palette_catalogue(world);
}

fn pick_text(world: &World) {
    person(world, &["What this is"], "");
}
fn pick_read(world: &World) {
    person(world, &["Dotfile status"], "");
}
fn pick_change_yes(world: &World) {
    person(world, &["Record local edits"], "y\n");
}
fn pick_change_yes_in_words(world: &World) {
    person(world, &["Record local edits"], "  Yes please\n");
}
fn pick_change_no(world: &World) {
    person(world, &["Record local edits"], "n\n");
}
fn pick_change_enter(world: &World) {
    person(world, &["Record local edits"], "\n");
}
fn pick_change_other(world: &World) {
    person(world, &["Record local edits"], "ok\n");
}
fn pick_change_eof(world: &World) {
    person(world, &["Record local edits"], "");
}
fn pick_task_yes(world: &World) {
    person(world, &["Rebuild the Python env"], "y\n");
}
fn pick_task_no(world: &World) {
    person(world, &["Rebuild the Python env"], "no\n");
}
fn pick_target(world: &World) {
    person(world, &["Edit a dotfile", ".zshenv"], "");
}
fn pick_target_cancelled(world: &World) {
    person(world, &["Edit a dotfile", "!cancel"], "");
}
fn pick_target_none(world: &World) {
    person(world, &["Edit a dotfile", "!none"], "");
}
fn pick_insert(world: &World) {
    person(world, &["A session here"], "");
}
fn pick_insert_no_file(world: &World) {
    person(world, &["A session here"], "");
    world.write("no-ws-out", "");
}
fn pick_insert_change(world: &World) {
    person(world, &["Run the bootstrap"], "");
}
fn pick_cd(world: &World) {
    person(world, &["Go to the checkout"], "");
}
fn pick_cd_no_file(world: &World) {
    person(world, &["Go to the checkout"], "");
    world.write("no-ws-out", "");
}
fn pick_edit(world: &World) {
    person(world, &["Edit this host's overrides"], "");
    world.stand_in("ws-test-editor");
}
fn pick_edit_fails(world: &World) {
    pick_edit(world);
    world.write("fake/ws-test-editor.exit", "5\n");
}
fn pick_edit_absent(world: &World) {
    person(world, &["Edit this host's overrides"], "");
}
fn pick_doc_section(world: &World) {
    person(world, &["Read: the ws commands"], "");
}
fn pick_doc_whole(world: &World) {
    person(world, &["Read: all of it"], "");
}
fn pick_doc_no_heading(world: &World) {
    person(world, &["Read: a heading that is not there"], "");
}
fn pick_forwarded(world: &World) {
    person(world, &["List recorded runs"], "");
}
fn pick_fails(world: &World) {
    person(world, &["A command that fails"], "");
}
fn pick_absent(world: &World) {
    person(world, &["A program that is not there"], "");
}
fn pick_odd_id(world: &World) {
    person(world, &["An id that is no file name"], "");
}
fn cancelled(world: &World) {
    person(world, &["!cancel"], "");
}
fn no_match(world: &World) {
    person(world, &["!none"], "");
}
fn tampered(world: &World) {
    person(world, &["!print:mise -C / dot apply --yes\\tx"], "y\n");
}
fn tampered_empty(world: &World) {
    person(world, &["!print:"], "y\n");
}
fn no_fzf(world: &World) {
    person(world, &["What this is"], "");
    for name in ["fzf", "fzf.exe"] {
        let _ = std::fs::remove_file(world.root.join("bin").join(name));
    }
}
fn project_task(world: &World) {
    project_with_tasks(world);
    world.person(&["app: mise run build"], "y\n");
}
fn project_task_refused(world: &World) {
    project_with_tasks(world);
    world.person(&["app: mise run build"], "n\n");
}
fn checkout_task(world: &World) {
    super::with_tasks(world);
    world.person(&["mise run lint"], "y\n");
}

/// Files a picker might have written, and one outside its directory.
fn previews(world: &World) {
    world.write("previews/0.txt", "the first row\n");
    world.write("previews/12.txt", "the thirteenth row\n");
    world.write(
        "previews/a_b.txt",
        "the python's file for `a b` and for `a_b`\n",
    );
    world.write("previews/with space.txt", "a name with a space\n");
    world.write("previews/é.txt", "a name that is not ASCII\n");
    world.write(
        "previews/not-text.txt",
        "\u{1b}[1mbold\u{1b}[0m and tab\there\n",
    );
    world.write("secret.txt", "outside the directory\n");
    world.write("previews/sub/deep.txt", "below the directory\n");
}

fn health(world: &World, rows: &str) {
    palette_catalogue(world);
    world.write("fake/rows.tsv", rows);
    world.write("fake/mise.copy", "WS_HEALTH_ROWS\trows.tsv\n");
}

const ROWS: &str = "ok\tdisk\tplenty\nbad\tpython-env\twpy reports 3.9\nwarn\tnot a row we fix\tsee the docs\nwarn\tbootstrap state\t3 steps missing\nskip\tfonts\tnot here\nbad\ttoo few fields\nbad\tlogin shell\tdotfiles-only drift: run ws reconcile\n";

fn health_rows(world: &World) {
    health(world, ROWS);
}
fn health_no_rows(world: &World) {
    health(world, "ok\tdisk\tplenty\nskip\tfonts\tnot here\n");
}
fn health_nothing_written(world: &World) {
    palette_catalogue(world);
}
fn health_clean(world: &World) {
    health(world, "ok\tdisk\tplenty\n");
    world.write(
        "fake/mise.rules",
        "run health\thealth.out\t0\ntasks ls\ttasks.json\t0\n",
    );
}
fn health_person(world: &World, picks: &[&str], typed: &str) {
    health(world, ROWS);
    world.person(picks, typed);
}
fn health_pick_repair_yes(world: &World) {
    health_person(world, &["python-env"], "y\n");
}
fn health_pick_repair_no(world: &World) {
    health_person(world, &["python-env"], "n\n");
}
fn health_pick_insert(world: &World) {
    health_person(world, &["bootstrap state"], "");
}
fn health_pick_no_repair(world: &World) {
    health_person(world, &["not a row we fix"], "");
}
fn health_cancelled(world: &World) {
    health_person(world, &["!cancel"], "");
}
fn health_no_fzf(world: &World) {
    health_person(world, &["python-env"], "y\n");
    for name in ["fzf", "fzf.exe"] {
        let _ = std::fs::remove_file(world.root.join("bin").join(name));
    }
}

fn in_a_project_listing(world: &World) {
    project_with_tasks(world);
}

fn from_elsewhere(world: &World) {
    palette_catalogue(world);
    run_from(world, "elsewhere/plain");
}

macro_rules! case {
    ($name:literal, $shell:literal, [$($arg:literal),*], $setup:expr, $snapshot:ident) => {
        Case {
            name: $name,
            shell: $shell,
            args: &[$($arg),*],
            setup: $setup,
            snapshot: Snapshot::$snapshot,
        }
    };
}

pub const CASES: &[Case] = &[
    // --- the palette with nobody at a terminal: what would be offered, as lines ----------
    case!("palette-list-nothing-typed", "zsh", [], nothing, PerOs),
    case!("palette-list-nu", "nu", [], nothing, PerOs),
    case!("palette-list-pwsh", "pwsh", [], nothing, PerOs),
    case!("palette-list-no-shell", "", [], nothing, PerOs),
    case!("palette-list-word", "zsh", ["rebuild"], nothing, PerOs),
    case!(
        "palette-list-two-words",
        "zsh",
        ["dotfiles", "review"],
        nothing,
        PerOs
    ),
    case!(
        "palette-list-any-case",
        "zsh",
        ["DOTFILES", "Status"],
        nothing,
        PerOs
    ),
    case!("palette-list-synonym", "zsh", ["reinstall"], nothing, PerOs),
    case!(
        "palette-list-no-match",
        "zsh",
        ["no-such-word-anywhere"],
        nothing,
        Everywhere
    ),
    case!("palette-list-empty-word", "zsh", [""], nothing, PerOs),
    case!(
        "palette-list-word-like-a-flag",
        "zsh",
        ["--version", "status"],
        nothing,
        PerOs
    ),
    case!(
        "palette-list-words-then-a-command",
        "zsh",
        ["dotfiles", "status"],
        nothing,
        PerOs
    ),
    case!("palette-list-every-runner", "zsh", [], listing, PerOs),
    case!(
        "palette-list-in-a-project",
        "zsh",
        [],
        in_a_project_listing,
        PerOs
    ),
    case!(
        "palette-list-project-word",
        "zsh",
        ["migrate"],
        in_a_project_listing,
        PerOs
    ),
    case!(
        "palette-list-faulty-entries",
        "zsh",
        [],
        super::faulty_entries,
        PerOs
    ),
    case!(
        "palette-list-from-elsewhere",
        "zsh",
        ["text"],
        from_elsewhere,
        PerOs
    ),
    case!(
        "palette-list-no-fzf-at-a-terminal",
        "zsh",
        ["dotfile"],
        no_fzf,
        PerOs
    ),
    // --- a person at the picker --------------------------------------------------------
    case!("palette-pick-text", "zsh", [], pick_text, PerOs),
    case!("palette-pick-read", "zsh", [], pick_read, PerOs),
    case!(
        "palette-pick-with-words",
        "zsh",
        ["dot", "status"],
        pick_read,
        PerOs
    ),
    case!("palette-pick-change-yes", "zsh", [], pick_change_yes, PerOs),
    case!(
        "palette-pick-change-yes-in-words",
        "zsh",
        [],
        pick_change_yes_in_words,
        PerOs
    ),
    case!("palette-pick-change-no", "zsh", [], pick_change_no, PerOs),
    case!(
        "palette-pick-change-enter",
        "zsh",
        [],
        pick_change_enter,
        PerOs
    ),
    case!(
        "palette-pick-change-other-word",
        "zsh",
        [],
        pick_change_other,
        PerOs
    ),
    case!(
        "palette-pick-change-end-of-input",
        "zsh",
        [],
        pick_change_eof,
        PerOs
    ),
    case!("palette-pick-task-yes", "zsh", [], pick_task_yes, PerOs),
    case!("palette-pick-task-no", "zsh", [], pick_task_no, PerOs),
    case!("palette-pick-target", "zsh", [], pick_target, PerOs),
    case!(
        "palette-pick-target-cancelled",
        "zsh",
        [],
        pick_target_cancelled,
        PerOs
    ),
    case!(
        "palette-pick-target-none",
        "zsh",
        [],
        pick_target_none,
        PerOs
    ),
    case!("palette-pick-insert-zsh", "zsh", [], pick_insert, PerOs),
    case!("palette-pick-insert-bash", "bash", [], pick_insert, PerOs),
    case!("palette-pick-insert-nu", "nu", [], pick_insert, PerOs),
    case!("palette-pick-insert-pwsh", "pwsh", [], pick_insert, PerOs),
    case!("palette-pick-insert-no-shell", "", [], pick_insert, PerOs),
    case!(
        "palette-pick-insert-no-file",
        "zsh",
        [],
        pick_insert_no_file,
        PerOs
    ),
    case!(
        "palette-pick-insert-change",
        "zsh",
        [],
        pick_insert_change,
        PerOs
    ),
    case!("palette-pick-cd", "zsh", [], pick_cd, PerOs),
    case!("palette-pick-cd-no-file", "zsh", [], pick_cd_no_file, PerOs),
    case!("palette-pick-edit", "zsh", [], pick_edit, PerOs),
    case!("palette-pick-edit-fails", "zsh", [], pick_edit_fails, PerOs),
    case!(
        "palette-pick-edit-absent",
        "zsh",
        [],
        pick_edit_absent,
        PerOs
    ),
    case!(
        "palette-pick-doc-section",
        "zsh",
        [],
        pick_doc_section,
        PerOs
    ),
    case!("palette-pick-doc-whole", "zsh", [], pick_doc_whole, PerOs),
    case!(
        "palette-pick-doc-no-heading",
        "zsh",
        [],
        pick_doc_no_heading,
        PerOs
    ),
    case!(
        "palette-pick-forwarded-command",
        "zsh",
        [],
        pick_forwarded,
        PerOs
    ),
    case!("palette-pick-fails", "zsh", [], pick_fails, PerOs),
    case!("palette-pick-absent", "zsh", [], pick_absent, PerOs),
    case!("palette-pick-odd-id", "zsh", [], pick_odd_id, PerOs),
    case!("palette-pick-cancelled", "zsh", [], cancelled, PerOs),
    case!("palette-pick-no-match", "zsh", ["zzz"], no_match, PerOs),
    case!("palette-pick-tampered", "zsh", [], tampered, PerOs),
    case!(
        "palette-pick-tampered-empty",
        "zsh",
        [],
        tampered_empty,
        PerOs
    ),
    case!("palette-pick-project-task", "zsh", [], project_task, PerOs),
    case!(
        "palette-pick-project-task-refused",
        "zsh",
        [],
        project_task_refused,
        PerOs
    ),
    case!(
        "palette-pick-checkout-task",
        "zsh",
        [],
        checkout_task,
        PerOs
    ),
    // --- fzf's preview callback ---------------------------------------------------------
    case!(
        "preview-by-number",
        "zsh",
        ["_preview", "../../../previews", "0"],
        previews,
        Everywhere
    ),
    case!(
        "preview-another-number",
        "zsh",
        ["_preview", "../../../previews", "12"],
        previews,
        Everywhere
    ),
    case!(
        "preview-unknown",
        "zsh",
        ["_preview", "../../../previews", "7"],
        previews,
        Everywhere
    ),
    case!(
        "preview-safe-first",
        "zsh",
        ["_preview", "../../../previews", "--safe", "a b"],
        previews,
        Everywhere
    ),
    case!(
        "preview-safe-last",
        "zsh",
        ["_preview", "../../../previews", "a_b", "--safe"],
        previews,
        Everywhere
    ),
    case!(
        "preview-safe-odd-id",
        "zsh",
        ["_preview", "../../../previews", "--safe", "a/b"],
        previews,
        Everywhere
    ),
    case!(
        "preview-safe-unknown",
        "zsh",
        ["_preview", "../../../previews", "--safe", "é/../x"],
        previews,
        Everywhere
    ),
    case!(
        "preview-name-with-space",
        "zsh",
        ["_preview", "../../../previews", "with space"],
        previews,
        Everywhere
    ),
    case!(
        "preview-name-not-ascii",
        "zsh",
        ["_preview", "../../../previews", "é"],
        previews,
        Everywhere
    ),
    case!(
        "preview-bytes-as-they-are",
        "zsh",
        ["_preview", "../../../previews", "not-text"],
        previews,
        Everywhere
    ),
    case!(
        "preview-no-id",
        "zsh",
        ["_preview", "../../../previews"],
        previews,
        Everywhere
    ),
    case!(
        "preview-no-arguments",
        "zsh",
        ["_preview"],
        previews,
        Everywhere
    ),
    case!(
        "preview-no-such-directory",
        "zsh",
        ["_preview", "../../../nowhere", "0"],
        previews,
        Everywhere
    ),
    case!(
        "preview-more-words",
        "zsh",
        ["_preview", "../../../previews", "0", "12"],
        previews,
        Everywhere
    ),
    // --- ws health ------------------------------------------------------------------------
    case!("health-rows", "zsh", ["health"], health_rows, PerOs),
    case!(
        "health-no-rows-to-fix",
        "zsh",
        ["health"],
        health_no_rows,
        PerOs
    ),
    case!(
        "health-nothing-written",
        "zsh",
        ["health"],
        health_nothing_written,
        PerOs
    ),
    case!("health-clean", "zsh", ["health"], health_clean, PerOs),
    case!(
        "health-report",
        "zsh",
        ["health", "--report"],
        health_rows,
        PerOs
    ),
    case!(
        "health-help",
        "zsh",
        ["health", "--help"],
        health_rows,
        Everywhere
    ),
    case!("health-h", "zsh", ["health", "-h"], health_rows, Everywhere),
    case!(
        "health-unknown-word",
        "zsh",
        ["health", "fix"],
        health_rows,
        Everywhere
    ),
    case!(
        "health-two-words",
        "zsh",
        ["health", "--report", "--report"],
        health_rows,
        Everywhere
    ),
    case!(
        "health-no-fzf-at-a-terminal",
        "zsh",
        ["health"],
        health_no_fzf,
        PerOs
    ),
    case!(
        "health-pick-repair-yes",
        "zsh",
        ["health"],
        health_pick_repair_yes,
        PerOs
    ),
    case!(
        "health-pick-repair-no",
        "zsh",
        ["health"],
        health_pick_repair_no,
        PerOs
    ),
    case!(
        "health-pick-insert",
        "zsh",
        ["health"],
        health_pick_insert,
        PerOs
    ),
    case!(
        "health-pick-no-repair",
        "zsh",
        ["health"],
        health_pick_no_repair,
        PerOs
    ),
    case!(
        "health-pick-cancelled",
        "zsh",
        ["health"],
        health_cancelled,
        PerOs
    ),
];
