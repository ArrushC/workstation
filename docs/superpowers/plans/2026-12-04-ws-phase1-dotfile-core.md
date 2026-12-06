# ws Phase 1: Real Executable and Dotfile Core Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Replace the placeholder with the real `ws` executable, port the dotfile core (baseline, backups, status, apply, reconcile) to it with unchanged behaviour and state, and switch the hooks and the four shell wrappers to it in steps that never leave a workstation with an incomplete CLI.

**Architecture:** The binary is complete from its first pinned release because every command it has not ported is forwarded to the existing Python. Commands are ported behind that forwarder one PR at a time and compared against Python on the same inputs. Activation is three separate, observable steps: pin merged (binary installed, nothing uses it), hooks switched, wrappers switched. The ported Python is deleted only after the last step.

**Tech Stack:** Rust 1.100.1 (edition 2024); `clap`, `serde`, `serde_json`, `toml`, `sha2`, `anyhow`, `similar`; standard-library file locks; git, mise and fzf as child processes; the existing Python test suite as a black-box oracle.

**Spec:** `docs/superpowers/specs/2026-12-04-ws-rust-design.md` (sections 5, 6, 7, 8.5, 10, 11, 14) and `docs/superpowers/specs/2026-12-04-ws-phase0-evidence.md` (limitations and deferred findings).

## Scope

In: everything the design's phase table lists for phase 1.

Out, and staying out: the palette, help, completion, `open`, `resume`, `runs`, `bench`, `backup`, `services`, `debug`, health (phase 2 and 5); dependency environments and the settings merge (phase 3); `ws bootstrap`, the real `ws update`, the provisioning lock, handover, rollback and last-good pairs (phase 4); `wsdev lint` and the shared zsh/bash file (phase 6); the bumper (phase 7).

## Global Constraints

- `main` works after every merge. A workstation that runs `ws update` at any commit ends with a working `ws`.
- No placeholder release (`ws-v0.0.x`) is ever pinned. The pin floor is `0.1.0`.
- CLI contracts are unchanged for every ported command: arguments, stdout, exit codes, the `WS_OUT` lines (`cd\t<path>`, `insert\t<command>`), the strings `backed up N local edit(s)` and `pre-apply backup: nothing to back up`. The one deliberate change is the pre-apply backup failing closed (design 5.4).
- State is unchanged and byte-compatible while Python and Rust can both write it: `dotfiles/baseline.json` (version 1, sorted keys, indent 1, ASCII-escaped, mode 0600), `dotfiles/blobs/<sha256>` (0600), `dotfiles/baseline.lock`, backup sets `dotfiles/backups/<YYYYmmdd-HHMMSS>-<reason>[-N]/{home,repo,abs}/…` with `MANIFEST.tsv` (`original\tbackup\twhy\tmode`) and `.seen`, directories 0700, 50 sets kept. No migration code. No user file is rewritten except by the command that is asked to.
- File content is bytes end to end; nothing is decoded to text except for display.
- No user lookup through libc: the home directory comes from `HOME` (Unix) or `USERPROFILE` (Windows) and its absence is an error; `std::env::home_dir` is banned by clippy (`disallowed-methods`).
- Every mise call is `mise -C <home>` with an argument vector. No shell interpolation.
- A binary older than the checkout's pin refuses repo-processing commands and names `mise -C ~ run update`; it still runs `update`. A `-dev` build never refuses.
- Dispatch between the two implementations has one rule and one list. The binary runs the commands on its `NATIVE` list and hands every other command to Python, telling it that list as it does (`WS_NATIVE`). Python hands back exactly the commands the binary that started it named, and nothing else. So what goes back is always something that binary really runs, whichever versions of the binary and the checkout meet, and a command changes hands at most once per process. *(Amended at stage 2: the first form kept a second, static list in Python; an older released binary beside a newer checkout would then have been handed a command it could only forward again. Found in review, before anything was pinned.)* `update`, `apply`, `baseline`, `reconcile`, `status`, `diff`, `edit`, `record`, `check-repo` are never forwarded.
- Exit codes: `ws apply` keeps its contract (every stop or refusal is 1; otherwise mise's code). `ws baseline snapshot` keeps its contract (0, or 3 to stop the apply; 2 for an unknown action). The approved change (design 5.4) alters *when* they stop, never which code a stop uses.
- The only place that turns mise's lock mode off for Rust is the task `rust-toolchain`. It is never run by a hook, a bootstrap or an update.
- Tests never touch the real home, real logind, dnf, the real herdr core or a real engine. Host checks by the owner run against a scratch `WS_STATE_DIR` and are read-only on the real home.
- Evidence is labelled `verified`, `from documentation` or `not testable here`, in `docs/superpowers/specs/2026-12-0x-ws-phase1-evidence.md`.
- PR workflow; the owner merges; push every commit; a change to a release input carries a version bump. Unrelated working-tree changes are left alone.

## Decisions that refine the design (applied to the design document in stage 1)

1. **The active pointer is written by a `post-tools` hook** (`ws activate`) in phases 1 to 3, because until phase 4 no `ws` process owns a whole update. It is the pinned binary, which always matches the checkout that pinned it: the hook runs `ws activate` from the exact mise-installed version (`<mise where>/ws activate`), never from the active link or copy, and `ws activate` refuses a binary whose version is not the pin. On Linux the pointer is a link to that binary; on Windows a verified copy of it (0.1.7; owner's decision). Phase 4 moves the write to the end of `ws update`.
2. **Wrappers have no Python fallback.** If the pointer is missing they print one line naming `mise -C ~ run update` and return 127. Hooks never depend on the pointer: they resolve the binary through mise.
3. **Phase 1 adds no provisioning lock.** Concurrency is what it is today (the baseline lock; backup sets claimed by `mkdir`). The lock arrives with handover in phase 4.
4. **The pin floor** (`0.1.0`) lives in `scripts/ws-pin.sh` and its test; the install check refuses a tree that pins anything lower.
5. **Python reaches a ported command through one choke point.** `cli.main` is where every Python dispatch ends, including the palette's `ws` actions (`palette.py:161` calls it in-process). From stage 1 it starts with: a command on `NATIVE` is run by the binary (`core.native(argv)`: the path in `WS_SELF`, else the active pointer) and its exit code returned. Until stage 9 this applies only when `WS_SELF` is set, that is, when Python was itself started by the binary; a shell wrapper that still calls `ws.py` directly keeps the Python implementation. From stage 9.1 it applies always, which is the bridge for shells opened before the wrappers changed.
6. **Pin PRs are drafts with a failing check until the owner approves production.** `scripts/ws-pin.sh` carries `PRODUCTION=0`. While it is 0 the workflow opens the pin PR as a draft titled `[not for merge] …` and `ws-compat.yml`'s `production-pin` job fails on it with the reason. The stage 7.2 PR sets it to 1, and is opened only after the owner's explicit approval of the first production pin. GitHub does not merge a draft, so two things must be changed on purpose before a pin can land.
7. **Stand-in programs for Rust tests are one small Rust binary** copied under each name it must play (`mise`, `git`, `fzf`), so the same tests run on Windows.

## Review Focus

1. **A file changes between the check and the write** (the user saves in an editor while a prompt waits). Expected: the action is refused and nothing is written. Pinned in stages 5 and 6 (`a_file_changed_between_planning_and_execution` and neighbours).
2. **Python and Rust write the baseline store at the same time** (between activation steps both exist). Expected: no lost update, no damaged index. Pinned in stage 3 (the four lock interoperability tests and `mixed_writers_lose_nothing`).
3. **A dotfile with bytes that are not UTF-8, or CRLF line endings.** Expected: recorded, diffed, merged and backed up byte for byte. Pinned in stages 3 and 4 (`non_utf8_content_round_trips`, `crlf_lines_survive`).
4. **The pre-apply check cannot run** (mise fails, binary missing, state directory unwritable). Expected: the apply stops with exit 3 and a message that says how to fix it; `WS_NO_BACKUP=1` proceeds with a warning. Pinned in stages 4, 5 and 8.
5. **`ws` is run from a project directory whose own mise config differs, or over SSH without a login shell.** Expected: the pointer's binary runs and manages the home checkout. Pinned in stage 9 (resolution tests).

---

## Stage 1: the real executable, as a forwarder (one PR, release 0.1.0)

Nothing on any host changes. Afterwards the release holds a binary named `ws` that behaves exactly like the Python CLI because it runs it.

### Task 1.1: rename and forward

**Files:**
- Modify: `crates/ws/Cargo.toml` (version `0.1.0`, `[[bin]] name = "ws"`, dependencies `clap`, `anyhow`), `crates/ws/src/main.rs`, `crates/ws/tests/cli.rs`
- Create: `crates/ws/src/cli.rs`, `crates/ws/src/forward.rs`, `crates/ws/src/core/mod.rs`, `crates/ws/src/core/paths.rs`, `crates/ws/src/core/process.rs`, `crates/ws/src/version.rs`
- Modify: `scripts/ws/wslib/core.py` (`self_argv` honours `WS_SELF`; new `native(argv) -> int`), `scripts/ws/wslib/cli.py` (`NATIVE = ()` and the choke point at the top of `main`), `scripts/ws/tests/test_commands.py`
- Create: `crates/wsfake/` (the stand-in test binary), `clippy.toml` (`disallowed-methods = ["std::env::home_dir"]`)

**Interfaces:**
- Produces: `core::paths::{home() -> Result<PathBuf>, repo() -> PathBuf, state_dir() -> PathBuf, config_dir() -> PathBuf}` honouring `WS_REPO`, `WS_STATE_DIR`, `WS_CONFIG_DIR`, `XDG_STATE_HOME`, `XDG_CONFIG_HOME`, `LOCALAPPDATA` exactly as `wslib/core.py:33-43` does.
- Produces: `core::process::{run(argv, opts) -> Result<Output>, mise_argv(args) -> Vec<OsString>}`; a missing program is exit 127, a timeout 124 (as `core.run`).
- Produces: `forward::FORWARDED: &[&str]` (every command name in `wslib/cli.py`'s dispatch, plus the bare palette) and `forward::to_python(args) -> ExitCode`. It finds Python as the shells do today (`mise -C <home> which python3`, then `python3`), sets `WS_SELF` to its own path, passes stdin/stdout/stderr and `WS_OUT`/`WS_SHELL` through, and returns the child's exit code (a signal death as 128+N).
- Produces: `version::{current() -> Version, is_dev() -> bool, pinned(repo) -> Option<Version>}` (the pin read from `config.toml`'s tool line).
- Produces: `ws --version` prints `ws <version>[-dev] (<commit>)`.

- [ ] **Step 1: failing tests** in `crates/ws/tests/cli.rs` (replace the placeholder's): `binary_is_named_ws`; `version_line_shape` (`ws 0.1.0-dev (`); `every_python_command_is_forwarded` (reads the command names out of `scripts/ws/wslib/cli.py` and asserts each is in `FORWARDED`, so a command added to Python later cannot be missed); `forwarding_passes_arguments_and_exit_code` (stand-in Python that prints its argv and exits 7); `forwarding_sets_ws_self`; `forwarding_without_python_says_so_and_exits_127`; `home_unset_is_an_error_not_a_lookup` (run with `HOME` removed); `forwarded_and_native_partition_the_commands` (reads `NATIVE` out of `cli.py` and compares with `FORWARDED`: disjoint, union is every command; it runs at every stage, so moving a name on one side only fails the build); `a_dispatch_chain_deeper_than_eight_is_refused` (a tripwire, with an env counter each hop increments). Python side, in `test_commands.py`: `test_a_native_command_goes_to_the_binary_when_ws_self_is_set`, `test_without_ws_self_python_keeps_its_own_implementation`, `test_a_palette_ws_action_for_a_native_command_reaches_the_binary` (drives `palette.dispatch` with a `ws` runner action; with `NATIVE` empty at this stage the test uses a patched list, and from stage 2 the real one).
- [ ] **Step 2:** run `cargo test -p ws`; expected: fails to compile.
- [ ] **Step 3:** implement. `hold` is removed. `check-repo` stays the labelled placeholder ("no compatibility guarantee") until task 7.1 replaces it; nothing describes it as a guarantee before then.
- [ ] **Step 4:** `cargo test --workspace`, `cargo clippy --workspace --all-targets -- -D warnings`: green. Then the oracle: `WS_BIN=crates/target/debug/ws bash scripts/test-ws.sh` (stage 1.3 adds the switch): the whole Python suite passes through the forwarder.
- [ ] **Step 5:** commit.

### Task 1.2: release, packaging, pin floor, install checks

**Files:** `.github/workflows/ws-release.yml`, `.github/workflows/ws-ci.yml`, create `.github/workflows/ws-compat.yml`, `scripts/ws-pin.sh`, `scripts/test-ws-pin.sh`, `scripts/ws-install-check.sh`, `scripts/ws-install-check.ps1`, `crates/wsdev/src/release.rs`, `crates/wsdev/src/main.rs`

- [ ] **Step 1: failing tests.** `test-ws-pin.sh`: `a release below the floor is never proposed` (releases `ws-v0.0.3` only: `changed=false`), `the floor applies when a newer placeholder exists beside a real release`. `release.rs`: `published_list_overrides_tags` (a tag with no release is not published), `lower_than_highest_is_refused` (`release_state` for a declared version below the highest published one returns a new `State::Stale`).
- [ ] **Step 2:** implement:
  - Archives hold `ws` / `ws.exe`; the packaging step asserts exactly that one file.
  - `wsdev release-state --published <v,v,…>`: the workflow passes the versions of published releases (from `gh release list`), so a hand-pushed tag no longer reads as published. `Stale` fails the run: an old run re-started later cannot publish a lower version. *(deferred findings 2 and 3)*
  - `ws-ci.yml` triggers on Rust paths only. The install and compatibility checks move to `ws-compat.yml`, which runs on every PR: Linux legs always, the Windows leg when `config.toml`, a lock, a `ws-*` script or workflow changed. *(deferred finding 1)*
  - `scripts/ws-pin.sh`: `FLOOR=0.1.0` and `PRODUCTION=0`; it prints `production=false|true` beside `changed=` and `version=`. The workflow opens the PR as a draft titled `[not for merge] chore(ws): pin ws-v<v>` while that is false. `ws-compat.yml` gains the job `production-pin`: on a PR from `automation/ws-pin` it fails with "the first production pin is not approved yet (phase 1, stage 7)" while `PRODUCTION=0` on `main`. Tests in `test-ws-pin.sh`: `production flag is reported`, `floor and production are independent`.
  - The "already proposed" shortcut compares two things, not one: the version on the pin branch and whether the open PR's draft state matches `PRODUCTION`. Only when both match is the PR left alone. When the version is unchanged but `PRODUCTION` went from 0 to 1, the job retitles the PR and marks it ready (`gh pr ready`; the PR action does not un-draft an existing PR). The decision is a small script, `scripts/ws-pin-state.sh <want-version> <branch-version> <pr-is-draft> <production>`, printing `skip`, `rewrite` or `promote`, with a table test (`scripts/test-ws-pin.sh`): same version and matching state is `skip`; a new version is `rewrite`; same version, draft, production on is `promote`; same version, ready, production off is `rewrite` (back to a draft).
  - Install checks expect `ws`, run `ws --version` and `ws check-repo`, and fail on a tree pinning below the floor or containing `ws-spike`.
  - The cold install stays token-less; on a failure whose output names a rate limit the check retries once after 60 s and says so. *(deferred finding 4)*
- [ ] **Step 3:** `bash scripts/test-ws-pin.sh`, `cargo test -p wsdev`, `mise run lint`: green.
- [ ] **Step 4:** commit.

### Task 1.3: the oracle switch and the toolchain task

**Files:** `scripts/test-ws.sh`, `scripts/ws/tests/helpers.py`, create `tasks/rust-toolchain`, `scripts/check-invariants.sh` (new `check_rust_toolchain_scope`), `README.md` (development section), design document (the five refinements above)

- [ ] **Step 1:** `helpers.py`: when `WS_BIN` is set, the black-box helpers run that binary instead of `python ws.py`; tests that import `wslib` are unaffected.
- [ ] **Step 2:** `tasks/rust-toolchain`: runs, from the checkout, `MISE_LOCKED=0 MISE_LOCKFILE=false MISE_IDIOMATIC_VERSION_FILE_ENABLE_TOOLS=rust mise install rust`, then prints `cargo --version`. Its header says it is for development only.
- [ ] **Step 3: failing check, then the check.** `check_rust_toolchain_scope` fails when `MISE_IDIOMATIC_VERSION_FILE_ENABLE_TOOLS` appears in any tracked file other than `tasks/rust-toolchain` and docs, when any `config*.toml` sets `idiomatic_version_file_enable_tools`, or when a hook or another task runs `rust-toolchain`. Verify it fails on a temporary offending line, then passes.
- [ ] **Step 4:** run the task once in a scratch `MISE_RUSTUP_HOME`/`MISE_CARGO_HOME`; confirm the lock files are byte-identical afterwards. Record it.
- [ ] **Step 5:** commit; open the PR.

**The pin PR (#175) and the production gate.** #175 is the pin branch's PR, so the first release after stage 1 rewrites it to 0.1.0: its title, body and contents change, and it stays a draft. Between the merge and that release it still shows 0.0.3, as a draft with the `production-pin` check failing; after the release no PR pins a placeholder, and the floor keeps it so. Nothing depends on anyone remembering not to merge: see decision 6.

**Stage 1 exit (evidence):** release `ws-v0.1.0` published; #175 proposes 0.1.0, is a draft, and its `production-pin` check fails with the stated reason while its install checks pass on EL8, EL9 and Windows; the Python suite passes through the forwarder in CI; no open PR pins a `0.0.x` release.

---

## Stage 2: shared abstractions and the pass-through commands (one PR, release)

### Task 2.1: files, locks, mise

**Files:** create `crates/ws/src/core/fs.rs`, `core/lock.rs`, `core/term.rs`, `core/emit.rs`, `crates/ws/src/mise.rs`

**Interfaces:**
- `core::fs::{atomic_write(path, bytes, Mode) -> Result<()>, private_dir(path) -> Result<()>, fingerprint(path) -> Fingerprint, read_bytes(path) -> Result<Vec<u8>>}`. `atomic_write` uses the temp name `.<name>.ws-tmp-<pid>`, skips the write when content and mode already match, and on Windows retries the rename for at most 1 s on error 5 or 32 only (the Check Point rule). `Fingerprint` is `Missing | File { sha256, mode } | Unreadable`.
- `core::lock::FileLock::acquire(path, timeout) -> Result<FileLock>`: the standard library's exclusive lock, polled every 50 ms; held until drop.
- `core::term::{interactive() -> bool, color_on() -> bool}` honouring `WS_NONINTERACTIVE`, `NO_COLOR`, `WS_COLOR`.
- `core::emit::{cd(path), insert(command)}` appending to `WS_OUT`.
- `mise::{dot_status() -> Result<Status>, dot_diff(target) -> Result<DiffOutcome>, dot_apply(target, force) -> Result<ExitStatus>, bootstrap_dotfiles(extra) -> Result<ExitStatus>, run_task(name, args) -> Result<ExitStatus>}`. `Status` is typed over `.files[].{target, source, mode, state, origin.{config, source, config_root}}` and `.edits[].{path, edit, state, origin.config}`; unknown fields are ignored, a missing known field is an error.

- [ ] Tests first (`#[cfg(test)]` and `tests/`): `atomic_write_is_private_and_skips_unchanged`, `rename_retry_window_is_one_second_for_5_and_32_only` (injected rename), `non_utf8_content_round_trips`, `fingerprint_distinguishes_missing_mode_and_content`, `lock_times_out_and_reports_the_holder`, `lock_is_exclusive_across_processes`, `status_json_parses_real_mise_output` (fixture captured from the pinned mise) and `status_json_with_a_missing_field_is_an_error`.
- [ ] Implement; `cargo test`; commit.

### Task 2.2: `status`, `diff`, `edit`, `record`, `update` as themselves; the pin check

**Files:** `crates/ws/src/commands.rs`, `cli.rs`, `forward.rs` (five names leave the list), `version.rs`

- [ ] Tests first: `mise_delegation_from_another_directory` (argv recorded by the stand-in equals Python's, cwd irrelevant); `status_json_is_mises_bytes`; `update_runs_the_mise_task` and `windows_update_is_a_mise_task`; **`update_still_delegates_with_the_marker_set`** (the marker a later phase adds must not refuse the phase 1 to 3 direction: design 8.5); **`an_older_binary_refuses_repo_commands_but_runs_update`**; `a_dev_build_never_refuses`. These five names move from `FORWARDED` to Python's `NATIVE` in the same commit, and the palette test from stage 1 now runs against the real list: picking the catalogue's `ws status` action from the palette (fzf stand-in) ends in the binary's `status`, with one forward (the palette) and one hand-back, recorded by the stand-ins.
- [ ] Implement. The refusal message is one line: `ws <self> is older than this checkout's pin <pin>: run mise -C ~ run update`.
- [ ] Differential harness: create `crates/ws/tests/differential.rs` and `scripts/ws/tests/diff_cases/`. For each case (a scratch home, a canned mise status and diff, an argv) it runs `python ws.py <argv>` and `ws <argv>` and compares stdout, exit code, the `WS_OUT` file and a hash listing of the state directory. Linux CI only; skipped with a printed reason when Python is absent. First cases: the five commands above.
- [ ] `cargo test`; oracle run; commit; PR.

---

## Stage 3: the baseline store and backup sets, as a library (one PR, release)

No command changes hands in this stage: `baseline` stays forwarded, because its `snapshot` and `record` need the dotfile model (`cli.py:163-164` imports `dotfiles.load`, `record_agreed` and `snapshot`), which is stage 4. The release is behaviourally identical to the previous one. What this stage proves is the part with the most risk to user data: that Rust and Python can share the store.

**Files:** create `crates/ws/src/dotfiles/mod.rs`, `dotfiles/store.rs`, `dotfiles/backup.rs`

**Interfaces:**
- `store::Store::load(state_dir, home) -> Store` with `state(): Ok | Missing | Damaged | OtherVersion | OtherHome | Unreadable`; `get(key) -> Option<Record>`, `content(key) -> Option<Vec<u8>>` (verified against its hash; a missing or altered blob is no baseline), `record(key, bytes, entry, how)`, `forget(key)`, `save() -> Result<SaveOutcome>`. Changes and blobs stay in memory until `save`, which takes the lock, re-reads, merges, writes, and cleans blobs; a store that is not `Ok`/`Missing` is read-only; a damaged index is kept as `baseline.json.damaged-<stamp>[-N]` and blob cleanup pauses while one exists.
- `store::write_index(&Index) -> Vec<u8>`: byte-identical to Python's `json.dumps(…, indent=1, sort_keys=True)` (ASCII-escaped).
- `store::lock(state_dir, timeout) -> Result<StoreLock>`: the *same* primitive the Python uses on each OS, on the same file `dotfiles/baseline.lock`: `flock(LOCK_EX)` on Unix; on Windows a one-byte range lock at offset 0 (what `msvcrt.locking` takes). Polls every 50 ms, gives up at 30 s keeping the changes pending, as `baseline.py:247-291` does.
- `backup::BackupSet::claim(state_dir, reason) -> Result<BackupSet>` (exclusive `mkdir`, `-N` on collision, 0700, level by level), `save(path, bytes, why, mode)`, `finish()` (manifest, prune to 50).

- [ ] **Tests first.** One Rust test per Python test in `tests/test_store.py` (11) and `tests/test_backups.py::BackupSets` (1), same names. Added: `index_bytes_match_python` (golden files written by the Python for five stores, including non-ASCII paths); `python_reads_what_rust_wrote` and the reverse; `a_killed_save_leaves_the_old_index` (kill between temp write and rename); `non_utf8_content_round_trips`.
- [ ] **Lock interoperability, each on Linux and on Windows CI.** These use the real Python `Store` and the real Rust one against one state directory; a helper in each language takes the lock, prints `held`, and waits for a line on stdin before releasing.
  - `python_holds_rust_waits_then_saves`: Python holds; Rust `save()` is observed blocked for at least 300 ms; Python releases; Rust's save completes and both sides' records are in the index.
  - `rust_holds_python_waits_then_saves`: the reverse.
  - `python_holds_rust_gives_up_keeping_changes`: with the timeout shortened, Rust returns "not saved", its changes still pending, the index untouched.
  - `rust_holds_python_gives_up_keeping_changes`: the reverse, asserting the Python's own message.
  - `mixed_writers_lose_nothing`: two Python and two Rust processes, 40 saves each of distinct keys; afterwards all 160 keys are present and every blob verifies.
  If the two cannot exclude each other on Windows with the range lock, that is a return-to-design condition (below), not something to work around.
- [ ] Implement; `cargo test`; oracle run; commit; PR.

---

## Stage 4: diffs, the dotfile model, then the `baseline` command (one PR, release)

The order inside the PR is the dependency order: diffs, then the model that uses them and the store, then the hook that uses the model.

**Files:** create `dotfiles/diffs.rs`, `dotfiles/model.rs`, `dotfiles/render.rs`, `dotfiles/hook.rs`; `cli.rs`; `forward.rs` and `cli.py`'s `NATIVE` (`baseline` changes hands)

**Interfaces:**
- `diffs::{is_binary(&[u8]) -> bool` (a NUL in the first 8 KiB), `unified(a, b, labels) -> String` (display only, via `similar`), `apply_unified(base: &[u8], patch: &[u8]) -> Option<Vec<u8>>`, `merge3(base, ours, theirs) -> MergeOutcome`}.
- `apply_unified` rules, all tested: hunk length from the header counts, not line shapes; a missing count is 1; `\ No newline at end of file` applies to the preceding line; an empty patch line is context; split on `\n` only; no hunks is `None`; a patch that does not apply exactly is `None`.
- `merge3` runs `git merge-file -p --diff3` with `HOME` pointed at an empty temp directory (EL8's git 2.27 has no `GIT_CONFIG_GLOBAL`); an exit code above 127 is failure, otherwise the conflict count.
- `model::Class { Sync, Mode, Local, Repo, Both, NoBase, Missing, Deleted, Removed, Unknown, SourceMissing }`; `model::Item { target, entry, class, why, baseline, … }`; `model::load(&Status, &Store) -> Model`; `model::at_risk(&Model) -> Vec<&Item>`; `model::record_agreed(&Model, &mut Store)`; `model::snapshot(&Model) -> SnapshotOutcome`. Directory entries expand per file, honour the declaring config's `exclude` per path component, and ignore files only the live directory has. There is one model: the hook, `apply` and `reconcile` all use it.
- `render::template(item) -> Rendered | CannotRender(reason)`: mise's diff applied to the live file.
- `hook::{snapshot() -> ExitCode, record() -> ExitCode, status() -> ExitCode}`; `const STOP_APPLY: u8 = 3`.

- [ ] **Tests first, diffs and model:** one per Python test in `test_dotfiles.py::Diffs` (6) and the classification, render and snapshot tests of `::Model` (`file_entry_classes`, `directory_entry_is_per_file`, `removed_from_repo_and_deleted_locally`, `template_rendered_from_mises_diff`, `unrenderable_template_is_said_not_guessed`, `store_for_another_home_is_read_only`, `snapshot_backs_up_only_what_an_apply_would_lose`, `snapshot_without_a_baseline_says_so_once`, `record_hook_skips_unrendered_templates_and_forgets_dropped_entries`), same names. Added: `apply_unified_agrees_with_python_on_a_corpus` (200 generated patches including CRLF, no trailing newline, header-like content; expected outputs produced once by the Python and committed); `crlf_lines_survive`.
- [ ] **Tests first, the hook** (`tests/test_backups.py::SnapshotHook`). The exit-code contract is unchanged: 0, or 3 to stop. What design 5.4 changes is the fifth row:

| Case | stdout | Exit |
|---|---|---|
| nothing the apply would overwrite | `pre-apply backup: nothing to back up` | 0 |
| a local edit | `backed up 1 local edit(s)` and the set exists with the checked bytes | 0 |
| `WS_BACKED_UP=1` | nothing | 0 |
| a file cannot be backed up | names the file | 3 |
| the check cannot run (status fails; state directory unwritable) | says what failed and the fix | 3 *(was 0, with a message)* |
| the same, with `WS_NO_BACKUP=1` | a warning line | 0 |
| an unknown action | usage | 2 |
| `baseline record`, any failure | a message | 0 |

  Added: `the_hook_never_exits_with_any_other_code` (a panic or an internal error inside `snapshot` is caught and mapped to 3 with its message; inside `record`, to 0).
- [ ] Implement `baseline record|snapshot|status`. The listing that `reconcile --list` and `--json` print is built and tested here as a library function (`reconcile::listing`), but **`reconcile` stays wholly forwarded until stage 6**: a command is on exactly one list, never split by argument, so the partition test needs no special case.
- [ ] The Python keeps its old behaviour for "the check cannot run" until it is deleted (it is what hosts run until stage 8), so `test_a_check_that_cant_run_goes_ahead_and_says_so` is skipped when `WS_BIN` is set, with the reason printed, and the differential harness lists it as a deliberate difference.
- [ ] Differential cases for the three `baseline` actions; the listing is compared with Python's `reconcile --list` and `--json` output by a test that calls the library function directly; `cargo test`; oracle run; commit; PR.

---

## Stage 5: `apply` (one PR, release)

**Files:** create `crates/ws/src/dotfiles/apply.rs`, `crates/ws/src/ui.rs`; `forward.rs` (`apply` leaves the list)

**Interfaces:** `apply::main(extra: &[OsString]) -> ExitCode`; `ui::{confirm(prompt) -> Answer, pager(text), editor_argv(…)}`. Everything after `apply` except `-h` passes to `mise bootstrap --only dotfiles --yes`.

- [ ] **Tests first:** one per Python test in `tests/test_apply.py` (20), same names, `ws apply`'s exit-code contract is unchanged and asserted in every one of them: a stop or refusal is 1 (declined, no terminal, a file changed while the prompt waited, the re-check could not run, the backup failed); otherwise the code is mise's (`…_and_mises_exit_code` expects mise's 3 to come through as 3). Exit 3 as "stop the apply" is the hook's code, for mise; `ws apply` never produces it itself. Design 5.4 changes one thing here: when the *first* check cannot run, `ws apply` used to warn and apply, and now stops with its ordinary stop code 1 unless `WS_NO_BACKUP=1`. Two tests change accordingly and are marked: `a_status_that_fails_applies_with_a_warning_and_mises_exit_code` becomes `a_status_that_fails_stops_unless_overridden` (1; with the override, the warning and mise's code), and `an_unreadable_file_is_a_check_that_couldnt_run` expects 1. Their Python originals are skipped under `WS_BIN` and listed as deliberate differences. The design's 5.4 gains one sentence saying which code each command uses. Added: `apply_stops_are_1_and_the_hook_stop_is_3`. Added: `the_recheck_goes_through_mises_render` and `wrong_config_root_message_names_both_roots`.
- [ ] Implement. After a yes it re-runs the whole check, backs up itself, sets `WS_BACKED_UP=1` for mise, and stops on any change or failed backup.
- [ ] Differential cases: the ask/refuse matrix without a terminal. Real-mise class (`test_mise.py::RealMise`, 4 tests) run against the binary.
- [ ] `cargo test`; commit; PR.

---

## Stage 6: `reconcile` actions and the picker (one PR, release)

**Files:** create `crates/ws/src/dotfiles/reconcile.rs`, `dotfiles/session.rs`; `ui.rs` (fzf); `forward.rs` (`reconcile` leaves the list)

**Interfaces:** `reconcile::{plan(&Item, Action) -> Plan, execute(Plan) -> Outcome, listing(…)}` with `Action { Record, Apply, Merge, Keep, Edit }`; a `Plan` carries the fingerprint of every file it read and `execute` refuses if any changed, backing up the bytes it checked. `session::Session` drives fzf with `id<TAB>display` lines and reads only field 1 back.

- [ ] **Tests first:** the remaining `test_dotfiles.py::Model` tests (13), same names: `apply_one_file_in_a_directory`, `merge_both_sides`, `merge_conflict_never_writes_markers_unattended`, `a_file_changed_between_planning_and_execution`, `every_file_a_plan_reads_is_checked`, `a_file_created_while_the_prompt_waits`, `a_template_changed_before_mise_applies_it`, `an_edit_during_the_confirmation_is_caught`, `the_backup_is_what_was_checked`, `template_merge_keeps_the_template`, `store_and_backups_are_private`, `a_readable_store_is_tightened`, `cancelled_picker_changes_nothing`. Rules pinned by name: never copies a render over a `.tera`; never `mise dot add`s a directory; never imports a file only the live directory has. The fzf pty tests (`test_fzf.py`, 5) run against the binary.
- [ ] Implement `--record`, `--apply`, `--merge`, `--yes`, `--backups` and the picker.
- [ ] Differential cases for each flag; `cargo test`; commit; PR.

**After stage 6** the forward list holds exactly: the palette, `help`, `health`, `actions`, `open`, `resume`, `runs`, `bench`, `backup`, `services`, `debug`, `complete`, `_preview`. A test asserts that list verbatim.

---

## Stage 7: semantic `check-repo`, the gate, and the first real pin (two PRs)

### Task 7.1: `check-repo` (PR, release)

**Files:** create `crates/ws/src/checkrepo.rs`, `crates/ws/src/pointer.rs`; `cli.rs`; `ws-compat.yml`

**Interfaces:** `checkrepo::run(dir) -> Vec<Finding>`; exit 0 with none, 1 otherwise; `--json` lists `{contract, path, message}`. `ws activate` (used from stage 8, shipped here so no release is needed then) writes the pointer to its own path: Linux `~/.local/bin/ws` (a symlink, replaced atomically; it refuses to replace a regular file it did not create); Windows `%LOCALAPPDATA%\workstation\bin\ws.exe`, a verified copy of the binary known by its SHA-256 (since 0.1.7, replacing the first form, a path file and a batch launcher, which was never activated). It refuses when its version is not the checkout's pin. Tests: `activate_is_atomic_and_idempotent`, `activate_refuses_a_foreign_file`, `activate_refuses_when_not_the_pin`.

Contracts checked in phase 1, each with a failing fixture tree in `crates/ws/tests/checkrepo/`:

| Contract | Fails when |
|---|---|
| tool entry | the `github:ArrushC/workstation` line is missing, below the floor, or lacks either asset pattern |
| subcommands in use | a hook, task, completion or shell wrapper in the tree runs `ws <sub>` and `<sub>` is neither native nor forwarded in this binary, or passes a flag the binary does not have |
| forwarding target | the forward list is non-empty and `scripts/ws/ws.py` or a module it needs is missing |
| hook wiring | `pre-dotfiles` or `post-dotfiles` is absent from a loaded config, or does not reach `ws baseline snapshot` / `record` (checked in whichever form the tree uses: Python before stage 8, the binary after) |
| update entry | the `update` task (Linux) or `update-windows` (Windows) is missing |
| dotfile entries | a `[dotfiles]` entry uses a mode other than `copy`/`template`, lacks a source, or has an `exclude` that is not a list of strings |
| state format | the tree's tests pin a `baseline.json` version other than the one this binary writes |

- [ ] Tests first (one passing tree, one failing tree per contract, and `the_real_checkout_passes`); implement; `ws-compat.yml` runs the *pinned* binary's `check-repo` on every PR's tree once a pin exists; commit; PR.

### Task 7.2: merge the pin (the dark launch)

- [ ] Present the stage 7 acceptance evidence: the gate green on the pin PR; `check-repo` failing each contract's fixture and passing the real checkout; install checks on EL8, EL9 and Windows; the differential harness and the oracle green for every ported command; the forward list exactly as stated after stage 6.
- [ ] **OWNER:** explicitly approve the first production pin. Only then: a PR sets `PRODUCTION=1` in `scripts/ws-pin.sh` and adds `github:ArrushC/workstation` to the bumper's `EXCLUDE` with its reason. After it merges, the next run of the pin job (started by hand, since nothing was released) reports `promote` for the unchanged version, marks the pin PR ready, retitles it without the prefix, and `production-pin` passes. This transition is exercised for real here and recorded.
- [ ] **OWNER:** merge the pin PR.
- [ ] Verify on each host after the owner's ordinary `ws update` (WSL by the agent in scratch form; the EL8 host and Windows by the owner): the tool is installed, `<mise where>/ws --version` matches the pin, `ws check-repo ~/.config/mise` passes, and with `WS_STATE_DIR` set to a scratch directory `ws status --json`, `ws reconcile --list` and `ws baseline status` run read-only against the real home. Record glibc, account type, PowerShell version and any endpoint-security prompt.
- [ ] Confirm nothing uses the binary yet: the wrappers and hooks in the deployed tree still name `ws.py`.

**Exit:** the binary is on every host and proven to run there; behaviour is unchanged.

---

## Stage 8: hooks switch to the binary (one PR, no release)

**Files:** `tasks/dotfiles-snapshot`, `tasks/dotfiles-baseline`, `config.windows.toml` (the two `-win` tasks), `tasks/update`, `scripts/update.ps1`, `bootstrap.sh`, `bootstrap.ps1`, `config.linux.toml` and `config.windows.toml` (`post-tools` gains `ws-activate`), create `tasks/ws-activate`, create `scripts/ws-dotfiles-snapshot.ps1` and `scripts/ws-dotfiles-baseline.ps1` (byte-for-byte copies of `crates/ws/tests/fixtures/hooks/`, listed in `scripts/check-ps.ps1`), `scripts/test-bootstrap.sh`, `README.md`, `CLAUDE.md`. No file under `crates/ws` and no release: the hook forms and `ws activate` shipped in 0.1.6 (Linux) and 0.1.7 (Windows wrapper, the copy pointer), and the tree must use those forms exactly (`ws check-repo`).

- [ ] Tests first: `test-bootstrap.sh` gains cases: the launcher installs the one tool before `mise bootstrap`; `tasks/update` does the same after its re-run; a missing binary in the pre-dotfiles task exits 3 with the fix; `WS_NO_BACKUP=1` proceeds; `post-tools` leaves a pointer naming the pinned version.
- [ ] The task wrappers' rule changes with design 5.4 and its test is replaced, not relaxed: `test_the_tasks_pass_only_the_stop_through` (which today turns 0, 1, 2 and 4 into 0) becomes `the_snapshot_task_stops_on_anything_but_success`: 0 stays 0; 3 stays 3; any other code, and a binary that is missing or cannot start, becomes 3 with a message. The record task still returns 0 always. Linux and Windows forms are both tested: the Linux task script and the Windows task (`pwsh … ws-dotfiles-snapshot.ps1 || exit /b 3`) already are, under real mise, in `crates/ws/tests/native_hook.rs` and `native_hook_windows.rs`.
- [ ] Implement: the two hook tasks resolve the binary through mise (`mise -C ~ where`), installing the pinned tool first if absent; the launchers and update entries install it before `mise bootstrap`; `post-tools` runs `tasks/ws-activate`, which runs `ws activate` from the exact mise-installed version (`"$(mise -C ~ where github:ArrushC/workstation)/ws" activate`; on Windows `…\ws.exe`), never from the pointer. `README.md` gains the recovery section: `WS_NO_BACKUP=1`; a missing or stale pointer is put right by `mise -C ~ run update` (Windows: `update-windows`); a `ws` or `ws.exe` there that is not ours is left alone and must be moved aside by hand; on Windows an activation interrupted while replacing a running copy leaves `ws` "not found" until the next one, and a leftover `.ws.exe.ws-old-*` is cleared by a later activation.
- [ ] Upgrade matrix (design 8.5), first version: `scripts/test-upgrade-matrix.sh` runs the real update entry of the last pre-migration commit and of each stage's merge commit, in a scratch home with recording stand-ins, to the tip; asserts `mise bootstrap` is reached exactly once and nothing is dispatched twice. Added to lint.
- [ ] `ws-compat.yml`: the pinned binary accepts the tree (the hook-wiring contract now sees the binary form).
- [ ] **OWNER:** merge, then `ws update` on WSL, the EL8 host and Windows. Record: the pre-apply line printed, a backup set appears when a local edit exists, the pointer exists and is the pinned version (Linux: the link's target is `mise where`'s binary; Windows: `ws.exe --version` is the pin and the copy's SHA-256 equals that of `<mise where>\ws.exe`), what endpoint security said at each step (the install, the copy being written, its first run), and on a fresh container bootstrap the backup runs before any tool is installed (the gap phase 0's investigation found).

---

## Stage 9: wrappers switch; ported Python is deleted (two PRs, no release)

### Task 9.1: wrappers, and the bridge for shells that are already open

A shell opened before this update keeps its old `ws` function, which runs `ws.py` on Python. From this task on, that path lands in the binary for every ported command, so those shells keep working after task 9.2 deletes the Python implementations.

**Files:** `dotfiles/zshrc.tera`, `dotfiles/bashrc.tera`, `dotfiles/windows/AppData/Roaming/nushell/config.nu.tera`, `dotfiles/windows/Documents/PowerShell/Microsoft.PowerShell_profile.ps1.tera`, `dotfiles/config/zsh/completions/_ws`, `dotfiles/config/bash/completions.bash`, `scripts/ws/wslib/cli.py` and `core.py` (the choke point no longer requires `WS_SELF`), `scripts/check-invariants.sh` (`check_ws`), `scripts/ws/tests/test_wrappers.py`, `scripts/test-config-nu.sh`

- [ ] Tests first, new wrappers: the four real-shell tests (`test_zsh`, `test_wsa_is_ws_apply`, `test_bash_cd_and_status`, `test_bash_insert_is_an_editable_line`), the PowerShell class and the Nushell cases run with a pointer in the scratch home; added per shell: `a_missing_pointer_says_the_command_and_returns_127`; resolution: `ws_from_a_project_directory_uses_the_pointer`, `a_shell_opened_before_an_upgrade_uses_the_new_binary`, `ssh_without_a_login_shell_finds_ws`.
- [ ] Tests first, old wrappers. The `ws` function bodies as they are at the stage 8 commit are kept as fixtures (`scripts/ws/tests/old_wrappers/{zsh,bash,nu,ps1}`) and run in the real shells against the new tree:
  - `an_old_wrapper_runs_a_ported_command_in_the_binary` (`ws status`, `ws apply` refused without a terminal, `ws reconcile --list`; the stand-ins record that the binary did the work, and the exit code and the `WS_OUT` `cd`/`insert` lines come back through Python unchanged);
  - `an_old_wrapper_runs_a_forwarded_command_in_python` (`ws help`);
  - `an_old_wrapper_with_no_binary_says_the_command` (no `WS_SELF`, no pointer: one line naming `mise -C ~ run update`, exit 127);
  - `an_old_completion_function_still_completes`.
  The same four run again in task 9.2 after the deletion.
- [ ] Implement: each new `ws` function calls the pointer by absolute path (Windows: `%LOCALAPPDATA%\workstation\bin\ws.exe` directly: a program, with no file to read and no launcher in between) and keeps only `cd`, prompt insertion and the exit status. In `cli.main` the choke point applies whether or not `WS_SELF` is set: a `NATIVE` command goes to `WS_SELF`, else the pointer. `check_ws` now holds: the four wrappers call the pointer, none names `ws.py` or `python-cli`, `wsa` is `ws apply`, the zsh and bash bodies still match.
- [ ] The bridge is `ws.py` itself, so it lasts exactly as long as the forwarded commands do and is removed with them at the end of phase 2. That removal *will* break `ws` in a shell still open from before this task; phase 2's plan must carry the reload notice. Noted in the evidence file as a limit handed to phase 2.
- [ ] **OWNER:** merge; `ws update`; then, in a shell that was open *before* the update and in a new one: `ws status`, `wsa` with nothing to apply, `ws reconcile` (open and cancel), Tab completion, `ws open` (forwarded). Record what was run and seen in each.

### Task 9.2: delete what was ported; measure; verdict

**Files:** delete `scripts/ws/wslib/{apply,reconcile,baseline,dotfiles,diffs,commands}.py` and their in-process tests; `scripts/ws/wslib/cli.py` (the ported commands' branches become one line: "this command is ws's own now"); `crates/ws/tests/differential.rs` and `diff_cases/` (deleted with the code they compared); `scripts/ci-scope.sh`; `scripts/check-invariants.sh`; evidence file

- [ ] **Dependency audit, before anything is deleted.** A test, `nothing_that_remains_needs_what_is_deleted`, parses every Python file that stays (AST, including imports inside functions) and fails on any import of a module to be deleted. Known at planning time, each resolved in this task and covered by a named test:

  | Dependency | Where | Resolution | Test |
  |---|---|---|---|
  | palette `ws` actions call `cli.main` in-process | `palette.py:161` | already routed by the choke point (decision 5) | `test_a_palette_ws_action_for_a_native_command_reaches_the_binary`, for every catalogue action whose first word is a `NATIVE` command |
  | `cli.main`'s own branches import `commands`, `reconcile`, `apply`, `baseline`, `dotfiles` | `cli.py:99-228` | the branches are removed; the choke point is the only path for those names | `test_every_native_command_is_dispatched_only_by_the_choke_point` |
  | `snapshot_words` imports two constants from `baseline` | `cli.py:228` | it was used by the ported hook and by `reconcile`; it is deleted with them | the audit test |
  | completion reads `mise dot status` itself and names ported commands' flags | `cli.py:239-277` | unchanged: it needs no deleted module; the flag lists stay in Python until phase 2 ports completion | `test_all_public_commands_complete_and_have_help` run after the deletion |
  | health's fix actions and the palette's dotfile-target picker | `palette.py:96, 227-276` | they call mise and `dispatch`, not the deleted modules | `test_palette.py`, all 18, run after the deletion |
  | fzf preview callbacks re-enter through `core.self_argv` | `palette.py:214,269`, `workspace.py:636`, `runs.py:143` | they re-enter the binary (`WS_SELF`), which forwards `_preview`, `open --preview`, `runs show` | `test_fzf.py`, all 5, through the binary |

  Anything the audit finds beyond this table is fixed the same way before the deletion, or the deletion waits.
- [ ] Before deleting: a table in the evidence file mapping every deleted Python test to the Rust test that now holds its guarantee. A guarantee with no Rust test blocks the deletion.
- [ ] After deleting: the whole remaining Python suite, the four old-wrapper tests of task 9.1 and the four real-shell tests run again, on Linux and Windows CI.
- [ ] The Python that remains is only what the forward list needs. `every_python_command_is_forwarded` becomes `the_forward_list_is_exactly` the thirteen names.
- [ ] Performance, same workloads, same host, real mise, hyperfine with warm-up, Python (at the stage 6 commit) against Rust: `ws status --json`, `ws reconcile --list`, `ws baseline status`, `ws baseline snapshot` with nothing to back up, `ws apply` refused without a terminal, shell start for zsh and bash, and one forwarded command (`ws help`) to show what forwarding costs. Report each as measured, with the share that is mise.
- [ ] Evidence file: per-stage results, the host observations, deviations, limitations, and the recommendation on phase 2.

---

## Owner actions, in order

| When | Action |
|---|---|
| Each stage | review and merge the PR; nothing else |
| Stage 7.2 | merge the first real pin PR; run `ws update` on the hosts; run the read-only host checks on the EL8 host and Windows |
| Stage 8 | merge; `ws update` on the hosts; report what the pre-apply step printed |
| Stage 9.1 | merge; `ws update`; try the listed commands in each shell |
| Any stage | if endpoint security prompts, blocks or quarantines: stop and report it |

## What can send this back to design

- Byte-compatible store output, or mutual exclusion between Python's lock and Rust's on the same file, cannot be shown on Windows or Linux (stage 3's interoperability tests).
- The pre-tools hook cannot resolve or install the binary on a real host without something the launchers do not already require (stage 8).
- Endpoint security interferes with the real binary on Windows or the EL8 host (stages 7.2 to 9).
