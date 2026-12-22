# ws phase 3: provisioning helpers. Implementation plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Status: proposed. No stage is authorised.** Each stage starts only on the owner's word, and each
merge, release, pin and host update has its own approval, as in phase 2.

**Goal:** `ws` builds the dependency environments and merges the Claude settings, the Python, jq, bash and PowerShell
that do it today are deleted, and the tool-list generator no longer damages files.

**Architecture:** One module directory, `crates/ws/src/provision/`, behind two hidden commands. Tasks start the
pinned binary through mise's `tools` template. Each of the two components ships in three steps: the program and
its pin, then the callers, then the deletion, with `main` working after every merge.

**Tech stack:** Rust (the pinned toolchain; crates already in `crates/ws/Cargo.toml`), mise 2026.12.0, uv, npm,
GitHub Actions.

**Spec:** `../specs/2026-12-22-ws-phase3-design.md`. Section numbers below are the spec's. Read both.

## Global constraints

- No new dependency in any `Cargo.toml`.
- At most about 1,000 lines of Rust outside tests for the phase. At 1,300 the work stops and the reason goes to
  the owner (decision 11). Each pull request states the running total.
- A change to a release input (`crates/ws/src`, `build.rs`, the manifests, `Cargo.lock`, the toolchain,
  `.cargo/config.toml`, `ws-release.yml`) carries a version bump. A change only under `crates/ws/tests` does not.
- The two-step rule: no file on `main` calls a command that the pinned release does not have.
- `scripts/ws/ws.py`, its tests and `tests/ws/old_wrappers/` are not touched (stage 2.8b).
- Never weaken `World::refuse_unless_isolated`, set `WS_BLESS*`, or change an accepted fixture or digest.
- The versions below assume no other release in between. Otherwise read "the next version".
- **A scratch home is not isolation for the environments.** The server launchers are written beside the node that
  mise names. Every run with real tools sets `MISE_DATA_DIR`, `MISE_CONFIG_DIR`, `MISE_STATE_DIR` and `MISE_CACHE_DIR` to
  scratch directories, installs its runtimes there, and refuses to start when `mise which node` answers with a
  path outside them.
- Tests and experiments never reach the real `~/.claude`, `~/.local`, mise, uv or npm data. No agent runs
  `mise dot apply`, `wsa` or a bulk `mise bootstrap` against a real home. The interactive-test,
  script-generation and mutation rules of `CLAUDE.md` hold for every agent and reviewer.
- Documentation of a user-facing change is in the same commit (`README.md`).
- No code adopts or removes what older versions left on a host (repository rule).

**Running the tests.** `ws-ci.yml`'s `rust` job runs every `cargo test` below on Linux and Windows. On the
development host the toolchain that `mise run rust-toolchain` installs can run the Linux side. "Expected: FAIL"
means the named test fails for the reason given, not that something else broke.

## Review focus

Five things a person can meet that the spec implies but does not spell out. Each has a test in the task named.

1. **A home directory with a space, a quote or `%` in its path:** every launcher still starts. (Task 2.1)
2. **A company network:** proxy, certificate and index variables reach uv and npm unchanged. (Task 2.2)
3. **A launcher's place is taken:** a link there from another installer is replaced, as today; a directory there is
   an error naming it, and the published environment still works. (Task 2.2)
4. **A published generation deleted by hand:** `status` says 1, and the next sync builds a new one. (Task 2.3)
5. **`~/.claude` is missing, or `settings.json` is unreadable or a directory:** the first is created with mode 0700
   on Unix; the others are left alone, with the reason and exit 1. (Task 1.2)

## Stages, pull requests and approvals

| Stage | Pull requests | Release | Decisions needed first (spec, section 12) | Hosts |
|---|---|---|---|---|
| 3.0 Test groundwork | 1 | none | 8 | none |
| 3.1a Settings: program | 1 + pin | 0.3.0 | 5, 6, 7, 10, 11, 12 | none |
| 3.1b Settings: switch | 1 | none | 1 | one update each, acceptance |
| 3.1c Settings: deletion | 1 | none | none | none |
| 3.2a Environments: program | 1 + pin | 0.3.1 | 3, 4, 9, 13 | none |
| 3.2b Environments: switch | 1 | none | none | one update each, acceptance |
| 3.2c Environments: deletion | 1 | none | none | none |
| 3.3 Tool list: repair | 1 | none | 2 | none |
| 3.4 Assessment | 1 | none | none | read-only measurements |

Settings go first because they are the smallest component and carry the most serious faults. The environments
reuse what the settings stage proves: the task form, the gate contract and the release path. Stage 3.3 depends on
nothing and may be done at any point. Stage 3.2a is the largest review; its four commits are reviewed one by one.

A stage is complete when: its tests pass in CI on both systems, an independent reviewer has read the pull request,
the owner has approved the merge, and for a "switch" stage every host is accepted. The next stage does not
start before that.

---

## Stage 3.0: test groundwork

Tests only. Nothing here is a release input.

### Task 0.1: a closed-off world for the provisioning commands

**Files:**
- Modify: `crates/ws/tests/support/worlds.rs` (`World::env`, `refuse_unless_isolated`)
- Create: `crates/ws/tests/provision_world.rs`

**Interfaces:**
- Consumes: `World::build(case, side, setup)`, `World::stand_in(name) -> PathBuf`, `World::write(path, text)`,
  `World::command(shell, args) -> Command`.
- Produces:
  - `World::provisioning(case: &str, side: &str, setup: &dyn Fn(&World)) -> World`: `build`, plus:
    - the `only-world-path` file, and a stand-in for `mise` on `PATH`;
    - stand-ins for the runtimes **outside `bin`**, because `Seen` leaves out everything under `bin/` and the server
      launchers are written beside node: `tools/node/bin/node` (Windows `tools/node/node.exe`),
      `tools/uv/uv`, `tools/python/bin/python3.14` (Windows `tools/python/python.exe`), and the answers to
      `which node`, `which uv` and `which python` in `fake/mise.rules`;
    - the repository's `config.toml`, `config.linux.toml`, `environments/**` and `dotfiles/claude/**` in
      `World::checkout()`, with `[tool.workstation]` added to `pyproject.toml` when the tree has none yet.
  - `World::real(&self, tool: &str) -> PathBuf`: links one program of the machine into the world's `bin` on purpose
    (Unix; for `jq`, `mktemp` and the other programs the old scripts use). Refuses a path under mise's shims.
  - `World::old_script(&self, interpreter: &Path, script: &str, args: &[&str]) -> Seen`: runs a script of the
    checkout copy in this world.
  - `Seen::without_keys(self) -> Seen`: in paths, contents and calls, each generation name becomes `<KEY>` or
    `<KEY>-<RANDOM>`, numbered in order of first appearance by path; and the `mise which` lines of `mise.calls` are sorted.

- [ ] **Step 1: failing tests** in `provision_world.rs`:
  - `a_provisioning_command_is_refused_outside_a_closed_world`: for `tool-env` and
    `claude-settings`, a `Command` built in a `World::build` world without `only-world-path` makes
    `refuse_unless_isolated` panic (`std::panic::catch_unwind`), and no `*.calls` file exists.
  - `an_old_script_is_refused_outside_a_closed_world`: the same for `tool-env.py` and `claude-settings-merge.sh`.
  - `a_node_outside_the_world_is_refused`: with a `which node` answer naming a path outside the world, `provisioning` panics.
  - `package_manager_settings_are_not_inherited`: with `UV_CACHE_DIR`, `UV_PROJECT_ENVIRONMENT`,
    `npm_config_prefix`, `NODE_PATH`, `PYTHONPATH` and `XDG_DATA_HOME` set in the test's own process
    (a child test process, so that no other test sees them), none is in the environment of a command of a
    provisioning world unless the case set it.
- [ ] **Step 2:** `cargo test -p ws --test provision_world`. Expected: FAIL, `World::provisioning` is not defined.
- [ ] **Step 3: implement.** Add `of_provisioning(&Command) -> bool` beside `of_a_tool`: the first word among the
  two commands, or an argument ending in one of the two script names. It takes the same path as `of_a_tool`:
  every program it could start (`mise`, `uv`, `node`, `npm`, `python`, `python3`, `jq`) is the world's or
  absent. Extend the removed prefixes with `UV_`, `npm_config_`, `NPM_CONFIG_`, `NODE_`, `PYTHON` for these
  worlds only, before the world sets its own `PYTHONUTF8`, `PYTHONIOENCODING` and `PYTHONDONTWRITEBYTECODE`.
- [ ] **Step 4:** the same command. Expected: PASS. Then the whole suite: `cargo test --workspace --locked
  --no-fail-fast`. Expected: no other test changed.
- [ ] **Step 5: commit** `ws tests: a closed world for the provisioning commands`.

### Task 0.2: a stand-in that builds

**Files:** Modify `crates/ws/tests/support/wsfake.rs` (and its module text); test in
`crates/ws/tests/provision_world.rs`.

**Interfaces:**
- Produces the `<name>.build` file. Each line is `text<TAB>path<TAB>file|exe<TAB>content-file` and applies only to a call whose
  space-joined arguments hold `text`, as in `.rules` (so that `node … --version` builds nothing). Before it answers, the
  stand-in makes `path` under the directory given by `--project`, or its working directory without one. The directory must be
  inside the world, else it makes nothing, says so and exits 97. `exe` copies the stand-in itself there, so that a built
  `python` runs and records its calls.
- With `WSFAKE_RECORD_SELF` set, each call's line ends in `\tself=<the path it was started by>`: a generation's `python` and a
  tripwire of the same name can then be told apart.

- [ ] **Step 1: failing tests:** `a_stand_in_builds_under_its_project`, `a_stand_in_builds_in_its_directory`
  (the listed files exist with the listed bytes), `a_stand_in_builds_only_for_the_call_named`,
  `a_stand_in_never_builds_outside_its_world` (exit 97, nothing made), `a_stand_in_records_which_one_it_was`.
- [ ] **Step 2:** `cargo test -p ws --test provision_world build`. Expected: FAIL, the files are missing.
- [ ] **Step 3: implement** in `wsfake.rs`, reusing the path check of `.tree`.
- [ ] **Step 4:** the same command. Expected: PASS.
- [ ] **Step 5: commit** `wsfake: a stand-in for a program that builds a directory`.

### Task 0.3: the old scripts run whole in it, and two core tests that are missing

**Files:** Create `crates/ws/tests/provision_old.rs`; create `crates/ws/tests/atomic_rename.rs`.

This shows that the world is close enough to a host for a comparison to mean something, and writes down today's
faults as facts. Each test in `provision_old.rs` goes with the script it runs.

- [ ] **Step 1: write** in `provision_old.rs` (Linux and Windows for `tool-env.py`; Linux for the merge):
  - `the_old_sync_publishes_both_environments`: exit 0; `current.json` names one generation in each root;
    all 13 launchers (`wpy`, `textual`, `typer` and the ten server commands) are in `Seen`'s files; `mise reshim` was
    called once, last.
  - `the_old_merge_leaves_out_the_enforced_layer_for_two_documents`: a live file `{}{"a":1}`: exit 0 and no
    `hooks` key in the result (problem 1).
  - `the_old_merge_never_heals_an_empty_file` (problem 3).
- [ ] **Step 2: write** in `atomic_rename.rs`, against `ws::core::fs::atomic_write` (today only the Python's retry is
  tested; the settings and launchers will rely on the Rust one):
  - Windows: `a_briefly_held_target_is_replaced`: a thread holds the target with no sharing for 200 ms; the write
    succeeds and the bytes are the new ones.
  - Windows: `a_target_held_too_long_fails_and_is_kept`: held for 3 s; an error after at least 1 s and before 3;
    the old bytes are there and no `.ws-tmp-` file is left.
  - Unix: `a_directory_that_cannot_be_written_is_not_retried`: an error in under 500 ms (skipped as root).
- [ ] **Step 3:** `cargo test -p ws --test provision_old --test atomic_rename`. Expected: PASS. A failure here is a
  finding about the world or about `core::fs`: it is understood before the stage goes on, and a fault in
  `core::fs` goes to stage 3.1a, which has a release.
- [ ] **Step 4: commit** `ws tests: the provisioning scripts of today in a closed world`; open the pull request.

**Rollback of stage 3.0:** revert the pull request, as long as no later stage uses its helpers.

---

## Stage 3.1a: Claude settings, the program (release 0.3.0)

### Task 1.1: the merge

**Files:** Create `crates/ws/src/provision/mod.rs`, `crates/ws/src/provision/settings.rs`; modify
`crates/ws/src/lib.rs`. Test: `crates/ws/tests/provision_settings.rs`.

**Interfaces:** Produces, in `provision::settings`:

```rust
pub type Object = serde_json::Map<String, serde_json::Value>;
/// One JSON object; `None` for a file with nothing but white space. A leading byte-order mark is accepted.
/// The error is one line with the line and column, never the text of the file.
pub fn parse(bytes: &[u8]) -> Result<Option<Object>, String>;
/// seed, then live, then enforced, with the hook rule of the spec's 6.1. Live key order; new keys at the end.
pub fn merge(seed: &Object, live: &Object, enforced: &Object) -> Object;
```

- [ ] **Step 1: failing tests:**
  - `each_rule_of_the_merge`: a table of `(name, seed, live, enforced, expected)`, one row for each line of
    section 6.1: a live key wins over the seed; a live `null` wins over the seed; an enforced leaf wins; objects
    merge key by key; an array is one leaf; a live-only hook event stays; enforced groups come first; an equal live
    group is dropped; `/h/.claude/hooks/x.sh`, `C:\Users\x\.claude\hooks\gone.cmd` and `$HOME/.claude/notify.sh`
    are dropped; `/h/.claude/helpers/tool.cjs` and `my.claude/hooks/x` stay; a group left empty goes; a group that
    is not an object goes; a group whose `hooks` is not a list stays; an entry of `hooks` that is not an object stays; a
    `command` that is a list holding one of our paths is dropped; a live `hooks` that is not an object gives the enforced one.
  - `a_damaged_file_is_never_parsed`: `{}{"a":1}`, `{} x`, `[1]`, `"a"`, `{"a":`, `\0`, a byte that is not UTF-8 and a lone
    surrogate escape are errors. `""`, `" \n"` and a byte-order mark alone are `None`.
  - `numbers_and_text_keep_their_spelling`: `1.0`, `1e3`, `12345678901234567890` and `"é"` come out of
    `merge` as they went in.
  - `the_result_always_holds_the_enforced_layer`: for every generated case below, every enforced leaf that is not a
    hook event is in the result, and each enforced event starts with its enforced groups.
  - `every_live_key_the_enforced_layer_does_not_name_survives`: the same cases, by path.
  - `the_merge_is_the_filters` (Linux): 2,000 generated triples, seed 20261222, sent to the machine's `jq` 1.7 or
    later in a provisioning world as one stream of `[seed, live, enforced]` arrays through
    `scripts/lib/claude-settings-merge.jq`; every result is equal as a value. The generator makes keys from a small
    set, the event names of `settings.enforced.json`, our commands and foreign ones, and wrong types at each level. Its
    numbers are integers: `5` against `5.0` is a named difference (6.2) with a case of its own. In CI a missing `jq` fails the
    test.
- [ ] **Step 2:** `cargo test -p ws --test provision_settings`. Expected: FAIL to compile, no module `provision`.
- [ ] **Step 3: implement.** `ours(command: &str) -> bool` is a plain search for `.claude/hooks/`,
  `.claude/hooks\` or `.claude/notify.sh` in either separator, preceded by a separator. No `regex`.
- [ ] **Step 4:** the same command. Expected: PASS.
- [ ] **Step 5: commit** `ws: the Claude settings merge`.

### Task 1.2: reading and writing the file

**Files:** Modify `crates/ws/src/provision/settings.rs`; test in `provision_settings.rs`.

**Interfaces:**

```rust
pub enum Outcome {
    Unchanged,
    /// The entries of the live `permissions.allow` that are not in the result (decision 7).
    Written { removed_rules: Vec<String> },
}
/// `repo`: the checkout. `live`: the settings file, which may be absent.
pub fn run(repo: &Path, live: &Path) -> Result<Outcome, String>;
```

- [ ] **Step 1: failing tests:**
  - `nothing_to_do_writes_nothing`: same inode, modification time and bytes afterwards; `Unchanged`.
  - `a_change_keeps_the_order_and_leaves_no_temporary_file`: the live keys in their order, seed keys after them; two-space
    JSON ending in one newline; the directory holds only the file.
  - `a_byte_order_mark_is_taken_out`, also when nothing else changed (as Windows does today).
  - `an_empty_file_is_an_absent_one_after_a_pause` (decision 5): empty throughout: written, after at least the pause.
    `a_file_being_filled_is_not_empty`: emptied before the first read and filled during the pause: the result holds what it was
    filled with. The pause is a parameter of `run_with`, two seconds in `run`.
  - `removed_permission_rules_are_named` (decision 7): a live rule that is not ours is in `removed_rules` and in the command's
    output; with none removed, nothing is said.
  - `a_read_only_file_is_refused_on_windows`, with the reason, the file untouched.
  - `a_damaged_file_is_left_alone`: the inputs of task 1.1; the same bytes, an error naming the file and position, and the
    error text holds none of the file's content.
  - `a_link_is_followed` (Unix): the target has the new bytes and the link is still a link. `a_link_to_nowhere_is_refused`.
    (decision 6)
  - `the_file_is_private_whatever_it_was` (Unix): mode 0644 becomes 0600, also when `Unchanged`; the mode of a new
    file is 0600.
  - `a_missing_directory_is_made_private` and `an_unreadable_file_or_a_directory_is_left_alone` (review focus 5).
  - `a_change_during_the_merge_is_merged_again`: a hook given by the test changes the file after the first read; the
    result holds that change. `a_file_that_never_rests_is_given_up`: changed before each of three attempts: an error,
    and the file holds the other writer's last bytes.
  - `four_writers_leave_a_whole_file`: four processes run the merge 50 times each. Before each run its process takes an enforced
    key out of the file by an atomic write, so that every run has something to write; the test counts at least 100 renames. A
    reader parses the file continuously: every read is a whole object. Exit 1 after three lost attempts is allowed here
    (Windows and Linux; on Windows a read refused by sharing is retried).
- [ ] **Step 2:** `cargo test -p ws --test provision_settings`. Expected: FAIL, `run` is not defined.
- [ ] **Step 3: implement** with `core::fs::{atomic_write_if, private_dir, PRIVATE}`; an unchanged file's mode is set with
  `set_permissions`. `core::fs::read_bytes` is not enough to read the live file: it answers "nothing there" for a directory and
  for a link to nowhere, which are errors here, so `symlink_metadata` is asked first. `private_dir` also tightens an existing
  `~/.claude` to 0700, which is what the `post-dotfiles` hook already does. The attempts are a loop of three over read,
  merge and conditional write. The hook for the test is a `&mut dyn FnMut()` parameter of an inner `run_with`, called
  just before the write; there is no environment variable for it.
- [ ] **Step 4:** the same command. Expected: PASS.
- [ ] **Step 5: commit** `ws: the Claude settings file is written whole or not at all`.

### Task 1.3: the command, its gate contract, the release

**Files:** Modify `crates/ws/src/cli.rs` (`OWN`, dispatch), `crates/ws/src/checkrepo.rs`, `crates/ws/tests/no_python.rs`,
`crates/ws/tests/checkrepo.rs`, `.github/workflows/ws-ci.yml` and `crates/wsdev/tests/workflows.rs` (paths),
`crates/ws/Cargo.toml` and `Cargo.lock` (0.3.0), `CLAUDE.md`.

**Interfaces:**
- `provision::settings::main(args: &[OsString]) -> ExitCode`, dispatched as `"claude-settings"` through
  `guarded(None, …)`. No arguments; any argument is 2 with one usage line.
- `provision::settings::layers(repo: &Path) -> Result<(Object, Object), String>`: the seed and the enforced layer, checked.
  The gate and the command both call it.
- `checkrepo::settings_layers(tree: &mut Tree, invocations: &[Invocation])`, contract name `claude settings`.

- [ ] **Step 1: failing tests:**
  - `provision_settings.rs`, through `World::command`: `the_command_merges_and_says_so_once` (one line naming the file;
    nothing printed when unchanged); `a_failure_is_one_and_one_line`; `it_takes_no_words` (2);
    `an_older_binary_refuses` (the checkout copy pins 9.9.9 and
    `WS_ASSUME_RELEASE=1`, because a development build never refuses: 1, file untouched).
  - `no_python.rs`: a case for `claude-settings`, documented exit 0, nothing started.
  - `tests/checkrepo.rs`: `a_tree_that_calls_the_merge_must_have_its_layers`: with a task that runs
    `ws claude-settings` in the template form, a missing layer, a layer that is a list and an enforced event that is not
    a list are one finding each; the good tree has none; the same broken layers in a tree that does not call the command
    give none. `ws_claude_settings_takes_no_words`: `ws claude-settings now` in a task is a finding.
    `the_real_checkout_with_a_pin_passes` copies a fixed list of parts: `dotfiles/claude` joins it here, or the switch would
    fail this test.
  - `workflows.rs`, `ci_runs_when_what_the_real_checkout_tests_read_changes`: add `dotfiles/claude/settings.*.json`. It
    fails until both path lists of `ws-ci.yml` have it. (Not all of `dotfiles/claude`: the weekly bump changes `CLAUDE.md` there.)
- [ ] **Step 2:** run the three test files. Expected: FAIL, "no case runs `ws claude-settings`" among them.
- [ ] **Step 3: implement**; set the version to 0.3.0; add the command to `CLAUDE.md`'s `ws` section with the rule that only
  `provision::settings` knows the merge.
- [ ] **Step 4:** `cargo test --workspace --locked --no-fail-fast`, `cargo clippy --workspace --all-targets --locked -- -D
  warnings`, `cargo fmt --all --check`, and the lint. Expected: all pass.
- [ ] **Step 5: commit** `ws 0.3.0: ws claude-settings`; open the pull request with the line count.
- [ ] **Step 6, after the approved merge:** `ws-release.yml` publishes 0.3.0 and opens the pin's pull request. Verify the release
  as in phase 2 (checksums, attestation for both archives, and a wrong-digest control), and time the command 100 times in a
  scratch home on each host with the released binary, against section 9.2's objectives. Report; the pin's merge is a
  separate approval.

**Rollback of 3.1a:** nothing calls the command, so leave the pin. (A reverted pin does not stay reverted: the daily run of
`ws-release.yml` proposes the highest release again.)

## Stage 3.1b: Claude settings, the switch

### Task 1.4: the callers

**Files:** Modify `tasks/claude` (step 3 moves to the start), `config.windows.toml` (`claude-settings-win`), `bootstrap.ps1`
(`Invoke-ClaudeSettingsMerge`), `scripts/test-claude-settings-merge.ps1` (its last two cases move, see step 1),
`scripts/ws-install-check.sh`, `scripts/ws-install-check.ps1`, `.github/workflows/ws-compat.yml` (the case names),
`config.toml` (the comment at line 171), `README.md`, `docs/claude/verification.md`, `CLAUDE.md`.
Create `scripts/test-claude-settings-callers.ps1` and list it in `scripts/check-ps.ps1` and `lint.yml`'s `windows-http` job.

- [ ] **Step 1: failing tests:**
  - `ws-install-check.sh` and `.ps1`, a new case `settings` **after `hooks`** (which writes `miserc.toml`; without it Windows does
    not load `config.windows.toml`): in the check's scratch home, with an older `ws` stand-in first on `PATH`, run the tree's own
    `claude-settings-win` with `mise run --skip-tools` (Windows), or `tasks/claude` with a stand-in `claude` that exits 0, so that
    nothing is downloaded (Linux; the task's other steps are soft in a bare container). Assert: the enforced hooks are in the file, the
    stand-in was not started, and with a damaged `settings.json` the task's exit is 0 and the file is unchanged. On Linux also: with a
    `claude` stand-in that fails, the hooks are there all the same (problem 13).
  - `test-claude-settings-callers.ps1`, with stand-ins for `mise`: the post-tools hook runs `claude-settings-win`;
    `Invoke-ClaudeSettingsMerge` runs `mise -C <home> run --skip-tools claude-settings-win` after `miserc.toml` exists, also for
    `-SkipDotfiles -SkipToolInstall`; a failing task, or no mise, is a warning and does not stop `bootstrap.ps1`.
- [ ] **Step 2:** run both. Expected: FAIL (the old scripts run).
- [ ] **Step 3: change the callers.**
  - `tasks/claude`, as its first step:
    `dir="$(mise -C "$HOME" where github:ArrushC/workstation)" && "$dir/ws" claude-settings || echo "  ! ws claude-settings failed: ~/.claude/settings.json left as it was" >&2`
  - `config.windows.toml`: `run_windows = '"{{ tools["github:ArrushC/workstation"].path }}\ws.exe" claude-settings || exit /b 0'`
    and `run = "true"`.
  - `bootstrap.ps1`: the function calls `Initialize-MiseEnv` when `miserc.toml` is not there, then the task. Its call stays where it is,
    for every kind of run.
  - `README.md`: the settings paragraph says that the repository's list replaces `permissions.allow` and that `ws` prints what it
    removes (decision 7); line 156 (`-MaintenanceOnly`) says that the merge needs mise and the pinned `ws`.
- [ ] **Step 4:** run both again, `mise run lint`, and the gate of the pinned release on the tree (`ws check-repo .`).
  Expected: PASS; no findings.
- [ ] **Step 5: commit** `The Claude settings merge runs in ws`; pull request.

### Task 1.5: host acceptance

- [ ] **Step 1: before each update,** record on WSL, RHEL and Windows: SHA-256 and mode of `~/.claude/settings.json`, its key
  paths (names only, no values), and the tree's status. Keep a private copy of the file outside the checkout.
- [ ] **Step 2: the ordinary update,** by the owner or on the owner's approval, one host at a time: WSL, then RHEL, then Windows.
- [ ] **Step 3: after it,** check: every key path of before that the enforced layer does not name is there with an equal
  value, but for the permission rules `ws` printed; the guard hooks are first in their events; mode 0600 on Linux; a second update leaves the file's bytes and
  modification time as they are.
- [ ] **Step 4:** write the evidence (`docs/superpowers/specs/<date>-ws-phase3-evidence.md`, begun here and continued by
  later stages, as phase 2's was; no private name or value) and ask for acceptance.

**Rollback of 3.1b:** revert the pull request and update. The old scripts are still in the tree and read the same file.

## Stage 3.1c: Claude settings, the deletion

### Task 1.6

**Files:** Delete `scripts/lib/claude-settings-merge.sh`, `scripts/lib/claude-settings-merge.jq`,
`scripts/claude-settings-merge.ps1`, `scripts/test-claude-settings-merge.sh`, `scripts/test-claude-settings-merge.ps1`.
Modify `crates/ws/tests/provision_settings.rs`, `provision_old.rs`, `scripts/check-invariants.sh` (the self-test list),
`scripts/check-ps.ps1`, `lint.yml`, `scripts/ci-scope.sh`, `scripts/test-ci-scope.sh`, `docs/claude/verification.md`, `CLAUDE.md`.

- [ ] **Step 1:** in `provision_settings.rs`, turn `the_merge_is_the_filters` into
  `forty_cases_with_their_results`: 40 of the generated triples, chosen to cover each rule, with the results written out as
  literals (they were the filter's). The two property tests keep the generator and all 2,000 cases.
- [ ] **Step 2:** map the old tests' cases (12 checks in `.sh`, 11 cases in `.ps1`) to the new ones in the pull request's text. A case
  with no home is added, not dropped.
- [ ] **Step 3:** delete the files and their mentions. `rg --hidden -n 'claude-settings-merge' -g '!.git' -g '!docs/superpowers/**' -g '!.claude/memory/**'`
  (without `--hidden`, `.github` and `.claude` are not searched).
  Expected: no output.
- [ ] **Step 4:** the workspace tests and the lint. Expected: PASS. **Commit** `Delete the jq settings merge`; pull request.

**Rollback of 3.1c:** revert this pull request, then 3.1b's.

---

## Stage 3.2a: dependency environments, the program (release 0.3.1)

### Task 2.1: inputs, key and launchers

**Files:** Create `crates/ws/src/provision/environments.rs`, `crates/ws/src/provision/launchers.rs`.
Test: `crates/ws/tests/provision_environments.rs`.

**Interfaces:**

```rust
// provision::environments
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind { Python, Lsp }
/// Raised when the way of building changes, so that every host builds again.
pub const RECIPE: u32 = 1;
pub struct Manifest {
    pub inputs: Vec<(&'static str, Vec<u8>)>,   // the two files, in a fixed order
    pub launchers: Vec<(String, String)>,       // command name, path below the generation
    pub check: Vec<String>,                     // Python: modules to import. Lsp: empty
}
pub fn manifest(repo: &Path, kind: Kind) -> Result<Manifest, String>;
pub fn key(kind: Kind, runtime: &str, inputs: &[(&str, Vec<u8>)]) -> String;

// provision::launchers
pub fn text(argv: &[String], windows: bool) -> String;
/// Writes `<dir>/<name>` (`.cmd` on Windows) unless it already is that. True when it wrote.
pub fn write(dir: &Path, name: &str, argv: &[String]) -> std::io::Result<bool>;
```

The key is the first 20 hex digits of the SHA-256 of `"{RECIPE}\n{kind}\n{runtime}\n"` (`kind` is `python` or `lsp`), then for
each input `"{name}\n{length}\n"` and its bytes.

- [ ] **Step 1: failing tests:**
  - `the_key_is_fixed`: `key(Python, "/r/python", [("pyproject.toml", "a"), ("uv.lock", "b\n")])` is `6c98ad77acf33b0970dd`;
    `key(Lsp, "/r/node", [("package.json", "{}"), ("package-lock.json", "{}")])` is `c37f420b7a041f22d930`. One changed byte in
    any field changes it, and moving a byte from the end of one input to the start of the next changes it.
  - `the_servers_come_from_the_lock`: for the committed `package-lock.json`, the ten command **names** of today, written out in the
    test. Their paths are compared with `LSP_BINS` only while the old script exists. So a bump that moves an entry point passes,
    and one that adds or drops a command fails until a person has looked at it and changed this list; no release is needed for that.
  - `a_lock_that_cannot_be_followed_is_refused`: `lockfileVersion` 2; a direct dependency without its
    `packages` entry; `bin` as text; a path with `..`; an absolute path; two dependencies with one command name; a name another program has (`RESERVED`: `node`, `npm`, `npx`,
    `corepack`, `ws`, `mise`, `hc`, `hcs`, `herdr-core`, `claude`, `clice`, `docker`, `wpy`), which also holds for
    `[tool.workstation]`'s launchers.
  - `the_python_lists_come_from_the_manifest`: `launchers` and `check` in order, after `wpy`; refused when the table is
    missing, a list is empty, or a name is not `[A-Za-z0-9][A-Za-z0-9._-]*` (launchers) or
    `[A-Za-z_][A-Za-z0-9_]*` (modules).
  - `launcher_text_is_the_pythons`: for argv with a space, `'`, `"`, `$`, `%`, `&` and a non-ASCII letter, the same bytes as
    `tool-env.py`'s `launcher` for both systems (run through the old script on its own system; the other system's text is
    written out).
  - `a_launcher_starts_from_an_odd_home` (review focus 1): `launchers::write` into, and naming a stand-in under, a directory of the
    world named `o'brien 100% dir`; the launcher starts it with the arguments `a b`, `%PATH%`, `'` and an empty one, all received as
    given. On Windows the command line is `cmd /d /s /c "<launcher and arguments>"`, passed with `raw_arg`, and `%PATH%` is left
    out, because `cmd` expands it before the launcher runs.
  - `an_unchanged_launcher_is_not_written`, and `a_launcher_that_lost_its_exec_bit_is_written` (Unix).
- [ ] **Step 2:** `cargo test -p ws --test provision_environments`. Expected: FAIL to compile.
- [ ] **Step 3: implement** (`core::process::posix_join` is the `sh` quoting).
- [ ] **Step 4:** the same command. Expected: PASS. **Step 5: commit** `ws: the dependency environments' inputs and launchers`.

### Task 2.2: the sync

**Files:** Modify `environments.rs`, `crates/ws/src/core/owned.rs` (`random` becomes `pub(crate)`). Test:
`provision_environments.rs`.

**Interfaces:**

```rust
pub struct Places { pub root: PathBuf, pub launchers: PathBuf }
pub struct Runtimes { pub python: PathBuf, pub uv: PathBuf, pub node: PathBuf }
pub fn runtimes(kinds: &[Kind]) -> Result<Runtimes, String>;    // the needed `mise which` calls at the same time
pub fn places(kind: Kind, node: Option<&Path>) -> Result<Places, String>;

pub enum Failure {
    Failed { why: String, written: Vec<String> },   // the launchers written before it failed
    Interrupted,
}
pub struct Synced { pub generation: String, pub built: bool }
pub fn sync(repo: &Path, kind: Kind, places: &Places, runtimes: &Runtimes, rebuild: bool, watch: &Watch) -> Result<Synced, Failure>;
```

`watch` is `core::delegate::Watch`, started once in `main` before the first question to mise.

- [ ] **Step 1: failing tests.** The first group is run by the old script and by the binary in two equal worlds and compared (exit
  status, each stand-in's arguments, directory and named variables, files, modes, generations), after `Seen::without_keys`. The named
  differences are: the key; `-I`; the messages; the time and order of the `mise which` calls (the binary asks for all at once, the
  Python asks for node only after the Python environment); the byte the Python writes into `.install.lock` on Windows; and the
  order in which the server launchers are written, which shows only in the failed-publication case, where each side is held to
  its own order.
  - From `test-tool-env.py`, by the same names: `repeat_reuses_generation_and_repairs_launcher`,
    `changed_lock_publishes_new_generation_and_keeps_old`, `failed_install_keeps_working_launchers_and_retry_succeeds`,
    `failed_smoke_does_not_publish`, `failed_publication_keeps_the_record_and_a_rerun_completes_it`,
    `rebuild_new_path_is_not_relocated_and_is_reused`, `python_uses_locked_sync_with_selected_runtime`,
    `damaged_published_generation_is_rebuilt_beside_it`, `published_generation_without_marker_is_never_rebuilt_in_place`,
    `failed_rebuild_of_unmarked_published_generation_changes_nothing`,
    `unrecorded_generation_the_launchers_run_is_not_rebuilt_in_place`,
    `failed_validation_publishes_nothing_and_leaves_no_partial_generation`, `corrupt_record_is_rebuilt`,
    `repeat_install_with_nothing_changed_renames_nothing`.
  - New: `a_second_sync_waits_and_finds_the_work_done`: uv held by its stand-in; the second process says once that it waits; after
    the release both exit 0 and uv was started once.
  - `a_wait_that_runs_out_changes_nothing`: bound 300 ms through `WS_DEBUG_TOOL_ENV_WAIT_MS` (debug builds only, as
    `WS_DEBUG_REGISTRY_LOCK_MS`); exit 1; the message names the lock file; no file changed. `the_wait_is_for_the_whole_command`:
    with `all --clean` and the second root's lock held, the time already waited for the first counts.
  - `an_old_sync_and_a_new_one_exclude_each_other`: both ways round, Linux and Windows, with the Python's process holding or
    asking. The binary waits for the Python; the Python fails at once against the binary, on Windows at the byte it writes before
    it locks. (That std's lock and `msvcrt.locking` exclude each other is already measured: phase 1's evidence, stage 3.)
  - `ctrl_c_ends_the_build_and_leaves_nothing`: an interrupt to the process group while uv holds: 130, no unmarked directory, the
    published environment unchanged. `ctrl_c_while_waiting_for_the_lock`: 130 within a second.
  - `killed_during_a_build`: `ws` killed by its handle; the next sync builds beside what was left and publishes.
  - `stopped_between_marker_and_record`: the state is made by hand, as section 5.4's rows 3 and 4 leave it. With the plain key's name
    the next sync starts no uv or npm and finishes the launchers and the record. After a `--rebuild` every launcher is back on the
    old generation. After a repair, the damaged generation fails its check again and one more is built.
  - `a_way_of_building_has_its_number`: for `RECIPE` 1, the exact arguments of uv and npm, the variables set for them, the files
    copied, and the arguments of the check, written out; the failure message ends "if this is meant, raise RECIPE".
  - `the_persons_network_settings_reach_uv_and_npm` (review focus 2): `HTTPS_PROXY`, `SSL_CERT_FILE`, `NODE_EXTRA_CA_CERTS`,
    `UV_INDEX_URL` and `npm_config_registry`, set by the case, are recorded by both stand-ins as set.
  - `a_python_path_does_not_change_the_check`: `PYTHONPATH` set by the case; the check's arguments begin `-I -c`.
  - `what_stands_at_a_launchers_place` (review focus 3): a link to another program is replaced and its target is untouched; a
    directory gives exit 1, the message names it, `current.json` is unchanged.
  - `a_failure_says_which_launchers_were_written`: with a failure at the third launcher, the first two names; with a failed
    build, "nothing was changed".
- [ ] **Step 2:** `cargo test -p ws --test provision_environments`. Expected: FAIL to compile.
- [ ] **Step 3: implement.** Order inside the lock: read the record; choose the generation; check or build; launchers; record.
  The choice is one function without effects, `choose(record, key, state_of, rebuild) -> Choice` with
  `Choice::{Check(name), Build(name)}`, tested by a table of the rows of `tool-env.py:229–246`. After a failed or interrupted build
  the directory is removed only when the tool has ended; if it cannot be removed, that is said. The LSP check
  is: every launcher's file exists, then `--version` of `typescript-language-server` and `tsc`, as today.
- [ ] **Step 4:** the same command. Expected: PASS on both systems. **Step 5: commit** `ws: build and publish the dependency environments`.

### Task 2.3: cleaning and status

**Files:** Modify `environments.rs`; test in `provision_environments.rs`.

**Interfaces:**

```rust
pub struct Cleaned { pub removed: Vec<PathBuf>, pub left: Vec<(PathBuf, String)> }
pub fn clean(places: &Places, watch: &Watch) -> Result<Cleaned, String>;
pub struct Status { pub problems: Vec<String>, pub notes: Vec<String>, pub generations: usize, pub runtimes: usize }
impl Status { pub fn line(&self) -> String; pub fn code(&self) -> u8; }
pub fn status(repo: &Path) -> Result<Status, String>;
```

- [ ] **Step 1: failing tests:**
  - By the old names: `clean_keeps_only_the_published_generation`, `clean_reports_a_generation_it_could_not_remove`,
    `clean_without_a_published_generation_removes_nothing`, `without_clean_nothing_is_removed`,
    `status_reports_published_and_reclaimable`, `failed_cleanup_exits_nonzero_and_skips_prune`,
    `successful_cleanup_prunes_once`, `one_environment_never_prunes`.
  - `a_removal_begins_with_the_marker`: a generation that cannot be removed whole (Unix: a directory of mode 0500 in it; Windows: a
    file held open) has no `.complete` afterwards.
  - `clean_never_leaves_its_root`: a generation-like name that is a link to a directory: the link goes, the target stays. Names
    that are not `^[0-9a-f]{20}(-[0-9a-f]{8})?$` stay.
  - `every_launcher_is_looked_at`: one launcher other than the first names an older generation: 1, naming it.
  - `a_generation_deleted_by_hand` (review focus 4): 1; then a sync builds and exits 0.
  - `status_counts_what_mise_would_prune`: from `mise ls --prunable --json`; when that call fails or is not JSON, the line
    says that runtimes were not counted, and the code is that of the rest.
  - `status_changes_nothing`: the world before and after is equal, with an install lock held by another process.
- [ ] **Step 2 to 4:** as in task 2.2. **Step 5: commit** `ws: clean up and report the dependency environments`.

### Task 2.4: the command, the gate, the real tools, the release

**Files:** Modify `cli.rs`, `checkrepo.rs`, `tests/no_python.rs`, `tests/checkrepo.rs` (`environments` joins the parts that
`the_real_checkout_with_a_pin_passes` copies), `scripts/test-tool-env-real.py`, `.github/workflows/ws-ci.yml` and
`crates/wsdev/tests/workflows.rs` (`environments/**`), `crates/ws/Cargo.toml`, `Cargo.lock` (0.3.1), `CLAUDE.md`.

**Interfaces:**
- `provision::environments::main(args: &[OsString]) -> ExitCode`, through `guarded(None, …)`; words and exit statuses as in
  section 4.2.
- `provision::environments::words(args: &[String]) -> Result<Asked, String>`, used by the command and by the gate.
- `checkrepo::environment_inputs(tree, invocations)`, contract name `dependency environments`; it calls `manifest` for both kinds.
- `scripts/test-tool-env-real.py --ws <path>`: the same checks through that binary in a scratch home and checkout copy.

- [ ] **Step 1: failing tests:**
  - `the_words`: a table: none, `all`, `python`, `lsp`, `status`, `--rebuild`, `--clean`, both, before or after the kind; 2 for
    `env`, two kinds, `status --clean`, `--upgrade`.
  - `reshim_follows_the_servers_only`: `mise reshim` once after `all` or `lsp`, never after `python`, and not after a failure.
  - `python_fails_and_the_servers_are_not_tried`: as today, the first failure ends `all`.
  - `no_python.rs`: `tool-env lsp` and `tool-env status` run with no Python anywhere and never ask mise for one.
    `pythons_asked_for` refuses every `mise which` but restic's today; it now also allows exactly `which node` and `which uv`, for this
    command alone. `tool-env python` is listed as the one command whose work is a Python, with a test of its own: by
    `WSFAKE_RECORD_SELF`, the only Python started is the generation's, by its absolute path, never a tripwire.
  - `tests/checkrepo.rs`: `a_tree_that_syncs_must_have_its_inputs` (each refusal of task 2.1 is one finding; none in a tree that
    does not call the command); `the_gate_knows_the_words_of_tool_env` (`tool-env env` in a task is a finding; `tool-env all` is not).
- [ ] **Step 2:** run them. Expected: FAIL. **Step 3: implement.**
- [ ] **Step 4: the real tools.** `test-tool-env-real.py` gains `--ws`. It makes one scratch directory with a home, mise directories of its
  own (`MISE_DATA_DIR`, `MISE_CONFIG_DIR`, `MISE_STATE_DIR`, `MISE_CACHE_DIR`), uv and npm caches and a checkout copy (`config.toml` and
  `environments/`, with `[tool.workstation]` added when the tree has none yet), and sets `WS_REPO`. It installs node, python and uv
  there with the lock file off, then **stops with an error unless `mise which node` answers with a path inside the scratch
  directory**: the server launchers are written beside that node. Then: `ws tool-env all` twice, the second building nothing;
  `wpy -c "import duckdb, polars, textual"`; the TypeScript session as now. `ws-ci.yml`'s `rust` job runs it on both systems with the
  binary it built, in a step with its own `MISE_ENV`, `MISE_LOCKFILE=false` and `MISE_LOCKED=0`: at job level they would reach
  `cargo test`. Expected: `PASS: locked installs, …`. The old way of calling the script stays until 3.2c.
- [ ] **Step 5:** whole suite, clippy, format, lint. **Commit** `ws 0.3.1: ws tool-env`; pull request with the line count.
- [ ] **Step 6, after the approved merge and release:** verify the release as in 3.1a. On each host, with the released
  binary and the script of step 4, whose isolation is the point (it downloads node, python and uv again): one cold sync, one repeat,
  one `status`; measure uv's and npm's part and `mise reshim`, which section 15 lists as not known. Before and after, compare the
  hashes of the host's live launchers: they must be equal.
  Report against section 9.2. The pin's merge is a separate approval.

**Rollback of 3.2a:** as 3.1a.

## Stage 3.2b: dependency environments, the switch

### Task 2.5: the callers

**Files:**
- Delete `tasks/tool-env`, `tasks/python-env`.
- Modify `config.toml` (`python-env`, both systems), `config.linux.toml` (`tool-env`), `config.windows.toml` (`tool-env-win`),
  `environments/python/pyproject.toml` (`[tool.workstation]`), `tasks/health` (the "dependency envs" row),
  `.github/workflows/disk-budget.yml`, `.github/workflows/lint.yml` (`dependency-environments`), `scripts/ci-scope.sh`,
  `scripts/test-ci-scope.sh`, `scripts/check-invariants.sh`, `scripts/ws/actions.toml` (the two `python-env` actions lose
  `os = ["linux"]`), `scripts/ws-install-check.{sh,ps1}`, `README.md`, `docs/claude/verification.md`, `CLAUDE.md`.

- [ ] **Step 1: failing tests.**
  - `ws-install-check` case `settings` becomes `tasks` and also runs `mise tasks validate` and
    `mise run --skip-tools python-env --no-such-flag`: exit 2 from `ws`, which shows that words reach the pinned binary. (Without
    `--skip-tools`, mise would first install every missing tool.)
  - `check_tool_environments` asserts that `tool-env`, `tool-env-win` and `python-env` name the binary by the template and that no task,
    hook or workflow names `scripts/tool-env.py`, that path exactly: `lint.yml` still runs `scripts/test-tool-env.py` until 3.2c.
  - `test-ci-scope.sh`: `config.toml` and `environments/python/uv.lock` need `tool_env`, as now; `scripts/tool-env.py` stays listed until
    3.2c.
- [ ] **Step 2:** run them. Expected: FAIL.
- [ ] **Step 3: change the callers.**

```toml
# environments/python/pyproject.toml
[tool.workstation]
launchers = ["textual", "typer"]
check = ["textual", "textual_dev", "click", "rich", "httpx", "pydantic", "typer", "polars", "duckdb"]

# config.toml
[tasks.python-env]
description = "Build the locked scripting environment (wpy, textual, typer); --rebuild builds it again from the same lock"
run = '"{{ tools["github:ArrushC/workstation"].path }}/ws" tool-env python'
run_windows = '"{{ tools["github:ArrushC/workstation"].path }}\ws.exe" tool-env python'

# config.linux.toml; config.windows.toml has run_windows with \ws.exe, and run = "true"
[tasks.tool-env]
description = "Sync the locked Python and language-server environments; --clean then deletes superseded ones and prunes unused runtimes"
run = '"{{ tools["github:ArrushC/workstation"].path }}/ws" tool-env all'
```

  - `tasks/health`: `env_out=$("$(mise -C "$HOME" where github:ArrushC/workstation)/ws" tool-env status 2>&1) || env_rc=$?`
  - `disk-budget.yml`: `mise exec github:ArrushC/workstation -- ws tool-env all` with `WS_REPO` set to the workspace; the paths lose
    `scripts/tool-env.py`. (Its mise directories are already scratch.)
  - `lint.yml`'s `dependency-environments`: also install `github:ArrushC/workstation`, with the job's token, then
    `test-tool-env-real.py --ws "$(mise where github:ArrushC/workstation)/ws"` (`ws.exe` on Windows). So a weekly bump of a lock is tried
    with the released binary that hosts will use.
  - `README.md` lines 13, 136, 342–348 and 1081: the task is the same on both systems; the raw `python …tool-env.py` lines go; one
    sentence says that the environments are built once more after this update; and the promise in line 342 is limited to what 5.4 says
    about a generation made by `--rebuild` or a repair.
- [ ] **Step 4:** `uv lock --check` in `environments/python` (the lock does not change), the lint, both install checks, `ws check-repo .` with
  the pinned release. Expected: PASS; no findings.
- [ ] **Step 5: commit** `The dependency environments are built by ws`; pull request.

### Task 2.6: host acceptance

- [ ] **Step 1: before,** on each host: `current.json` of both roots, the list and hashes of the launchers, the generations,
  `tool-env.py status`, free space.
- [ ] **Step 2: the ordinary update,** one host at a time, on the owner's approval. Expected: one build of each environment.
- [ ] **Step 3: after,** check: every launcher names the new generation; `wpy -c "import textual, polars, duckdb"`; each language server's
  `--version`; `ws tool-env status`; the old generations are still there; a second update builds nothing and rewrites no launcher; the
  health row is right.
- [ ] **Step 4: at the owner's choice,** `--clean` on each host, and the one command that removes the inert old virtual environment
  (section 11), given as text with the paths found on that host. Not run by an agent.
- [ ] **Step 5:** add to the evidence; ask for acceptance.

**Rollback of 3.2b:** revert the pull request and update. The old key's generation is republished without a download unless `--clean`
ran; then it is built again.

## Stage 3.2c: dependency environments, the deletion

### Task 2.7

**Files:** Delete `scripts/tool-env.py`, `scripts/test-tool-env.py`. Modify `provision_environments.rs`, `provision_old.rs`,
`scripts/test-tool-env-real.py` (only `--ws` is left; rename to `scripts/test-environments-real.py`), `check-invariants.sh`,
`ci-scope.sh`, `test-ci-scope.sh`, `scripts/test-python-fonts.ps1` (a comment), the workflows, the documentation, and the repository
memory `project-tool-env-rollout.md`.

- [ ] **Step 1:** each differential case becomes an ordinary one: what the old script did there (arguments, files, exit status) is written out as the
  expected value. `an_old_sync_and_a_new_one_exclude_each_other` becomes a test against a helper that takes `flock` or
  `msvcrt.locking` on the file as the old script did: a host that has not been updated for a while can still have one running.
- [ ] **Step 2:** the pull request lists the 31 old cases with the new name of each. The five about renames are
  `atomic_rename.rs`'s; `concurrent_installer_refuses_before_work` is replaced by the two waiting tests (decision 4);
  `windows_launcher_quotes_spaces_and_literal_percent` is `launcher_text_is_the_pythons`, with its text written out;
  `only_a_failed_sync_reports_partial_publication` is `a_failure_says_which_launchers_were_written`.
- [ ] **Step 3:** delete. `rg --hidden -n 'tool-env\.py' -g '!.git' -g '!docs/superpowers/**' -g '!.claude/memory/**'`. Expected: no output.
- [ ] **Step 4:** workspace tests, lint, both real-tool jobs. Expected: PASS. **Commit** `Delete tool-env.py`; pull request.

**Rollback of 3.2c:** revert this pull request, then 3.2b's.

---

## Stage 3.3: the tool list

### Task 3.1 (decision 2 as B): repair the generator

**Files:** Modify `scripts/gen-tool-memory.sh`, `scripts/check-invariants.sh` (`check_tools_block`, `pin_vars_reachable`, the self-test
list), `docs/claude/verification.md`, `CLAUDE.md`. Create `scripts/test-gen-tool-memory.sh`.

**Interfaces:** `gen-tool-memory.sh [--check]`; `MEMFILE` stays, for the hook's test and this one. Exit 0; 1 when refused, or stale with
`--check`; 2 for another argument.

- [ ] **Step 1: failing tests** in `test-gen-tool-memory.sh`, on scratch files through `MEMFILE` and scratch copies of the three configs:
  - `one_pair_or_refused`: no marker, no END, no START, END first, two pairs: exit 1, a message naming the file, the bytes unchanged.
  - `the_mode_is_kept` (0644 and 0600), `crlf_is_kept`, `the_last_line_without_a_newline_is_kept`.
  - `nothing_is_written_when_nothing_changed`: the same inode and modification time.
  - `check_writes_nothing`: 0 when equal; 1 when stale, with the first lines that differ.
  - `every_version_pin_is_listed`: a second `[vars]` key `other_version = "1"` gives the line `` - `other` 1 `` before `claude`.
  - `the_block_of_this_tree_does_not_change`: the committed `dotfiles/claude/CLAUDE.md` passes `--check`.
- [ ] **Step 2:** `bash scripts/test-gen-tool-memory.sh`. Expected: FAIL on every case but the last.
- [ ] **Step 3: repair.** The splice moves from awk into the Python the script already starts, which reads and writes bytes: it counts the
  markers, takes the START line's ending, compares, and writes a temporary file beside the target with the target's mode before the
  rename. The host pins are a loop over the keys that end in `_version`. `check_tools_block` runs `--check` instead of making a copy, and
  the third condition of `pin_vars_reachable` goes.
- [ ] **Step 4:** the test, `bash .claude/hooks/test-hooks.sh`, `bash scripts/test-ws-pin.sh` and the lint. Expected: PASS.
- [ ] **Step 5: commit** `gen-tool-memory.sh: refuse a file without one pair of markers`; pull request. The design's phase table gets its line:
  the tool list's move to Rust is phase 6's.

**Rollback:** revert. The block's text is the same before and after.

**If the owner chooses A instead,** its task-level plan is written then. The review of this plan found what it must settle: the starter has to
ask for the version pinned in the tree being edited, not the live checkout's (`mise where …@<version>`), and say what to do when that
version is not installed; `ws-pin.sh` has to install the release it has just locked, and then check again that no other tool's lock entries
changed; the first case of `test-hooks.sh` uses `MEMFILE` on the real checkout and would otherwise write to it; the lint, bump and pin jobs
need the pinned `ws`, installed with the lock file off; and the CI installs should be merged first, by themselves.

---

## Stage 3.4: evidence and assessment

### Task 4.1

**Files:** Create `docs/superpowers/specs/<date>-ws-phase3-assessment.md`; modify the design document's phase table (phase 3
done) and `.claude/memory/project-ws-rust-migration.md`.

- [ ] **Step 1:** measure section 9.1's table again with the final release and the same method, on the three hosts, read-only or in scratch homes.
- [ ] **Step 2:** write the assessment as phase 2's: each requirement and problem of section 3 with its evidence; each decision as carried out; lines
  removed and added against decision 11; objectives met or missed; what was found and not done.
- [ ] **Step 3:** an independent fact-check of the document, then its pull request. Phase 4 needs its own authorisation.

---

## Where the spec is covered

| Spec | Task |
|---|---|
| 3, problems 1, 3 to 7 | 1.1, 1.2 |
| 3, problem 2 | 0.3 (rename), 1.2 |
| 3, problems 8 to 10 | 2.2, 2.3; 9 by 2.5 |
| 3, problems 11, 12 | 3.1 |
| 3, problem 13 | 1.4 (Linux; on Windows it stays, as 6.3 says) |
| 4.2 to 4.4 commands, tasks, gate | 1.3, 1.4, 2.4, 2.5 |
| 4.5 no circular dependency | 1.4 and 2.5 (`ws-install-check` in clean containers) |
| 5.1 to 5.5 | 2.1 to 2.4 |
| 6.1 to 6.3 | 1.1 to 1.4 |
| 7.1, 7.2 | 3.1 |
| 9 | step 6 of 1.3 and 2.4; 4.1 |
| 10 | 0.1 to 0.3 and each component's tests |
| 11 | the stage table; rollback notes; 1.5, 2.6 |
| 13 | no task: nothing of phases 4 to 6 is built here |
