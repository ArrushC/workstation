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
- Forwarding: one fixed list of command names in one place; `update`, `apply`, `baseline`, `reconcile`, `status`, `diff`, `edit`, `record`, `check-repo` are never on it; the Python never starts the binary except through `WS_SELF`.
- The only place that turns mise's lock mode off for Rust is the task `rust-toolchain`. It is never run by a hook, a bootstrap or an update.
- Tests never touch the real home, real logind, dnf, the real herdr core or a real engine. Host checks by the owner run against a scratch `WS_STATE_DIR` and are read-only on the real home.
- Evidence is labelled `verified`, `from documentation` or `not testable here`, in `docs/superpowers/specs/2026-12-0x-ws-phase1-evidence.md`.
- PR workflow; the owner merges; push every commit; a change to a release input carries a version bump. Unrelated working-tree changes are left alone.

## Decisions that refine the design (applied to the design document in stage 1)

1. **The active pointer is written by a `post-tools` hook** (`ws activate`) in phases 1 to 3, because until phase 4 no `ws` process owns a whole update. It names the pinned binary, which always matches the checkout that pinned it. Phase 4 moves the write to the end of `ws update`.
2. **Wrappers have no Python fallback.** If the pointer is missing they print one line naming `mise -C ~ run update` and return 127. Hooks never depend on the pointer: they resolve the binary through mise.
3. **Phase 1 adds no provisioning lock.** Concurrency is what it is today (the baseline lock; backup sets claimed by `mkdir`). The lock arrives with handover in phase 4.
4. **The pin floor** (`0.1.0`) lives in `scripts/ws-pin.sh` and its test; the install check refuses a tree that pins anything lower.
5. **Stand-in programs for Rust tests are one small Rust binary** copied under each name it must play (`mise`, `git`, `fzf`), so the same tests run on Windows.

## Review Focus

1. **A file changes between the check and the write** (the user saves in an editor while a prompt waits). Expected: the action is refused and nothing is written. Pinned in stages 5 and 6 (`a_file_changed_between_planning_and_execution` and neighbours).
2. **Python and Rust write the baseline store at the same time** (between activation steps both exist). Expected: no lost update, no damaged index. Pinned in stage 3 (`mixed_writers_lose_nothing`).
3. **A dotfile with bytes that are not UTF-8, or CRLF line endings.** Expected: recorded, diffed, merged and backed up byte for byte. Pinned in stages 3 and 4 (`non_utf8_content_round_trips`, `crlf_lines_survive`).
4. **The pre-apply check cannot run** (mise fails, binary missing, state directory unwritable). Expected: the apply stops with exit 3 and a message that says how to fix it; `WS_NO_BACKUP=1` proceeds with a warning. Pinned in stages 3 and 8.
5. **`ws` is run from a project directory whose own mise config differs, or over SSH without a login shell.** Expected: the pointer's binary runs and manages the home checkout. Pinned in stage 9 (resolution tests).

---

## Stage 1: the real executable, as a forwarder (one PR, release 0.1.0)

Nothing on any host changes. Afterwards the release holds a binary named `ws` that behaves exactly like the Python CLI because it runs it.

### Task 1.1: rename and forward

**Files:**
- Modify: `crates/ws/Cargo.toml` (version `0.1.0`, `[[bin]] name = "ws"`, dependencies `clap`, `anyhow`), `crates/ws/src/main.rs`, `crates/ws/tests/cli.rs`
- Create: `crates/ws/src/cli.rs`, `crates/ws/src/forward.rs`, `crates/ws/src/core/mod.rs`, `crates/ws/src/core/paths.rs`, `crates/ws/src/core/process.rs`, `crates/ws/src/version.rs`
- Modify: `scripts/ws/wslib/core.py` (`self_argv` honours `WS_SELF`)
- Create: `crates/wsfake/` (the stand-in test binary), `clippy.toml` (`disallowed-methods = ["std::env::home_dir"]`)

**Interfaces:**
- Produces: `core::paths::{home() -> Result<PathBuf>, repo() -> PathBuf, state_dir() -> PathBuf, config_dir() -> PathBuf}` honouring `WS_REPO`, `WS_STATE_DIR`, `WS_CONFIG_DIR`, `XDG_STATE_HOME`, `XDG_CONFIG_HOME`, `LOCALAPPDATA` exactly as `wslib/core.py:33-43` does.
- Produces: `core::process::{run(argv, opts) -> Result<Output>, mise_argv(args) -> Vec<OsString>}`; a missing program is exit 127, a timeout 124 (as `core.run`).
- Produces: `forward::FORWARDED: &[&str]` (every command name in `wslib/cli.py`'s dispatch, plus the bare palette) and `forward::to_python(args) -> ExitCode`. It finds Python as the shells do today (`mise -C <home> which python3`, then `python3`), sets `WS_SELF` to its own path, passes stdin/stdout/stderr and `WS_OUT`/`WS_SHELL` through, and returns the child's exit code (a signal death as 128+N).
- Produces: `version::{current() -> Version, is_dev() -> bool, pinned(repo) -> Option<Version>}` (the pin read from `config.toml`'s tool line).
- Produces: `ws --version` prints `ws <version>[-dev] (<commit>)`.

- [ ] **Step 1: failing tests** in `crates/ws/tests/cli.rs` (replace the placeholder's): `binary_is_named_ws`; `version_line_shape` (`ws 0.1.0-dev (`); `every_python_command_is_forwarded` (reads the command names out of `scripts/ws/wslib/cli.py` and asserts each is in `FORWARDED`, so a command added to Python later cannot be missed); `forwarding_passes_arguments_and_exit_code` (stand-in Python that prints its argv and exits 7); `forwarding_sets_ws_self`; `forwarding_without_python_says_so_and_exits_127`; `home_unset_is_an_error_not_a_lookup` (run with `HOME` removed).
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
  - `scripts/ws-pin.sh`: `FLOOR=0.1.0`; the PR is no longer a draft; its body says what merging it does.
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

**The placeholder pin PR (#175).** Before the stage 1 PR is merged, #175 is closed and its branch `automation/ws-pin` deleted (the agent does this once the owner approves the stage 1 PR). If the daily run reopens a placeholder PR in the gap, it is closed again; once stage 1 is on `main` the floor makes a placeholder pin impossible. The first phase 1 pin PR is therefore a new, non-draft PR for a real release.

**Stage 1 exit (evidence):** release `ws-v0.1.0` published; a new pin PR proposes 0.1.0; its install checks pass on EL8, EL9 and Windows; the Python suite passes through the forwarder in CI; no open PR pins a `0.0.x` release. The pin PR stays unmerged until stage 7: until then the binary still forwards the commands hosts would use, but nothing has been observed on a real host.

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

- [ ] Tests first: `mise_delegation_from_another_directory` (argv recorded by the stand-in equals Python's, cwd irrelevant); `status_json_is_mises_bytes`; `update_runs_the_mise_task` and `windows_update_is_a_mise_task`; **`update_still_delegates_with_the_marker_set`** (the marker a later phase adds must not refuse the phase 1 to 3 direction: design 8.5); **`an_older_binary_refuses_repo_commands_but_runs_update`**; `a_dev_build_never_refuses`.
- [ ] Implement. The refusal message is one line: `ws <self> is older than this checkout's pin <pin>: run mise -C ~ run update`.
- [ ] Differential harness: create `crates/ws/tests/differential.rs` and `scripts/ws/tests/diff_cases/`. For each case (a scratch home, a canned mise status and diff, an argv) it runs `python ws.py <argv>` and `ws <argv>` and compares stdout, exit code, the `WS_OUT` file and a hash listing of the state directory. Linux CI only; skipped with a printed reason when Python is absent. First cases: the five commands above.
- [ ] `cargo test`; oracle run; commit; PR.

---

## Stage 3: the baseline store, backup sets, and the `baseline` command (one PR, release)

**Files:** create `crates/ws/src/dotfiles/mod.rs`, `dotfiles/store.rs`, `dotfiles/backup.rs`, `dotfiles/hook.rs`; `cli.rs`; `forward.rs` (`baseline` leaves the list)

**Interfaces:**
- `store::Store::load(state_dir, home) -> Store` with `state(): Ok | Missing | Damaged | OtherVersion | OtherHome | Unreadable`; `get(key) -> Option<Record>`, `content(key) -> Option<Vec<u8>>` (verified against its hash; a missing or altered blob is no baseline), `record(key, bytes, entry, how)`, `forget(key)`, `save() -> Result<SaveOutcome>`. Changes and blobs stay in memory until `save`, which takes the lock, re-reads, merges, writes, and cleans blobs; a store that is not `Ok`/`Missing` is read-only; a damaged index is kept as `baseline.json.damaged-<stamp>[-N]` and blob cleanup pauses while one exists.
- `store::write_index(&Index) -> Vec<u8>`: byte-identical to Python's `json.dumps(…, indent=1, sort_keys=True)` (ASCII-escaped).
- `backup::BackupSet::claim(state_dir, reason) -> Result<BackupSet>` (exclusive `mkdir`, `-N` on collision, 0700, level by level), `save(path, bytes, why, mode)`, `finish()` (manifest, prune to 50).
- `hook::{snapshot() -> ExitCode, record() -> ExitCode, status() -> ExitCode}` and `const STOP_APPLY: u8 = 3`.

- [ ] **Tests first.** One Rust test per Python test in `tests/test_store.py` (11) and `tests/test_backups.py::BackupSets` (1), same names. Added: `index_bytes_match_python` (golden files written by the Python for five stores, including non-ASCII paths); `mixed_writers_lose_nothing` (two Python and two Rust processes, 40 saves each, on Linux and Windows CI); `python_reads_what_rust_wrote` and the reverse; `a_killed_save_leaves_the_old_index` (kill between temp write and rename).
- [ ] **Hook tests** (`tests/test_backups.py::SnapshotHook`, re-stated for the fail-closed rule of design 5.4):

| Case | stdout | Exit |
|---|---|---|
| nothing the apply would overwrite | `pre-apply backup: nothing to back up` | 0 |
| a local edit | `backed up 1 local edit(s)` and the set exists with the checked bytes | 0 |
| `WS_BACKED_UP=1` | nothing | 0 |
| a file cannot be backed up | names the file | 3 |
| the check cannot run (status fails; state directory unwritable) | says what failed and the fix | 3 *(was 0)* |
| the same, with `WS_NO_BACKUP=1` | a warning line | 0 |
| `baseline record`, any failure | a message | 0 |

- [ ] Implement; differential cases for `baseline record|snapshot|status`; `cargo test`. The Python keeps its old behaviour for "the check cannot run" until it is deleted (it is what hosts run until stage 8), so that one Python test (`test_a_check_that_cant_run_goes_ahead_and_says_so`) is skipped when `WS_BIN` is set, with the reason printed, and the differential harness lists it as a deliberate difference. Commit; PR.

---

## Stage 4: the dotfile model, diffs and merge (one PR, release)

**Files:** create `dotfiles/model.rs`, `dotfiles/diffs.rs`, `dotfiles/render.rs`

**Interfaces:**
- `model::Class { Sync, Mode, Local, Repo, Both, NoBase, Missing, Deleted, Removed, Unknown, SourceMissing }`; `model::Item { target, entry, class, why, baseline, … }`; `model::load(&Status, &Store) -> Model`; `model::at_risk(&Model) -> Vec<&Item>`; directory entries expand per file, honour the declaring config's `exclude` per path component, and ignore files only the live directory has.
- `diffs::{is_binary(&[u8]) -> bool` (a NUL in the first 8 KiB), `unified(a, b, labels) -> String` (display only, via `similar`), `apply_unified(base: &[u8], patch: &[u8]) -> Option<Vec<u8>>`, `merge3(base, ours, theirs) -> MergeOutcome`}.
- `apply_unified` rules, all tested: hunk length from the header counts, not line shapes; a missing count is 1; `\ No newline at end of file` applies to the preceding line; an empty patch line is context; split on `\n` only; no hunks is `None`; a patch that does not apply exactly is `None`.
- `merge3` runs `git merge-file -p --diff3` with `HOME` pointed at an empty temp directory (EL8's git 2.27 has no `GIT_CONFIG_GLOBAL`); an exit code above 127 is failure, otherwise the conflict count.
- `render::template(item) -> Rendered | CannotRender(reason)`: mise's diff applied to the live file.

- [ ] **Tests first:** one per Python test in `test_dotfiles.py::Diffs` (6) and the classification and render tests of `::Model` (`file_entry_classes`, `directory_entry_is_per_file`, `removed_from_repo_and_deleted_locally`, `template_rendered_from_mises_diff`, `unrenderable_template_is_said_not_guessed`, `store_for_another_home_is_read_only`), same names. Added: `apply_unified_agrees_with_python_on_a_corpus` (200 generated patches including CRLF, no trailing newline, header-like content; the expected outputs are produced once by the Python and committed).
- [ ] Implement `reconcile --list` and `--json` (read-only) on top; `reconcile` stays forwarded for every other flag. Differential cases for both.
- [ ] `cargo test`; commit; PR.

---

## Stage 5: `apply` (one PR, release)

**Files:** create `crates/ws/src/dotfiles/apply.rs`, `crates/ws/src/ui.rs`; `forward.rs` (`apply` leaves the list)

**Interfaces:** `apply::main(extra: &[OsString]) -> ExitCode`; `ui::{confirm(prompt) -> Answer, pager(text), editor_argv(…)}`. Everything after `apply` except `-h` passes to `mise bootstrap --only dotfiles --yes`.

- [ ] **Tests first:** one per Python test in `tests/test_apply.py` (20), same names, with these expectations changed by design 5.4 and marked as such: `a_status_that_fails…` and `an_unreadable_file_is_a_check_that_couldnt_run` now stop (exit 1, message) unless `WS_NO_BACKUP=1`. Their Python originals are skipped under `WS_BIN` and listed as deliberate differences, as in stage 3. Added: `the_recheck_goes_through_mises_render` and `wrong_config_root_message_names_both_roots`.
- [ ] Implement. After a yes it re-runs the whole check, backs up itself, sets `WS_BACKED_UP=1` for mise, and stops on any change or failed backup.
- [ ] Differential cases: the ask/refuse matrix without a terminal. Real-mise class (`test_mise.py::RealMise`, 4 tests) run against the binary.
- [ ] `cargo test`; commit; PR.

---

## Stage 6: `reconcile` actions and the picker (one PR, release)

**Files:** create `crates/ws/src/dotfiles/reconcile.rs`, `dotfiles/session.rs`; `ui.rs` (fzf); `forward.rs` (`reconcile` leaves the list)

**Interfaces:** `reconcile::{plan(&Item, Action) -> Plan, execute(Plan) -> Outcome, listing(…)}` with `Action { Record, Apply, Merge, Keep, Edit }`; a `Plan` carries the fingerprint of every file it read and `execute` refuses if any changed, backing up the bytes it checked. `session::Session` drives fzf with `id<TAB>display` lines and reads only field 1 back.

- [ ] **Tests first:** the remaining `test_dotfiles.py::Model` tests (16), same names: `apply_one_file_in_a_directory`, `merge_both_sides`, `merge_conflict_never_writes_markers_unattended`, `a_file_changed_between_planning_and_execution`, `every_file_a_plan_reads_is_checked`, `a_file_created_while_the_prompt_waits`, `a_template_changed_before_mise_applies_it`, `an_edit_during_the_confirmation_is_caught`, `the_backup_is_what_was_checked`, `template_merge_keeps_the_template`, `snapshot_backs_up_only_what_an_apply_would_lose`, `snapshot_without_a_baseline_says_so_once`, `record_hook_skips_unrendered_templates_and_forgets_dropped_entries`, `store_and_backups_are_private`, `a_readable_store_is_tightened`, `cancelled_picker_changes_nothing`. Rules pinned by name: never copies a render over a `.tera`; never `mise dot add`s a directory; never imports a file only the live directory has. The fzf pty tests (`test_fzf.py`, 5) run against the binary.
- [ ] Implement `--record`, `--apply`, `--merge`, `--yes`, `--backups` and the picker.
- [ ] Differential cases for each flag; `cargo test`; commit; PR.

**After stage 6** the forward list holds exactly: the palette, `help`, `health`, `actions`, `open`, `resume`, `runs`, `bench`, `backup`, `services`, `debug`, `complete`, `_preview`. A test asserts that list verbatim.

---

## Stage 7: semantic `check-repo`, the gate, and the first real pin (two PRs)

### Task 7.1: `check-repo` (PR, release)

**Files:** create `crates/ws/src/checkrepo.rs`, `crates/ws/src/pointer.rs`; `cli.rs`; `ws-compat.yml`

**Interfaces:** `checkrepo::run(dir) -> Vec<Finding>`; exit 0 with none, 1 otherwise; `--json` lists `{contract, path, message}`. `ws activate` (used from stage 8, shipped here so no release is needed then) writes the pointer to its own path: Linux `~/.local/bin/ws` (a symlink, replaced atomically; it refuses to replace a regular file it did not create); Windows `%LOCALAPPDATA%\workstation\bin\ws.path` and `ws.cmd`. It refuses when its version is not the checkout's pin. Tests: `activate_is_atomic_and_idempotent`, `activate_refuses_a_foreign_file`, `activate_refuses_when_not_the_pin`.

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

- [ ] **OWNER:** merge the pin PR for the stage 7.1 release. In the same PR as the pin (added by the pin script from now on): the bumper's `EXCLUDE` gains `github:ArrushC/workstation` with its reason.
- [ ] Verify on each host after the owner's ordinary `ws update` (WSL by the agent in scratch form; the EL8 host and Windows by the owner): the tool is installed, `<mise where>/ws --version` matches the pin, `ws check-repo ~/.config/mise` passes, and with `WS_STATE_DIR` set to a scratch directory `ws status --json`, `ws reconcile --list` and `ws baseline status` run read-only against the real home. Record glibc, account type, PowerShell version and any endpoint-security prompt.
- [ ] Confirm nothing uses the binary yet: the wrappers and hooks in the deployed tree still name `ws.py`.

**Exit:** the binary is on every host and proven to run there; behaviour is unchanged.

---

## Stage 8: hooks switch to the binary (one PR, no release)

**Files:** `tasks/dotfiles-snapshot`, `tasks/dotfiles-baseline`, `config.windows.toml` (the two `-win` tasks), `tasks/update`, `scripts/update.ps1`, `bootstrap.sh`, `bootstrap.ps1`, `config.linux.toml` and `config.windows.toml` (`post-tools` gains `ws-activate`), create `tasks/ws-activate`, `scripts/test-bootstrap.sh`, `README.md`, `CLAUDE.md`. No file under `crates/ws`: `ws activate` shipped in stage 7.1.

- [ ] Tests first: `test-bootstrap.sh` gains cases: the launcher installs the one tool before `mise bootstrap`; `tasks/update` does the same after its re-run; a missing binary in the pre-dotfiles task exits 3 with the fix; `WS_NO_BACKUP=1` proceeds; `post-tools` leaves a pointer naming the pinned version.
- [ ] Implement: the two hook tasks resolve the binary through mise (`mise -C ~ where`), installing the pinned tool first if absent; the launchers and update entries install it before `mise bootstrap`; `post-tools` runs `ws activate`.
- [ ] Upgrade matrix (design 8.5), first version: `scripts/test-upgrade-matrix.sh` runs the real update entry of the last pre-migration commit and of each stage's merge commit, in a scratch home with recording stand-ins, to the tip; asserts `mise bootstrap` is reached exactly once and nothing is dispatched twice. Added to lint.
- [ ] `ws-compat.yml`: the pinned binary accepts the tree (the hook-wiring contract now sees the binary form).
- [ ] **OWNER:** merge, then `ws update` on WSL, the EL8 host and Windows. Record: the pre-apply line printed, a backup set appears when a local edit exists, the pointer exists and names the pinned version, and on a fresh container bootstrap the backup runs before any tool is installed (the gap phase 0's investigation found).

---

## Stage 9: wrappers switch; ported Python is deleted (two PRs, no release)

### Task 9.1: wrappers

**Files:** `dotfiles/zshrc.tera`, `dotfiles/bashrc.tera`, `dotfiles/windows/AppData/Roaming/nushell/config.nu.tera`, `dotfiles/windows/Documents/PowerShell/Microsoft.PowerShell_profile.ps1.tera`, `dotfiles/config/zsh/completions/_ws`, `dotfiles/config/bash/completions.bash`, `scripts/check-invariants.sh` (`check_ws`), `scripts/ws/tests/test_wrappers.py`, `scripts/test-config-nu.sh`

- [ ] Tests first: the four real-shell tests (`test_zsh`, `test_wsa_is_ws_apply`, `test_bash_cd_and_status`, `test_bash_insert_is_an_editable_line`), the PowerShell class and the Nushell cases run with a pointer in the scratch home; added per shell: `a_missing_pointer_says_the_command_and_returns_127`; resolution: `ws_from_a_project_directory_uses_the_pointer`, `a_shell_opened_before_an_upgrade_uses_the_new_binary`, `ssh_without_a_login_shell_finds_ws`.
- [ ] Implement: each `ws` function calls the pointer by absolute path (Windows: reads `ws.path` per call); the bodies keep only `cd`, prompt insertion and the exit status. `check_ws` now holds: the four wrappers call the pointer, none names `ws.py` or `python-cli`, `wsa` is `ws apply`, the zsh and bash bodies still match.
- [ ] **OWNER:** merge; `ws update`; then in each shell: `ws status`, `wsa` with nothing to apply, `ws reconcile` (open and cancel), Tab completion, `ws open` (forwarded). Record what was run and seen.

### Task 9.2: delete what was ported; measure; verdict

**Files:** delete `scripts/ws/wslib/{apply,reconcile,baseline,dotfiles,diffs,commands}.py` and their in-process tests; `scripts/ws/wslib/cli.py` (the ported commands' branches become one line: "this command is ws's own now"); `crates/ws/tests/differential.rs` and `diff_cases/` (deleted with the code they compared); `scripts/ci-scope.sh`; `scripts/check-invariants.sh`; evidence file

- [ ] Before deleting: a table in the evidence file mapping every deleted Python test to the Rust test that now holds its guarantee. A guarantee with no Rust test blocks the deletion.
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

- Byte-compatible store output or lock exclusion between Python and Rust cannot be achieved on Windows (stage 3).
- The pre-tools hook cannot resolve or install the binary on a real host without something the launchers do not already require (stage 8).
- Endpoint security interferes with the real binary on Windows or the EL8 host (stages 7.2 to 9).
