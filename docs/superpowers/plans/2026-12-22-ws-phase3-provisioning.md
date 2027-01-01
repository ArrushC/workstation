# ws phase 3: provisioning helpers. Implementation plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Status: the design's direction and its decisions are approved (2026-12-22), and this plan carries out the owner's final points. No stage is
authorised.** Each stage, 3.0 first, starts only on the owner's word, and each merge, release, pin and host update has its own approval, as in phase 2.

**Goal:** `ws` builds the dependency environments and merges the Claude settings, the Python, jq, bash and PowerShell
that do it today are deleted, and the tool-list generator no longer damages files.

**Architecture:** One module directory, `crates/ws/src/provision/`, behind two hidden commands. Tasks start the
pinned binary through mise's `tools` template. Each of the two components ships in three steps: the program and
its pin, then the callers, then the deletion, with `main` working after every merge.

**Tech stack:** Rust (the pinned toolchain; crates already in `crates/ws/Cargo.toml`), mise 2026.12.0, uv, npm,
GitHub Actions.

**Spec:** `../specs/2026-12-22-ws-phase3-design.md`. Section numbers below are the spec's. Read both.

## Global constraints

- No new dependency in any `Cargo.toml` but one: `windows-sys` 0.101.0, on Windows only, for `provision::folder` and `core::owned` (the owner's exception of 2026-12-23, design 4.1). A new use of it elsewhere, another feature or another version is a new decision.
- **Size:** counted as section 12.2 says. The target is about 1,000 lines, and it is a budget for complexity: readability, error handling and
  tests are never cut for it. **The review at 1,300 is mandatory: the count is taken at every commit of 3.1a and 3.2a, and the work stops where it
  reaches 1,300, however early.** The forecast (about 1,675) is not an approved budget. Besides that, a review is planned after stage 3.1a (R1). Each pull request states the running total. (That review was held on 2026-12-23, before S3. The next mandatory checkpoint, at 2,300, was passed in S4 by a file written in one piece and counted afterwards.
  **The present one is at 2,800,** unfinished work counted, and the count is taken before and after each change: 12.2.)
- A change to a release input (`crates/ws/src`, `build.rs`, the manifests, `Cargo.lock`, the toolchain,
  `.cargo/config.toml`, `ws-release.yml`) carries a version bump. A change only under `crates/ws/tests` does not.
- The two-step rule: no file on `main` calls a command that the pinned release does not have.
- **Two checks stay for the whole rest of the migration** (the owner, 2026-12-28): an interpreter is started only by its approved absolute path, which the test runner demands and holds with tripwires; and a change of the program is counted by a program in a scratch copy, and refused there if it goes over the limit, before it is applied. Both are tools of the development machine and no part of the repository.
- A test that reads a file of the checkout adds that path to both lists of `ws-ci.yml` in the same pull request (`crates/wsdev/tests/workflows.rs` holds the lists together).
- `scripts/ws/ws.py`, its tests and `tests/ws/old_wrappers/` are not touched (stage 2.8b).
- Never weaken `World::refuse_unless_isolated`, set `WS_BLESS*`, or change an accepted fixture or digest.
- **No message, log, test name or evidence holds a permission rule or another value from a person's settings.** Numbers, list names, and a line and
  column only. Test data is made up. That holds for `question.json` above all: it is private on both systems, and nothing reads it to decide (6.5).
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

**Where a test lives.** The files under `crates/ws/tests` use only what is public, and everything that starts `ws` or an old script goes through a `World` there. A test that needs a *seam* (it acts between two writes or between a look
and a removal, gives the random part, or makes a system call fail) stands in the module's own `tests`, as `workspace::lock`'s do: the seam is a parameter of a private inner function (`…_with`), the test works in a new directory of its own
and starts no program. Those are marked *(in the module)*.

**Running the tests.** `ws-ci.yml`'s `rust` job runs every `cargo test` below on Linux and Windows. On the
development host the toolchain that `mise run rust-toolchain` installs can run the Linux side. "Expected: FAIL"
means the named test fails for the reason given, not that something else broke.

## Review focus

Five things a person can meet that the spec implies but does not spell out. Each has a test in the task named.

1. **A home directory with a space, a quote or `%` in its path:** every launcher still starts, and is still recognised as ours. (Task E2)
2. **A company network:** proxy, certificate and index variables reach uv and npm unchanged. (Task E3)
3. **`/config` or `/theme` changes the file every day:** each update restores the enforced value with a copy, and the fifty copies never push out the
   dotfiles' own. (Task S4)
4. **A published generation deleted by hand:** `status` says 1, and the next sync builds a new one. (Task E4)
5. **A person resolves a permission conflict on one host only:** the other hosts still report theirs, nothing on the first asks again, and the first one's state is no answer on another. (Task S3)

## Stages, pull requests and approvals

In this order. The stage numbers are the first draft's names and are kept.

| Stage | Pull requests | Release | Tasks | Hosts |
|---|---|---|---|---|
| 3.0 Test groundwork | 1 | none | G1–G3 | none |
| 3.3 Tool list: repair | 1 | none | L1 | none |
| 3.1a Settings: program | 1 + pin | 0.3.0 | S1–S5 | none |
| **Correction: a failed replacement** | 1 + pin | 0.3.1 | `2026-12-28-ws-registry-correction.md` | none |
| 3.1b Settings: switch | 1 | none | S6, S7 | one update each, acceptance |
| 3.1c Settings: deletion | 1 | none | S8 | none |
| *Review of the size* | none | none | R1 | none |
| 3.2a Environments: program | 1 + pin | 0.3.2 | E1–E5 | none |
| 3.2b Environments: switch | 1 | none | E6, E7 | one update each, acceptance |
| 3.2c Environments: deletion | 1 | none | E8 | none |
| 3.4 Assessment | 1 | none | A1 | read-only measurements |

*The correction* is a release of its own (the owner, 2026-12-28): after 0.3.0, and before 3.1b is activated. It is about the workspace registry and what shares its way of writing, not about this phase's scripts. It is on the branch `ws/0.3.1-registry-correction` (a draft pull request of 2026-12-29), not finished, and neither merged nor released. Those after it follow in number.

The decisions are given (section 12, to 12.4). `ws` never reads the git history (12.4, option A). What a stage still needs is the owner's word to begin it.

A stage is complete when: its tests pass in CI on both systems, an independent reviewer has read the pull request,
the owner has approved the merge, and for a "switch" stage every host is accepted. The next stage does not
start before that. R1 may be done as soon as 3.1a is merged.

---

## Stage 3.0: test groundwork

Tests only. Nothing here is a release input.

### Task G1: a closed-off world for the provisioning commands

**Files:**
- Modify: `crates/ws/tests/support/worlds.rs` (`World::env`, `refuse_unless_isolated`), `.github/workflows/ws-ci.yml` (both lists: `environments/**`,
  `dotfiles/claude/settings.*.json`, `dotfiles/claude/hooks/**`, `dotfiles/claude/notify.sh`), `crates/wsdev/tests/workflows.rs`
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
    - an empty directory `managed` in the world, named to the program by `WS_DEBUG_MANAGED_SETTINGS` (debug builds only; task S5);
    - the repository's `config.toml`, `config.linux.toml`, `environments/**`, `dotfiles/claude/settings.*.json`, `dotfiles/claude/hooks/**` and `dotfiles/claude/notify.sh` in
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
  - `a_settings_command_without_its_managed_directory_is_refused`: `claude-settings` with `WS_DEBUG_MANAGED_SETTINGS` unset, or outside the world.
  - `a_runtime_outside_the_world_is_refused`: with a `which node`, `which uv` or `which python` answer naming a path outside the world, written before `provisioning` or by the case afterwards: `refuse_unless_isolated` panics
    before the start. (`ws` starts all three by the path mise answers, so a look at `PATH` alone would miss them.)
  - `package_manager_settings_are_not_inherited`: with `UV_CACHE_DIR`, `UV_PROJECT_ENVIRONMENT`,
    `npm_config_prefix`, `NODE_PATH`, `PYTHONPATH`, `CLAUDE_CONFIG_DIR` and `XDG_DATA_HOME` set in the test's own process
    (a child test process, so that no other test sees them), none is in the environment of a command of a
    provisioning world unless the case set it.
- [ ] **Step 2:** `cargo test -p ws --test provision_world`. Expected: FAIL, `World::provisioning` is not defined.
- [ ] **Step 3: implement.** Add `of_provisioning(&Command) -> bool` beside `of_a_tool`: the first word among the
  two commands, or an argument ending in one of the two script names. It takes the same path as `of_a_tool`:
  every program it could start (`mise`, `uv`, `node`, `npm`, `python`, `python3`, `jq`) is the world's or
  absent, and every path in `mise.rules`' `which` answers lies in the world, looked at before each start. Extend the removed prefixes with `UV_`, `npm_config_`, `NPM_CONFIG_`, `NODE_`, `PYTHON`, `CLAUDE_` for these
  worlds only, before the world sets its own `PYTHONUTF8`, `PYTHONIOENCODING` and `PYTHONDONTWRITEBYTECODE`.
- [ ] **Step 4:** the same command. Expected: PASS. Then the whole suite: `cargo test --workspace --locked
  --no-fail-fast`. Expected: no other test changed.
- [ ] **Step 5: commit** `ws tests: a closed world for the provisioning commands`.

### Task G2: a stand-in that builds

**Files:** Modify `crates/ws/tests/support/wsfake.rs` (and its module text); test in
`crates/ws/tests/provision_world.rs`.

**Interfaces:**
- Produces the `<name>.build` file. Each line is `text<TAB>path<TAB>file|exe|link<TAB>source[<TAB>late]` and applies only to a call whose
  space-joined arguments hold `text`, as in `.rules` (so that `node … --version` builds nothing). The stand-in makes `path` under the directory given by `--project`, or its
  working directory without one: before it answers and before it holds (`<name>.hold`), or, with `late`, after the hold. The directory must be
  inside the world, else it makes nothing, says so and exits 97. `file` copies a content file; `exe` copies the stand-in itself there, so that a built
  `python` runs and records its calls; `link` makes a symbolic link to `source` (Unix), which may be a path in the world outside that directory.
- With `WSFAKE_RECORD_ALL` set, each call also appends to `<name>.seen` its whole environment, sorted, and the names under its `--project` or working directory at the moment it was started.
  (All of it is the world's; a real host's environment never reaches it.)
- With `WSFAKE_RECORD_SELF` set, each call's line ends in `\tself=<the path it was started by>`: a generation's `python` and a
  tripwire of the same name can then be told apart.

- [ ] **Step 1: failing tests:** `a_stand_in_builds_under_its_project`, `a_stand_in_builds_in_its_directory`
  (the listed files exist with the listed bytes), `a_stand_in_builds_only_for_the_call_named`,
  `a_stand_in_builds_after_its_hold`, `a_stand_in_builds_a_link`, `a_stand_in_never_builds_outside_its_world` (exit 97, nothing made), `a_stand_in_records_which_one_it_was`,
  `a_stand_in_records_what_it_was_given`.
- [ ] **Step 2:** `cargo test -p ws --test provision_world build`. Expected: FAIL, the files are missing.
- [ ] **Step 3: implement** in `wsfake.rs`, reusing the path check of `.tree`.
- [ ] **Step 4:** the same command. Expected: PASS.
- [ ] **Step 5: commit** `wsfake: a stand-in for a program that builds a directory`.

### Task G3: the old scripts run whole in it

**Files:** Create `crates/ws/tests/provision_old.rs`. Modify `.github/workflows/ws-ci.yml` (both lists: `scripts/tool-env.py`, `scripts/lib/claude-settings-merge.*`).

This shows that the world is close enough to a host for a comparison to mean something, and writes down today's
faults as facts. Each test goes with the script it runs.

- [ ] **Step 1: write** (Linux and Windows for `tool-env.py`; Linux for the merge):
  - `the_old_sync_publishes_both_environments`: exit 0; `current.json` names one generation in each root;
    all 13 launchers (`wpy`, `textual`, `typer` and the ten server commands) are in `Seen`'s files; `mise reshim` was
    called once, last.
  - `the_old_sync_replaces_another_tools_file` (problem 17).
  - `the_old_merge_leaves_out_the_enforced_layer_for_two_documents`: a live file `{}{"a":1}`: exit 0 and no
    `hooks` key in the result (problem 1).
  - `the_old_merge_removes_a_personal_rule_without_a_word` (problem 7) and `the_old_merge_drops_one_of_two_equal_names` (problem 14).
- [ ] **Step 2:** `cargo test -p ws --test provision_old`. Expected: PASS. A failure here is a
  finding about the world: it is understood before the stage goes on.
- [ ] **Step 3: commit** `ws tests: the provisioning scripts of today in a closed world`; open the pull request.

**Rollback of stage 3.0:** revert the pull request, as long as no later stage uses its helpers.

---

## Stage 3.3: the tool list

### Task L1: repair the generator

**Files:** Modify `scripts/gen-tool-memory.sh`, `scripts/check-invariants.sh` (`check_tools_block`, `pin_vars_reachable`, the self-test
list), `.claude/hooks/test-hooks.sh`, `docs/claude/verification.md`, `CLAUDE.md`. Create `scripts/test-gen-tool-memory.sh`.

**Interfaces:** `gen-tool-memory.sh [--check]`; `MEMFILE` stays, for the hook's test and this one. Exit 0; 1 when refused, or stale with
`--check`; 2 for another argument.

- [ ] **Step 1: failing tests** in `test-gen-tool-memory.sh`, on scratch files through `MEMFILE` and scratch copies of the three configs:
  - `one_pair_or_refused`: no marker, no END, no START, END first, two pairs: exit 1, a message naming the file, the bytes unchanged.
  - `the_mode_is_kept` (0644 and 0600), `crlf_is_kept`, `the_last_line_without_a_newline_is_kept`.
  - `nothing_is_written_when_nothing_changed`: the same inode and modification time.
  - `check_writes_nothing`: 0 when equal; 1 when stale, with the first lines that differ.
  - `every_version_pin_is_listed`: a second `[vars]` key `other_version = "1"` gives the line `` - `other` 1 `` before `claude`.
  - `an_input_that_cannot_be_read_changes_nothing`: `config.toml` cut off in the middle, `config.linux.toml` missing, `environments/lsp/package.json` missing: exit 1 with a message that names the file, the memory file's bytes
    unchanged (problem 18). And through `.claude/hooks/sync-tool-memory.sh`: no output.
  - `the_block_of_this_tree_does_not_change`: the committed `dotfiles/claude/CLAUDE.md` passes `--check`.
- [ ] **Step 2:** `bash scripts/test-gen-tool-memory.sh`. Expected: FAIL on every case but the last.
- [ ] **Step 3: repair.** The splice moves from awk into the Python the script already starts, which reads and writes bytes: it counts the
  markers, takes the START line's ending, compares, and writes a temporary file beside the target with the target's mode before the
  rename. The host pins are a loop over the keys that end in `_version`. `check_tools_block` runs `--check` instead of making a copy, and
  the third condition of `pin_vars_reachable` goes. The block is made and checked before anything is written, not in a command substitution whose failure bash ignores. The
  "worktree" case of `test-hooks.sh` gets `environments/lsp/package.json` in the checkout it builds: today it passes only because that failure is ignored.
- [ ] **Step 4:** the test, `bash .claude/hooks/test-hooks.sh`, `bash scripts/test-ws-pin.sh` and the lint. Expected: PASS.
- [ ] **Step 5: commit** `gen-tool-memory.sh: refuse a file without one pair of markers`; pull request.

**Rollback:** revert. The block's text is the same before and after. The generator's move to `wsdev` is phase 6 (the design's phase table).

---

## Stage 3.1a: Claude settings, the program (release 0.3.0)

One pull request; its five commits are reviewed one by one.

### Task S1: JSON for a private file, and the merge

**Files:** Modify `crates/ws/src/core/json.rs`, `crates/ws/src/lib.rs`. Create `crates/ws/src/provision/mod.rs`,
`crates/ws/src/provision/settings.rs`. Test: `crates/ws/tests/provision_settings.rs`, and `json.rs`'s own tests.

**Interfaces:**

```rust
// core::json. `read` and `write_indented` keep their results and messages, byte for byte.
/// Where a text is not what `read` accepts, and why, in fixed words: nothing of the text itself.
pub struct Fault { pub line: usize, pub column: usize, pub what: &'static str }   // both from 1, columns in characters
pub fn read_private(text: &str) -> Result<Json, Fault>;
/// Two-space (`indent`) JSON with UTF-8 text and numbers as they were read, and a last newline.
pub fn write_kept(value: &Json, indent: usize) -> String;
impl Json { pub fn same(&self, other: &Json) -> bool; }   // members in any order

// provision::settings
/// seed, then live, then enforced, with the hook rule of 6.1. Live key order; new keys at the end.
/// `permissions.allow`, `ask` and `deny`, and a `permissions` that is not an object, are left as the live file has them: `rules` settles them.
pub fn merge(seed: &Json, live: &Json, enforced: &Json) -> Json;
```

- [ ] **Step 1: failing tests:**
  - `a_fault_tells_the_place_and_nothing_else`: for `{"secret-name":1,"secret-name":2}`, the same two levels down and inside a list, `{"a":"secret` ,
    a lone surrogate, `NaN`, 65 levels, `1e400`, `{}{"a":1}` and `{} x`: the line and column expected, and `what` is one of the listed fixed texts and holds no
    part of the input. `"\u0061"` and `"a"` are the same name. A generated test (seed 20261222) puts a marker word at random places of broken documents: no `Fault` ever holds it.
  - `reading_and_writing_keeps_the_text_of_values`: `1.0`, `1e3`, `12345678901234567890`, `"é"`, `"\u2028"` as a character, and the order of members.
  - `each_rule_of_the_merge`: a table of `(name, seed, live, enforced, expected)`, one row for each line of
    section 6.1: a live key wins over the seed; a live `null` wins over the seed; an enforced leaf wins; objects
    merge key by key; an array is one leaf; a live-only hook event stays; enforced groups come first; an equal live
    group is dropped; `/h/.claude/hooks/x.sh`, `C:\Users\x\.claude\hooks\gone.cmd` and `$HOME/.claude/notify.sh`
    are dropped; `/h/.claude/helpers/tool.cjs` and `my.claude/hooks/x` stay; a group left empty goes; a group that
    is not an object goes; a group whose `hooks` is not a list stays; an entry of `hooks` that is not an object stays; a
    `command` that is a list holding one of our paths is dropped; a live `hooks` that is not an object gives the enforced one;
    the three permission lists stay as they were and the other keys of `permissions` follow the general rule. On Linux each row is also run through the real filter
    and gives the same, but for the rows that the design changes, which are marked.
  - `the_result_always_holds_the_enforced_layer`: for every generated case below, every enforced leaf that is neither a
    hook event nor under `permissions` is in the result (under it too, where the live one is an object, but for the lists), and each enforced event starts with its enforced groups.
  - `every_live_key_the_enforced_layer_does_not_name_survives`: the same cases, by path.
  - `the_merge_is_the_filters` (Linux): 2,000 generated triples, seed 20261222, sent to the machine's `jq` 1.7 or
    later in a provisioning world as one stream of `[seed, live, enforced]` arrays through
    `scripts/lib/claude-settings-merge.jq`; every result is equal as a value once the three permission lists are taken out of both (and `permissions` itself where the live one is not an object: a named difference, 6.5). The generator makes keys from a small
    set, the event names of `settings.enforced.json`, our commands and foreign ones, and wrong types at each level. Its
    numbers are integers: `5` against `5.0` is a named difference (6.2) with a case of its own. In CI a missing `jq` fails the
    test.
- [ ] **Step 2:** `cargo test -p ws --test provision_settings`, `cargo test -p ws json`. Expected: FAIL to compile.
- [ ] **Step 3: implement.** The reader keeps one internal error (byte, fixed text, and the name for a duplicate); `read` words it as today, `read_private` as a `Fault`.
  `ours(command: &str) -> bool` is a plain search for `.claude/hooks/`, `.claude/hooks\` or `.claude/notify.sh` in either separator, preceded by a separator. No `regex`.
- [ ] **Step 4:** the same commands, and the registry's and records' tests, which use `read` and `write_indented`. Expected: PASS, no expectation changed.
- [ ] **Step 5: commit** `ws: the Claude settings merge`.

### Task S2: a directory held open, and exact replacement

**Files:** Create `crates/ws/src/provision/folder.rs`. Modify `crates/ws/src/core/owned.rs` (what it already has for opening, holding and identifying a directory becomes
one `pub(crate)` type, `Held`, which `OwnedDir` then uses too; no behaviour changes). Test: `crates/ws/tests/provision_folder.rs`.

**Interfaces:**

```rust
// core::owned
pub(crate) struct Held { /* the descriptor or handle, the identity */ }          // Windows: without sharing deletion
// provision::folder
pub enum Links { Refused, Followed }              // for the directory's own name; never for a file in it
pub enum Stage { Made, Written }                  // of the temporary file: just created, still empty; written, before the last look
pub struct Seen { pub bytes: Vec<u8>, pub mode: u32, pub read_only: bool, /* identity */ }
pub enum Found { Nothing, File(Seen), Link, Other(&'static str) }   // Link: a symbolic link; on Windows any reparse point
pub enum Put { Done, Changed }                    // Changed: it is not what was seen, and nothing was written
pub struct Folder { /* a `Held`, and the path for messages */ }
impl Folder {
    /// On Unix the directory must belong to the user who runs this.
    pub fn open(path: &Path, links: Links) -> Result<Folder, String>;
    /// `ws`'s own private directory (6.5): made 0700 or, on Windows, with a protected access list for the user, SYSTEM and Administrators *in the call that creates it*; one that is there is narrowed
    /// through its handle. `replace` in it gives a file no access list of the old one, and checks through the open temporary file, before writing into it, that nobody else has access.
    pub fn open_private(path: &Path) -> Result<Folder, String>;
    /// Reads at most `most` bytes: a longer file is `Other("too large")`.
    pub fn look(&self, name: &str, most: u64) -> std::io::Result<Found>;
    /// 6.4, steps 1 to 7. `at` is called at each `Stage` with the temporary file's name (tests look, or change the live file, there).
    pub fn replace(&self, name: &str, was: &Found, bytes: &[u8], mode: u32, at: &mut dyn FnMut(Stage, &str)) -> std::io::Result<Put>;
    pub(crate) fn held(&self) -> &Held;
    /// The names in the directory: on Unix read from the held descriptor, on Windows by its path, which the hold keeps in place.
    pub fn names(&self) -> std::io::Result<Vec<String>>;
    pub fn set_mode(&self, name: &str, was: &Seen, mode: u32) -> std::io::Result<Put>;   // Unix; through the open file
    /// Whether the path still leads to this directory and `name` in it to the file last put there.
    pub fn still_leads_to(&self, name: &str) -> bool;
}
```

- [ ] **Step 1: failing tests:**
  - `a_file_is_replaced_only_if_it_is_what_was_seen`: other bytes, another file with the same bytes, another mode, gone, become a link, become a directory, each made at `Stage::Written`:
    `Changed`, the other writer's state untouched, no temporary file left.
  - `a_new_file_never_replaces_one_that_appeared`: `was` is `Nothing`, one is created at `Stage::Written`: `Changed`, its bytes kept.
  - `the_temporary_file_is_made_exclusively` *(in the module)*: with the random part given by the test, a file, and on Unix a link to a victim, stand at that name: an error, the victim's bytes unchanged;
    with it free, at `Stage::Made` the file is empty and already 0600 (Unix) or already has the live file's access list (Windows), so a version that writes first and sets the mode afterwards fails.
  - `two_names_never_repeat`: 10,000 names, no two equal.
  - `the_mode_is_the_one_asked_for` whatever the umask (0600, 0755).
  - `a_link_is_seen_as_a_link`: a symbolic link, a dangling one and one to a directory (Unix); a junction (Windows, which needs no privilege) and, where the runner may
    make one, a file symbolic link. `look` gives `Link` and `replace` with it gives an error. The target's bytes, mode and access list are the same afterwards.
  - `a_linked_directory_is_refused_or_followed` by `Links`; `someone_elses_directory_is_refused` (Unix; *in the module*, the expected owner is the seam). `a_large_file_is_not_read`: one byte over `most`.
  - `the_directory_is_held` (Unix): renamed away at `Stage::Made` and another put in its place: the write lands in the one opened, the new one is untouched, and `still_leads_to` is false. (Windows): the rename fails while it is held.
  - `a_private_directory_is_private_from_its_creation`: *Unix:* under umask 0, the directory is 0700, and at `Stage::Made` the still empty file is 0600 and the user's. *Windows:* in a parent to which `icacls` has given `*S-1-1-0` (everyone) inheritable read access: at `Stage::Made` the empty file, and afterwards the file and the
    directory, grant access to exactly three identities (compared by SID, not by name: names are translated), and the directory's list is marked protected. The control: a file made there by `std::fs::write` in an *ordinary* directory of that parent does grant it to everyone, so the case would see a miss.
  - `a_private_directory_that_is_wider_is_narrowed`: 0755 (Unix), an added entry for everyone (Windows): narrowed. Windows: so are a file in it that inherited the entry and one that has it as its own; the list of each is read back. Another user's directory (Unix; the seam of `someone_elses_directory_is_refused`): refused.
  - `a_wider_file_is_not_carried_over` (Windows): `question.json` with an added entry for everyone, then replaced: the new one has the three only.
  - `what_cannot_be_private_is_not_written` *(in the module)*: the check is made to fail at `Stage::Made`: an error that names the path and no content, the temporary file removed and never written into.
  - `a_pipe_does_not_block` (Unix): a FIFO is `Other` within a second.
  - `the_access_list_is_kept` (Windows): a live file with an entry of its own, and one cut off from its directory's list, set with `icacls`: after `replace`, `icacls` prints the same lines. A file with only
    inherited entries still has only those. When the list cannot be set *(in the module)*, an error, and the live file untouched.
  - `a_briefly_held_target_is_replaced` and `a_target_held_too_long_fails_and_is_kept` (Windows): held with no sharing for 200 ms, and for 3 s: an error after at least 1 s, the old bytes there.
    `a_change_while_waiting_is_seen`: the file is changed while the rename is being retried: `Changed`.
- [ ] **Step 2:** `cargo test -p ws --test provision_folder`, `cargo test -p ws provision::folder`. Expected: FAIL to compile.
- [ ] **Step 3: implement** with `openat`, `fstat`, `fchmod`, `linkat`, `renameat`, `unlinkat` (Unix); `CreateFileW` through std's `OpenOptionsExt`, `GetSecurityInfo`, `SetSecurityInfo` and
  `SetFileInformationByHandle` with `FileRenameInfo`, through the new file's own handle, which is opened to write through (Windows; 6.4, *What lasts*). The private directory: `CreateDirectoryW` with `D:P(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)(A;OICI;FA;;;<the user's SID>)` (`ConvertStringSecurityDescriptorToSecurityDescriptorW`; the SID from the process's token). After the rename the held directory is flushed on Unix. (No test shows either: a power cut can't be made here. The reviewer of the pull request looks for both.) On Unix a file is opened with `O_NOFOLLOW | O_NONBLOCK | O_CLOEXEC` and its type asked through the descriptor.
- [ ] **Step 4:** the same command, on both systems. Expected: PASS. **Step 5: commit** `ws: replace exactly the file that was seen`.

**As it was built** (2026-12-23, after four reviews), where it differs from the above: `open` has no `Links` (a link is refused; followed ones come with the stage that needs them); `Stage` also has `Looked` and `Placed`, and `at` can stop the replacement; `Put` is `Done`, `Changed`, `Stopped` or `Unsure`, the last for "it was replaced, or may have been, and then something failed";
`narrow`, `remove` and `left` (the temporary files that stayed) are there for S4; in a private directory a mode that lets others in is an error. The interface is `crates/ws/src/provision/folder.rs`; the tests are `provision_folder.rs` and the module's own.

### Task S3: the settings' lock, and who owns a rule

**Files:** Create `crates/ws/src/provision/lock.rs`, `crates/ws/src/provision/rules.rs`; modify `crates/ws/src/workspace/lock.rs`. Test: `crates/ws/tests/provision_rules.rs`, `crates/ws/tests/provision_histories.rs`, and both locks' own tests.

**The lock (the owner's decision of 2026-12-23).** The code that takes the workspace registry's lock takes this one too: the established state directory, 10 s at most, fail closed, the looks after it is taken. It is another lock file (`claude-settings.lock`) with its own words and its own type, so neither subsystem can write under the other's. Nothing of the registry's behaviour,
timing, messages or tests changes. The lock that 3.2a needs has other demands (it is inherited, only ever closed, waited for within one budget with others, and can be interrupted: 5.6), and is 3.2a's.

**Interfaces:**

```rust
// workspace::lock
/// Which lock is taken, and the words that messages have for it. The registry's own are a constant there.
pub(crate) struct Which { pub name: &'static str, pub whose: &'static str, pub doing: &'static str, pub without: &'static str }
pub(crate) fn take_as(which: &'static Which, configured: &Path, bound: Duration, after: &mut dyn FnMut(&Path)) -> Result<Guard, String>;

// provision::lock
pub struct Locked { /* the guard, and why it was lost, once it was */ }
/// The lock in this state directory, within 10 s. Every refusal says that nothing was changed.
pub fn take(state: &Path) -> Result<Locked, String>;
impl Locked {
    pub fn state(&self) -> &Path;                     // where the state directory resolves: the record is in it, never in the configured path
    pub fn still(&self) -> Result<(), String>;        // the lock file and the state directory are the ones that were taken
    /// `at` of `Folder::replace` and `set_mode`, with `still` before the new bytes are written, and again after the last look at the file, before the step that puts them in place. Every write of S4 goes through it, also where only the record changes.
    pub fn guarding(&self, at: &mut dyn FnMut(Stage, &str) -> Result<(), String>) -> impl FnMut(Stage, &str) -> Result<(), String>;
}

// provision::rules
pub const LISTS: [&str; 3] = ["allow", "ask", "deny"];
/// A permission rule. No `Debug` and no `Display`: a message, an error or a panic that holds one does not compile. Its text comes out by one method, which `write_record` and the question file use.
pub struct Rule(String);
pub struct Entry { pub ours: BTreeSet<Rule>, pub seen: BTreeSet<Rule>, pub settled: bool }
pub type Entries = [Entry; 3];                         // in the order of `LISTS`
pub enum Decision { Keep, Drop, Adopt }                // the first two about the unclear rules, the third about those there before the record
pub enum Unclear { Rules(Vec<Rule>), NotAList }         // the rules are for the question file
pub struct List {
    pub rules: Option<Vec<Rule>>,                      // `None`: the list stays as the file has it
    pub entry: Entry,                                  // what the record says of it from now on, also when it waits
    pub waits: Option<Unclear>,
    pub added: usize, pub removed: usize, pub kept: usize,
    pub there: Vec<Rule>,                              // rules of the repository in the file that are not known to be ours
}
/// 6.5's rule for one list. `repo` is `None` where the repository does not name it.
pub fn settle(repo: Option<&[Rule]>, live: Option<&Json>, entry: &Entry, decision: Option<Decision>) -> List;
/// The entries of a run without a usable record. `trace`: `<state>/claude-settings/` was there before this run.
pub fn begin(repo: &Lists, trace: bool) -> Entries;
pub type Lists = [Option<Vec<Rule>>; 3];               // the enforced layer's
/// The three lists of the file's `permissions`; in one that is no object none is a list.
pub fn lists(permissions: Option<&Json>) -> [Option<&Json>; 3];
/// What a decision is about: 8 hex digits over the salt and, for each list, the repository's, and the list and the entry that an ordinary run would leave.
pub fn state(salt: &[u8; 16], repo: &Lists, live: Option<&Json>, entries: &Entries) -> String;    // `live`: the file's `permissions`

pub struct Step { pub before: Option<[u8; 32]>, pub after: [u8; 32], pub entries: Entries }   // `before` is `None` for an absent file
pub struct Record { pub salt: [u8; 16], pub entries: Entries, pub pending: Option<Step> }
/// `Err`: there is a record and it cannot be used ("damaged", "of a later version", "about another file"). Damaged is every text that `write_record` would not have made of a record that a run can leave (so also one with a rule in `ours` and not in `seen`), and one that does not say which file it is about.
pub fn read_record(bytes: &[u8], settings: &Path) -> Result<Record, &'static str>;
pub fn write_record(record: &Record, settings: &Path) -> Vec<u8>;    // {"version":1,"salt":…,"settings":…,"lists":{…},"pending":{…}}
impl Record { /** What counts for a settings file with this digest (6.5's table of three). */ pub fn entries_for(&self, file: Option<[u8; 32]>) -> Entries; }
```

- [ ] **Step 1: failing tests:**
  - `each_case_of_ownership`: a table with a row for every line of 6.5's rule and table: *(R, L, entry, decision) → (list, entry, what waits, numbers)*. Among them, from `begin`'s entries: the exact list, the same in another order, and
    fewer rules (**none that was there is ours**, the missing ones are, `there` counts the others); one more (conflict); a rule dropped by the repository that is ours, that the person had first (conflict), that came back with an old copy
    (conflict); renamed; deleted by the person (comes back); an `ask` list named for the first time with personal rules in it (they stay); one the repository stops naming, settled and still waiting; a list with a number in it and a text instead of a list, named, never named, and not settled and not named (a recovery): the list waits, `ours` is empty afterwards, `seen` has gained the repository's rules as always (corrected on 2026-12-23: it was "as they were" before), `settled` is as it was; a rule twice in a list, ours and the person's.
  - `a_first_run_and_a_recovery`: `begin` with and without a trace: a list the repository does not name is settled in the first only.
  - `a_decision_is_about_its_rules_only`: one list with a rule of ours that was dropped, an unclear one and one of the person's: `Keep` removes the first only, `Drop` the first two, `Adopt` neither, and it still waits. After either of the first two, the same call without a decision has no
    conflict and changes nothing (review focus 5, first half). `Adopt` **adds** to `ours` the repository's rules that are in the file, also in a list that waits, takes none out of it that is still in the file, and changes no list. (S3's calculation merged the list all the same, and its row "adopted at once on a first run" said so. Corrected at the start of S4, on the owner's word:
    the calculation and the command agree, and `an_adoption_and_a_run_can_change_places` shows that nobody's rules are decided otherwise than before.) None of the three settles one that is not a list of texts.
  - `the_state`: every row of 6.5's table "between the question and the answer" that has a state, as *(what changed) → same or another*; another salt, another state; an ordinary run in between, the same. It is 8 lower-case hex digits.
  - `the_file_says_which_step_was_done`: `entries_for` with the digest before, the digest after, another one, and none. For another one: `ours` what both have, `seen` what either has, settled only if both are.
  - `two_hosts_have_two_records` (review focus 5): the same history on two worlds, resolved on one: the other still reports its conflict, and does not take the first one's state.
  - `histories`: 20,000 generated ones (seed 20261222) of up to 18 steps over **two** lists: the repository adds, drops, renames, stops naming a list or names one (also with nothing in it); the person adds, deletes, reorders, edits
    something else in the file, **decides, with the state last shown or an older one**, or writes **during a run** between the record and the settings, once, twice or until it gives up; the record, the file or the whole state directory is lost; the record or the file is
    restored from an earlier step, the record also during a run; the directory is replaced; a run, with or without a decision, is stopped after the first or second write, **and the person may edit before the next one**. The generator knows for each rule in the file who put it there, and
    for each state what was shown with it. After *every* step no rule may be misread, that is a person's in `ours`, or one of ours in neither set of a settled list, but for cases 1, 3 and 4
    of 6.5's last table; each may be claimed only by the step that makes the misreading (the first half of case 1 only for a rule that no finished run has seen gone), and only as long as it lasts. After each run: **no rule that was in the file became ours but by `Adopt`; no decision reached a rule that was not shown with its
    state**; no rule of the person's was removed without `Drop`; each rule of ours that the repository dropped is gone, reported, or waits with its list. A second run writes nothing, without exception.
  - `the_written_out_cases`: those of `docs/superpowers/acceptance/phase3-ownership-model.py` (24, and since S4 25), under the names they have there (the four residual ones included, so that a change of the rule that closes or widens one is seen). They are there because the histories meet some of them seldom.
  - `the_wrong_forms_are_found`: the model lists ten and says which case finds which. For the pull request each is put into the Rust once, by hand, in the reviewer's or the author's own worktree, and the case that fails is noted. (A mutation of a pure function; nothing of the isolation is touched.)
  - **The model is design evidence and no test of the program.** Nothing in `ws`, its tests or CI runs or reads it; the cases are written again in Rust, from section 6.5. The pull request and the evidence report these tests' results by themselves, and never add the model's numbers to them.
  - `the_record_holds_only_the_repositorys_rules`: in every history no text in the record is a rule that only the person had.
  - `workspace/lock.rs`: `the_registrys_messages_are_the_ones_it_has_had`, whole messages, green before the change and after it.
  - `provision/lock.rs`: `it_is_a_lock_of_its_own`, `another_merge_is_waited_for_and_named`, `the_last_thing_before_a_write_is_the_look_at_the_lock`, `nothing_is_written_under_a_lock_that_was_taken_away` (removed, or replaced by one that a second writer holds; before the write and as late as it can be seen; Windows:
    `a_lock_that_is_held_cannot_be_taken_away`), `nothing_is_written_once_the_state_directory_leads_elsewhere`.
- [ ] **Step 2:** `cargo test -p ws --test provision_rules --test provision_histories`, `cargo test -p ws provision::lock`. Expected: FAIL to compile.
- [ ] **Step 3: implement.** `settle`, `begin`, `state` and `entries_for` have no effect and read nothing; the salt comes from `run` (S4), from the same source as a generation's random part.
- [ ] **Step 4:** the same commands. Expected: PASS. **Step 5: commit** `ws: whose permission rule is whose`.

### Task S4: the file's states, the run, the copies

**Files:** Modify `crates/ws/src/provision/settings.rs` (the layers' check), `folder.rs`, `folder/unix.rs` and `folder/windows.rs` (what a replacement would lose, another account's file told apart), `rules.rs` (adoption); create `crates/ws/src/provision/transaction.rs` (the run, the copies, the comparison). Tests: `provision_settings.rs`, `provision_folder.rs`,
`provision_transaction.rs` and `provision_ownership.rs` (new: the file and its states; the record, the decisions and the lock), with `tests/support/settings_host.rs`, and `provision_histories.rs`, which now also runs on the real transaction (`tests/support/beside.rs`).

**Interfaces:**

```rust
// settings.rs
pub struct Layers { pub seed: Json, pub enforced: Json, pub lists: rules::Lists }
pub fn layers(repo: &Path) -> Result<Layers, String>;            // checked as 4.4 says
// folder.rs
pub const SOMEONE_ELSES: &str;                                   // `Found::Other` with exactly this word: another account's
pub struct Seen { …, pub extra: Option<Extra> /* what a replacement would lose */, #[cfg(unix)] pub linked: bool /* it has another name */ }
pub enum Extra { Streams, Label, Attributes, AccessList }
// transaction.rs
pub struct Places { pub repo: PathBuf, pub home: PathBuf, pub state: PathBuf }
pub struct Answer { pub decision: Decision, pub state: String }
pub enum Began { Recorded, First, Recovered(&'static str) }      // the last: "missing", "damaged", "of a later version", "about another file"
pub struct Merged { value, written, lists: [List; 3], state: Option<String>, applied: Option<bool>, began, copy: Option<PathBuf>, question: Result<PathBuf, String>, behind: bool /* an adoption: a run has something to do */, notes: Vec<String> }
pub enum Why { Empty, WhiteSpace, Malformed(Fault), Changing, Link, SomeoneElses, Extra(Extra), DirectoryReplaced, Other(String) }
pub enum Fate { AsTheyWere, Replaced, Gone(Option<Box<Path>>), Unknown }   // of the settings: no failure says "as they were" when they were replaced
pub struct Failure { pub why: Why, pub settings: Fate, pub copy: Option<Box<Path>>, pub notes: Vec<String>, .. }   // its `Display` is the message: the file, what became of it, what to do; no value
pub trait Steps { fn pause(&self); fn at(&self, name: &str, stage: Option<Stage>); }   // where a test looks in: before each thing that a run writes, removes or waits for; no stage: not a replacement
pub fn run(places: &Places, answer: Option<&Answer>) -> Result<Merged, Failure>;       // `run_with` takes the `Steps`
pub fn compare(places: &Places) -> Result<Compared, Failure>;    // opens to read only; makes nothing, not even the lock. `compare_with` takes the `Steps`
```

A test stops a run between two steps with a panic in `at`: nothing of the run is written back then, as after a kill. (A temporary file is removed, which a kill would leave: that has a case of its own.) How many values were replaced is the message's to say, and comes with it in S5.

- [ ] **Step 1: failing tests:**
  - `each_state_that_is_left` and `what_is_no_file_to_merge_is_left`: a table with a row for every line of 6.2. For each state that is left: the file's bytes, inode, modification time and mode are the same, nothing else was made but the lock, and the result names the state. `""`, `" \n"` and a byte-order
    mark alone are told apart from absent. A directory, an unreadable file (skipped as root), a file of another owner (through a parameter, not `chown`), a read-only file on Windows.
  - **Required since 2026-12-23** (6.2; the owner's decision on F5): `a_file_of_another_account_is_refused`: `Left` has a value of its own for it, apart from the access list's (`folder` says both in words only today: S4 needs them apart). The run ends with 1, the file, its owner and its list are the same bytes and lines
    afterwards, and the message says that the guard hooks were not updated, whose file it is not, and how to look. It holds no command that changes an owner by itself. Windows: the user's, SYSTEM's and the Administrators' file is merged, and the new one is the user's with the same list; one of another account (`icacls /setowner` to a
    well-known service account in the test's own directory, as in S2's test) is refused.
  - **Required since 2026-12-23** (4.4; F8 and the two shapes that a merge does not settle): `the_layers_are_refused_before_anything_is_written`: each row of 4.4's table, with exactly the examples there (they are `layers_that_must_never_reach_the_merge`'s), and each with the seed and the enforced layer changed places where that makes a difference: `layers` is an error that names
    the place, the settings file and the state directory are untouched, and the exit status is 1. Then a property: for every generated pair of layers that `layers` accepts, and every live file, a second merge changes nothing, and no personal rule, hook or variable goes that 6.1 does not say goes.
  - **Decided by the owner on 2026-12-23** (6.4, 6.6), each a test here:
    - `what_a_replacement_would_lose_is_refused`: *Unix:* a `user.*` attribute; a named user in the access list; the same entry where the directory passes it on (merged). *Windows:* a named stream, `Zone.Identifier`, a label of the file's own; a label that the directory passes on (merged). Refused: exit 1, content, mode or list, attributes and streams as they were, no copy, no record, no private directory;
      the message names the kind and a command that shows it, and no name or content. With nothing to change in the settings: not refused. A mode that is too wide is corrected beside a `user.*` attribute, which stays, and not beside an access list of the file's own.
    - `what_comes_with_the_file_during_the_run_is_seen`: each of these added after the first look, the content untouched, at the last moment at which a test can: the run starts over and refuses.
    - `a_label_is_compared_by_type_and_level` and `a_file_with_another_label_is_not_replaced`: user and role differ: the same; the type or the level: another; no label on the new file: not compared, only where SELinux is known to be off, and an error otherwise (since 2026-12-26: `with_selinux_on_a_file_without_a_label_is_an_error`, `what_cannot_be_told_of_selinux_counts_as_on`). (No host of the tests has SELinux on. The comparison is tested with texts, and the reading with an attribute that stands in for the label. **What a host does that enforces it takes a look at one, before the merge:** S5, step 5a.)
    - `on_a_file_system_with_other_rules_no_content_is_read_and_nothing_is_made` and `a_merge_makes_nothing_on_a_file_system_with_other_rules` (Unix; the owner's decision of 2026-12-26): the answers of NFS, SMB and FUSE put in, and a list of NFS version 4 on a known file system: refused, and neither the state directory nor the lock file is made. (That such a file system is not *asked* about anything is not promised, and cannot be: design, 6.4.)
    - **The corrective pass of 2026-12-26** (design, 6.3 to 6.6; which finding each is for is in the evidence): `what_cannot_be_told_is_not_taken_for_nothing`, `what_changed_while_it_waited_is_looked_at_again`, `why_it_cannot_be_read_is_not_guessed_at`, `what_the_kernel_says_of_selinux_is_gone_by`, `a_label_that_cannot_be_asked_for_is_named`, `a_place_that_is_shut_is_not_an_empty_one`, `a_record_beside_a_damaged_one_is_kept_and_not_gone_by`, `a_record_that_cannot_be_put_back_is_told`, `a_step_that_cannot_be_looked_at_is_told`, `a_step_that_may_have_been_written_is_told`, `a_step_of_an_attempt_before_is_told`, `nothing_is_asked_about_settings_that_are_shut`, `settings_that_are_gone_once_they_are_replaced`, `only_what_is_still_there_is_copied`, `only_what_is_still_there_is_written_about`, `what_is_not_there_any_more_is_not_written_anywhere`, `settings_that_are_shut_once_they_are_replaced`, `an_adoption_starts_over_when_the_settings_change_under_its_copy`. Windows: `a_directory_in_the_clear_is_seen_before_anything_is_made`, `each_new_file_has_to_be_encrypted`, `a_new_file_in_the_clear_is_not_written`, `a_question_file_in_the_clear_is_not_written`, `settings_that_are_encrypted_meanwhile_are_not_kept_in_the_clear`, `nothing_is_asked_in_the_clear_of_settings_that_were_encrypted_meanwhile`, `nothing_is_written_in_the_clear_of_new_settings_that_were_encrypted`, `nothing_is_written_in_the_clear_beside_what_is_no_settings_file`, `settings_that_are_encrypted_before_their_replacement_stay`, `settings_that_will_be_encrypted_are_not_kept_in_the_clear`, `an_adoption_keeps_nothing_in_the_clear`.
    - `what_is_kept_of_encrypted_settings_is_encrypted` (Windows; found by the review of 2026-12-24): settings encrypted on the disk, a state directory that is not: refused, no copy, and the message names the directory. Since 2026-12-26 also: `a_left_over_record_is_not_copied_into_the_clear` and `an_encrypted_record_is_not_copied_into_the_clear` (refused before anything is kept), `a_copy_in_the_clear_is_not_relied_on` and `what_is_kept_in_the_clear_is_written_anew` (what is there from before the encryption).
    - `the_lock_is_looked_at_after_the_settings`: after the last look at the settings, which stay the same, another `ws` takes a new lock file and changes the record: nothing is replaced. The look at the settings alone would have let it.
    - `an_adoption_changes_the_record_only`: with a record: a missing rule of the repository's, a dropped one of ours, a changed theme, a missing hook, a mode that is too wide, an unclear list and one that is no list: the settings are the same file with the same bytes, times and mode; the record has what 6.5 says; there is a copy of each. With another state: the record is the same too, and there is no copy.
      Without a record, with a damaged one, and without a settings file: nothing is made. The state is another when the file changes between its look and its write.
  - `what_a_stopped_run_left_is_cleared`: in the private directory a temporary file with exactly the form of 6.4's name is removed by the next run, under the lock; one with any other name, a link or a directory of that name stays, and so does one whose own file is not there, or is a record that cannot be used (`.permissions.json.ws-…` beside no `permissions.json`, or beside a damaged one): that one is copied to `record-…`, and it is said. In `~/.claude` nothing is removed.
  - **Required since 2026-12-23** (6.4; a finding of the corrective pass's review): `a_step_that_took_the_settings_away_says_where_they_are`: `folder` answers `Unsure`, the name leads to nothing, and the new file is in `left`. The run ends with 1, and its message never says that the settings are as they were: it names that file, says that it has everything the settings had and what the
    merge added, and gives the command that puts it in place. The next run finds no settings and makes them anew, as 6.2 says; if a file of exactly that form stands beside them, its message names it too.
  - **Required since 2026-12-23** (6.5): the message of a file that cannot be read: "belongs to another account" where `folder` can tell (on Unix always), otherwise the system's reason, and that it can be its owner or its access list.
  - **Required since 2026-12-23** (6.4; findings of S3's review): `a_lost_lock_ends_the_run`: the lock file taken away or replaced, and the state directory pointed elsewhere, right before each thing that a run writes or removes: the copy, the record (three times), the settings, the question file, a copy beyond the fifty, a stopped run's temporary file, a file that is narrowed, the private directory when it is made. From there on nothing is written or removed, writing back what counted included; the run ends with 1; and its message says what had been replaced by then, and does not state as a fact that somebody replaced the lock: a look that failed counts as lost too. `Folder::narrow`, `remove` and `open_private` have no place for the look, so `run` asks `Locked::still` before each.
  - **Required since 2026-12-23** (6.5): `the_private_directory_replaced_during_the_run` (Unix): `<state>/claude-settings` moved away, and another made in its place, after the record has its pending step: `run` asks `still_leads_to` for it before the settings are replaced, and leaves them. Otherwise they are written, and the record that says so is where nobody looks.

  - `no_time_makes_an_empty_file_absent`: empty at every look of a run that is given a pause of 0, and of one with the real pause: never written.
  - `a_file_being_filled_is_changing_and_then_merged`: emptied before the first look and filled in the pause: the result holds what it was filled with. `a_file_that_never_rests_is_given_up`: changed before each of the three attempts: `Changing`, the other writer's last bytes there.
  - `an_absent_file_is_made`: 0600, seed and enforced, `~/.claude` made 0700; with a record of an earlier merge the note says that it was made anew. `one_that_appears_meanwhile_is_merged_not_replaced`.
    `one_that_is_away_for_a_moment_is_merged`: deleted before the first look and moved back in the pause: merged, nothing of it lost.
  - `a_link_is_refused`: at the file (also dangling) and at `~/.claude`; Windows: a junction at `~/.claude`. Nothing changed on either side; the message names the link and not its target.
  - `the_directory_replaced_during_the_run`: `DirectoryReplaced`; the new directory's file unchanged; the record has its pending step. The next run is right with either directory in place, also when the repository has dropped a rule since that the stopped run added.
  - `nothing_to_do_writes_nothing`: file and record have the same inode, time and bytes; no copy is made. `a_change_keeps_the_order`. `a_byte_order_mark_is_taken_out`, also when nothing else changed.
  - `the_file_is_private_whatever_it_was` (Unix): 0644 becomes 0600, also when nothing else changed.
  - `what_is_replaced_is_kept`: a changed theme, an outdated hook of ours, a dropped rule, **and a run that only adds**: one private copy (0700, 0600) in `<state>/claude-settings/copies`, byte-equal, and `Merged.copy` names it. A run that starts over with other bytes: a copy of those too. A mode corrected in place: none; one that takes a new file, because the old one has another name: one. A copy that
    cannot be made, or not be made private: nothing written.
  - `the_first_merge_keeps_a_copy_always`: a first run and a recovery, also when they only add; a record that cannot be used is kept as it was; an adoption keeps the settings and the record. These names (6.6) are still there after 60 further copies. Five recoveries in a row that cannot write their record keep one copy, not five.
  - `a_trace_makes_it_a_recovery`: `<state>/claude-settings/` with nothing in it, with a damaged, a later and a foreign record: `Recovered`, with its word, and a rule in an `ask` list that the repository does not name waits. No such directory: `First`, and the same list is not looked at.
    A first run that is refused before its first write there leaves no directory.
  - `the_copies_have_their_own_fifty` (review focus 3): 60 runs with a changed theme: the newest 50 here, a file of another name in that directory still there, and the dotfiles' sets untouched.
  - `stopped_between_any_two_writes`: the state after the copy and after the first, second and third write of 6.5, made by a seam that stops the run there: the next run ends in the same file and record as an undisturbed one; a decision stopped before the settings were
    written is asked for again **with the same state**, one stopped after them is not. **The same with an edit by the person between the stop and the next run**: their rule stays.
  - `a_run_that_cannot_write_puts_the_record_back`: `Changing`, a refused rename (Windows): the record holds what counted when the run began, and no pending step. After an undisturbed run those are the old bytes.
  - `a_decision_meets_another_state`: for each row of 6.5's table: a rule added, removed or moved, the repository's lists changed, the record lost, damaged or an older one put back, *before* the command and, by the seam, *between its look and its rename*: `applied` is false, nothing of the decision is in the file or the record,
    everything else is merged, and the new state is another. A theme changed at the same two moments: applied. Two commands at once with the same state (two processes): one is applied, the other is not, or finds nothing left to decide.
  - `the_record_changed_during_a_run`: another one in its place before the settings are written: the attempt starts again from reading, and counts to the three. After them: that record is left as it is, the settings are merged, and a note says so.
  - `the_question_file_says_what_is_asked`: after a conflict and after a first merge `question.json` has its line about itself, the state of the message and, for each list, exactly the unclear rules and the ones there before, told apart from the person's own; a second run does not write it; after a decision it holds what is still open, or nothing. One that cannot be written: said, the merge's status.
  - `the_question_file_decides_nothing`: the same run with the file as it was, missing, empty, damaged, with other rules and another state in it, and with a link or a directory at its name: the settings, the record, the decision carried out or not, and the exit status are the same each time; only the line about the file differs. The link's target is untouched.
  - `what_ws_keeps_is_private`: the directory, the record, the question file and each kind of copy after a first run, a recovery, a conflict, a decision and an adoption, on both systems, looked at as in S2's cases. If the directory cannot be made private: exit 1, and the settings untouched.
  - `permissions_that_are_no_object_lose_what_was_ours`: a rule of ours, then `permissions` as a text for one run, then repaired, then dropped by the repository: asked about, not removed.
  - `compare_writes_nothing`: for each state of the file and of the record: no file or directory made, no time, byte or mode changed, also with a state directory that does not exist, and while another process holds the lock. Its state is the one the next conflict message names.
  - `a_record_that_cannot_be_written_stops_the_run`: the settings untouched. `a_record_that_cannot_be_finished_is_finished_by_the_next_run`: merged, a note, the status of the merge; the next run finishes it. `a_record_that_is_gone_is_not_finished`: the note says that nothing of the merge is in it.
  - `a_conflict_leaves_its_list_and_nothing_else`: the list byte-equal as a value, the hooks merged, the numbers right.
  - `four_writers_leave_a_whole_file` (Linux and Windows): four processes (the test program started again, as `wsstore.rs` does) run the merge 50 times each while a fifth, which takes no lock, takes an enforced
    key out by an atomic write between them; the test counts at least 100 renames. A reader parses the file continuously: every read is a whole object. `Changing` is allowed here. (On Windows a read refused by sharing is retried.)
  - Found by the reviews of 2026-12-24, each a test: `a_home_that_is_put_back_meanwhile_is_told_as_unsure` and `a_directory_that_is_lost_later_is_told_as_unsure` (what is said goes by where the paths lead at the end); `what_came_while_it_waited_for_the_lock_counts` (newer layers, a directory that was not there, another one); `nothing_is_made_in_a_home_of_another_account`;
    `a_record_that_was_taken_away_is_kept_and_named`; `a_decision_that_is_in_no_record_is_told_by_the_settings`; `what_is_left_of_a_question_file_stops_nothing`; `a_record_that_keeps_changing_is_told`; `what_every_attempt_meets_is_told_once`; `a_home_that_is_a_link_is_followed`; `the_label_that_is_compared_is_the_systems` (where a label can be set).
  - No message holds a value: every rule and value of `settings_host.rs` has a marker word in it, and its `Host::run_with`, through which every case runs, looks for that word in all the text of a run: its failure, its notes, and why there is no question file. (S5 asks the same of the command's output.)
- [ ] **Step 2:** `cargo test -p ws --test provision_settings`. Expected: FAIL, `run` is not defined.
- [ ] **Step 3: implement.** Lock (10 s); open `~/.claude`; look; read the record, or see that there is none and whether there is a trace, and work out what counts, once. The order in an attempt: **the state, if a decision was given: another one, and the decision is dropped**; settle and merge; copy if the settings are to be replaced, or always in the cases of 6.6; the record, if the one on the disk is still the one read (what counts, and the pending step); `Folder::replace`; `still_leads_to`; the record without the step; the question file, if it is another. `Changed` starts the attempt again with a new look and the
  same entries; after the third what counted at the beginning is written back, without a pending step. Every file is written through `Folder::replace`. Seams are parameters of an inner `run_with`; there is no environment variable for them.
  An adoption is a path of its own: look, state, copies, record. **It never comes to `Folder::replace` of the settings.**
- [ ] **Step 4:** the same command. Expected: PASS on both systems.
- [ ] **Step 5: the histories of S3 on the real transaction** (the owner, 2026-12-23): the same generated histories, each run made by `run_with` on files in a directory of the test's own; after every step what is on the disk is what the test's own order of a run says it must be: the lists, the record's entries, whether a step is pending, the outcome, the state. Then the four mutations that S3 could only make in the
  test's own order, **in `transaction.rs`**: no pending step, going on from the raw old entries, a decision that is not held to its state, one whose state is looked at once. Each has to be found.
- [ ] **Step 6: commit** `ws: the Claude settings file is merged, kept or refused, and never guessed at`.
- [ ] **Step 7: an independent review of S4 and of how it meets S1 to S3,** in an environment in which no bare interpreter and no tool of the host can be started; every finding with its disposition; the last corrections reviewed as well. Then stop. S5 needs the owner's word.

### Task S5: the guards, the command, its gate contract, the release

**Done on 2026-12-27, in the pull request, which stays a draft.** Approved by the owner that day with a stop at 3,800 lines, on the existing branch only. It had been stopped on 2026-12-26 at the checkpoint of 3,350, which was passed (3,441), and a corrective pass came first (design, 12.2). The parts that had been kept apart went in one at a time, each counted before; then what their tests and the readers had found,
each with its test first. How it went, what was seen to fail, the reviews and what is not shown: the evidence, "Stage 3.1a, S5". **Its first tests were written after its implementation** (evidence); those of every correction before it.

**The order it was done in:** (1) the tests into the tree, seen to fail; (2) the parts of the unfinished S5, one at a time, each through the count; (3) what these tests and the readers found in it:

- a list that is no list, put right by hand: the message says that what comes back is asked about;
- the message for an empty file also says that obsolete rules may have stayed, and where the README says what to do;
- a decision that was not carried out says "was not done", and what is asked now, also after a kill between two writes;
- where the question file could not be written, the message still names the ways out;
- the first rules of a repository that had none are no sign of a stopped first run; and an unfinished one is not told as "a new one is begun";
- the administrator's settings are read with a byte order mark, too (a file, and one in `managed-settings.d/`);
- a comparison that fails does not say that the guard hooks were "not updated";
- a path with a typographic apostrophe in a command that is printed for PowerShell (it takes those for quotes);
- "a new file in its place" is not said where there was none (finding A7); finding 12: a corrected mode and a later failure; a directory that cannot be listed after a first merge is said (B12);
- a look that fails after the last write of the record: "may not be finished", not "was not", and both reasons where a flush failed too (E1, E2); "may have been written" where the write itself could not be confirmed (G4); and an own record that is still the one with the step is told as that, not as another program's (G3); the record is looked at as patiently as the settings are (E4);
- a unit test for the administrator's directory on each system, which no other test names;
- the values `0`, `false`, `no` and `off` of a variable stop no guard: Claude Code's documentation of its environment variables says so of all that are switches;

(4) the three older tests that say what was so before S5 (evidence); (5) the README, in it also: a copy from before the settings were encrypted stays in the clear, and `ws` does not list such copies; (6) the version, `CLAUDE.md`, the project's memory; (7) the 20,000 histories and the four breakages of the order on that program; (8) the review of S1 to S5 as a whole.

**Handed on by S4's reviews** (2026-12-24; each has its finding in the evidence). None of them loses or changes anything of a person's:

- `Why`, `Fate`, `Failure` and their words move to `provision/outcome.rs`, before the command's own are written. The steps of `merge` get the numbers of 6.5.
- An ordinary run "has something to do" also if only the record would change (`behind`).
- After a first run or a recovery that failed late, the next run still says that it was one.
- A temporary file in `~/.claude` that a killed run left is named by later runs also when the settings are there.
- A drop that was carried out is mentioned also when the flush after the step failed.
- A comparison that fails does not speak of "the merge".
- A path with an apostrophe in a command that is printed: quoted for the shell that the command is for.
- Windows: a file that another program holds at the first look is tried again, as at the step.
- A failed flush of the record says that it is one, not the system's reason alone.
- *(Done on 2026-12-26, before S5:)* no settings are read and nothing with content is written on NFS or any other file system that `ws` does not know (design, 6.4, also for what is not promised).

**Files:** Modify `crates/ws/src/provision/settings.rs`, `crates/ws/src/cli.rs` (`OWN`, dispatch), `crates/ws/src/checkrepo.rs`, `crates/ws/tests/no_python.rs`,
`crates/ws/tests/checkrepo.rs`,
`crates/ws/Cargo.toml` and `Cargo.lock` (0.3.0), `CLAUDE.md`.

**Interfaces:**
- `provision::settings::guards(places: &Places, merged: &Json, enforced: &Json) -> Vec<String>`: 6.7's table; empty when nothing that can be seen stops the guards, or may. The managed directory is a
  constant for each system; a debug build takes `WS_DEBUG_MANAGED_SETTINGS` instead.
- `provision::settings::main(args: &[OsString]) -> ExitCode`, dispatched as `"claude-settings"` through
  `guarded(None, …)`. No argument, `--compare`, or one of `--keep-rules`, `--drop-rules` and `--adopt-rules` with a state (8 hex digits); anything else, a decision without a state included, is 2 with one usage line, before anything is read. Statuses as in 4.2, 4 also for a decision that was not applied; with both 3 and 4 to say, both lines and 3.
- `checkrepo::settings_layers(tree: &mut Tree, invocations: &[Invocation])`, contract name `claude settings`; it calls `layers`.

- [x] **Step 1: tests** (written after the implementation that was kept apart, and seen to fail without it)**:**
  - `each_thing_that_stops_the_guards`: `disableAllHooks` `true`, `"true"` and `false`; each of the three managed keys, in the file and in `managed-settings.d/`; `strictPluginOnlyCustomization` as `true`, as a list with and without `hooks`, and as a number; a managed file
    that is not JSON, and one with a `policyHelper`; `CLAUDE_CONFIG_DIR` elsewhere and at `~/.claude`, `CLAUDE_CODE_SIMPLE` and `CLAUDE_CODE_SAFE_MODE`, each in the merged file's `env`, in a managed file's and in `ws`'s own environment; a hook file missing and
    not executable. Each gives its line and exit 3, also in a run that writes nothing; the harmless values of the same keys give none.
  - `the_words_of_success_do_not_promise_guards`: no output of a run that exits 0 holds "guard" or "active".
  - Through `World::command`: `the_command_merges_and_says_so_once` (one line naming the file; nothing printed when nothing changed and nothing is wrong); `a_failure_is_one_and_says_how_to_recover` (the empty file's message has the steps of 6.2);
    `a_conflict_is_four_and_names_the_three_ways_out` (with the state in the commands, which work as they are printed, and the question file's path); `the_same_decision_after_a_kill` (the settings were written: 4, and the message says that nothing waits); `a_decision_for_another_state_is_four_and_changes_nothing_it_was_about`; `the_first_merge_says_how_many_rules_were_there` and which of a first run and a recovery it was;
    `the_advice_to_review_is_given`: the message with the command that restores a copy, the one of a first run and the one of a recovery each say that obsolete permission rules may have stayed, and where the README says what to do;
    `compare_speaks_in_numbers` (each line of 6.5's step 1, statuses 0, 1 and 4); `the_command_in_the_message_puts_the_copy_back` (started as it is printed, in the world); `no_output_holds_a_value` (marker words, for each status); `the_words` (2); `an_older_binary_refuses` (the checkout copy pins 9.9.9 and
    `WS_ASSUME_RELEASE=1`, because a development build never refuses: 1, file untouched).
  - `no_python.rs`: a case for `claude-settings` in a world with the two layers, the three hook files (executable) and an empty managed directory: exit 0, nothing started, `git` included (12.4).
  - `tests/checkrepo.rs`: `a_tree_that_calls_the_merge_must_have_its_layers`: with a task that runs
    `ws claude-settings` in the template form, each breach of 4.4 (a missing layer, one that is a list, a name twice, an event that is not a list, a hook command of another form, a rule twice, a rule in two lists, **and each row of 4.4's table of shapes that must never reach the merge, with its example**) is
    one finding; the good tree has none; the same layers in a tree that does not call the command
    give none. `a_task_never_answers_for_a_person`: `ws claude-settings` with any word in a task is a finding (each of the four is tried), and so is `ws claude-settings "$@"` (`Call.open_ended`).
    `the_real_checkout_with_a_pin_passes` copies a fixed list of parts: `dotfiles/claude` joins it here, or the switch would
    fail this test.
    (The paths are in `ws-ci.yml` since 3.0. Not all of `dotfiles/claude`: the weekly bump changes `CLAUDE.md` there.)
- [x] **Step 2:** run the test files. Expected: FAIL, "no case runs `ws claude-settings`" among them.
- [x] **Step 3: implement**; set the version to 0.3.0; add the command to `CLAUDE.md`'s `ws` section with the rules that only
  `provision::settings` knows the merge, that nothing prints a rule, and that no reading of an empty or damaged file leads to a write.
- [x] **Step 4:** `cargo test --workspace --locked --no-fail-fast`, `cargo clippy --workspace --all-targets --locked -- -D
  warnings`, `cargo fmt --all --check`, and the lint. Expected: all pass.
- [x] **Step 5: commit**, in parts that can be read one after the other; the pull request has the line count.
- [x] **Step 5a, before the merge:** a look at a host that enforces SELinux, by `docs/superpowers/acceptance/stage3.1a-selinux-host.md`, with its script and with the program built from the commit that is to be merged. It is mandatory (the owner, 2026-12-26; finding 15). The merge publishes 0.3.0, and a release cannot be changed. Access to the host is approved by itself. (2026-12-28: the script was corrected, so that nothing that was not read counts as seen. The target is in section 9 of that text: two disposable machines, el8 and el9. **Done the same day on both, and passed;** a program without the comparison failed there by 5 and 6 alone. AlmaLinux, not RHEL. Whether it is enough is the owner's to say, with the merge.)
- [x] **Step 6, after the approved merge:** `ws-release.yml` publishes 0.3.0 and opens the pin's pull request. Verify the release
  as in phase 2 (checksums, attestation for both archives, and a wrong-digest control), and time the command 100 times in a
  scratch home on each host with the released binary, against section 9.2's objectives. Report; the pin's merge is a
  separate approval. (2026-12-28: merged as `e5c6648b`, 0.3.0 published and verified, and the time on WSL is under its objective. The job of #270 that started 0.2.0 is repaired (#273), and #270 is green.
  2026-12-29: the time on Windows 11 is under its objective too, mean 24.14 ms. The evidence has the measurements. The pin's pull request, #270, was merged the same day as `7414b570`. **The owner has accepted and closed 3.1a, with two of its measurements put off, and neither of them passed:** the time on RHEL is not measured, and has to be before 3.1b is activated there; an update as a whole on Windows can be measured only after 3.1b. 0.3.0 is on no host yet.)

**Rollback of 3.1a:** nothing calls the command, so leave the pin. (A reverted pin does not stay reverted: the daily run of
`ws-release.yml` proposes the highest release again.)

## Stage 3.1b: Claude settings, the switch

### Task S6: the callers

**Files:** Modify `tasks/claude` (step 3 moves to the start), `config.windows.toml` (`claude-settings-win`), `bootstrap.ps1`
(`Invoke-ClaudeSettingsMerge` and the closing lines), `scripts/test-claude-settings-merge.ps1` (its last two cases move, see step 1),
`scripts/ws-install-check.sh`, `scripts/ws-install-check.ps1`, `.github/workflows/ws-compat.yml` (the case names, and the Windows job's filter, which gains
`dotfiles/claude/settings` and `environments/`), `scripts/check-invariants.sh`,
`config.toml` (the comment at line 171), `README.md`, `docs/claude/verification.md`, `CLAUDE.md`.
Create `scripts/test-claude-settings-callers.ps1` and list it in `scripts/check-ps.ps1` and `lint.yml`'s `windows-http` job.

This pull request does not change `settings.enforced.json`'s permission list (section 11).

**Before any ordinary update of a host** (the owner, 2026-12-29): an update still runs the jq merge, and that replaces the list of allowed commands whole, so a person's own rules in it are lost. So first a look that only reads, a private backup that is verified, and a way without a silent loss. If the merge would remove a person's rules, stop before the update and report the choices; never accept or reconcile such a loss for the owner.

**Handed on by the review of S1 to S5** (2026-12-27; each has its finding in the evidence):

- C6, D16: the gate reads the tasks, the hooks and the actions, and nothing else. The lint of step 1 is what looks at `bootstrap.ps1`, the scripts and the workflows, so it comes with the callers and not after them. It also refuses a call whose whole path is in a variable where the gate reads (`"$dir/ws" claude-settings`, as step 3 has it for `tasks/claude`, has to be a form that the gate knows, or be written in another way: decide that first).
- C24: the gate asks whether the file that an enforced hook names is in the checkout.
- C4: with the switch the README's sentence goes that the jq merge does not keep what was decided.

- [ ] **Step 1: failing tests:**
  - `ws-install-check.sh` and `.ps1`, a new case `settings` **after `hooks`** (which writes `miserc.toml`; without it Windows does
    not load `config.windows.toml`): in the check's scratch home, with an older `ws` stand-in first on `PATH`, run the tree's own
    `claude-settings-win` with `mise run --skip-tools` (Windows), or `tasks/claude` with a stand-in `claude` that exits 0, so that
    nothing is downloaded (Linux; the task's other steps are soft in a bare container). Assert: the enforced hooks are in the file, the
    stand-in was not started, and with a damaged and with an empty `settings.json` the task's exit is 0, the file is unchanged and the output says so (on Linux with the task's `!` line, on Windows with `ws`'s own). On Linux also: with **no `claude` on `PATH` and a
    `curl` stand-in that fails**, which is what stops the task before the merge today, the hooks are in the file all the same (problem 13). The container may lack the hook files: the command's own status is then 3, and the case accepts that and checks that its line is there.
  - `test-claude-settings-callers.ps1`, with stand-ins for `mise` and `ws`: the post-tools hook runs `claude-settings-win`;
    `Invoke-ClaudeSettingsMerge` starts the `ws.exe` that `mise where` names, never one from `PATH`, also for
    `-SkipDotfiles -SkipToolInstall`; for each of the statuses 1, 3 and 4, for no mise and for no pin, **with `-MaintenanceOnly` (what every update runs) and without it**: `bootstrap.ps1` ends with 0, and its very last line is the warning, after the application list too; for 0 it is not. `ws` gets `WS_REPO`, the checkout given by `-RepoPath`.
  - `check-invariants.sh`: `--keep-rules`, `--drop-rules` and `--adopt-rules` stand in no task, script, config, workflow or `bootstrap.ps1`, and those files name `claude-settings` only in the forms above.
- [ ] **Step 2:** run both. Expected: FAIL (the old scripts run).
- [ ] **Step 3: change the callers.**
  - `tasks/claude`, as its first step:

```bash
settings=0
{ dir="$(mise -C "$HOME" where github:ArrushC/workstation)" && "$dir/ws" claude-settings; } || settings=$?
case $settings in
0) ;;
4) echo "  ! some of Claude Code's permission rules wait for an answer (see above)" >&2 ;;
*) echo "  ! do not count on Claude Code's guard hooks (see above)" >&2 ;;
esac
```

  - `config.windows.toml`: `run_windows = '"{{ tools["github:ArrushC/workstation"].path }}\ws.exe" claude-settings || exit /b 0'`
    and `run = "true"`.
  - `bootstrap.ps1`: the function asks `mise -C $env:USERPROFILE where …`, starts `ws.exe claude-settings` with `$env:WS_REPO = $RepoPath` (put back afterwards), and keeps a non-zero status in `$script:ClaudeSettingsProblem`. One function says it again, called right before the script's last `exit 0` and right before the one of `if ($MaintenanceOnly)`. The merge's call stays where it is,
    for every kind of run.
  - `README.md`: the settings paragraph (what is whose; a person's own rules stay; the exit statuses; what `ws` cannot see, 6.7), a section "When Claude's settings can't be merged" with the recovery of 6.2, the comparison and the three decisions of 6.5 with what a state is, what `question.json` is and is not, and the restore of 6.6;
    **a section "After restoring settings, bringing them from another host, or losing ws's record"** with 6.6's warning (obsolete rules can stay without a word) and its four steps, linked from each of the others;
    line 156 (`-MaintenanceOnly`) says that the merge needs mise and the pinned `ws`.
- [ ] **Step 4:** run both again, `mise run lint`, and the gate of the pinned release on the tree (`ws check-repo .`).
  Expected: PASS; no findings.
- [ ] **Step 5: commit** `The Claude settings merge runs in ws`; pull request.

### Task S7: host acceptance

No update is run to prepare a host, and nothing is done to make its lists equal the repository's (section 11).

- [ ] **Step 1: look, before each update and read-only,** on WSL, RHEL and Windows: the released binary from its archive, checked against its digest, in a new directory of its own; `ws claude-settings --compare` with `WS_REPO` set to an export of the tree that is to be deployed there. Record the numbers it gives; SHA-256, mode or access list and
  modification time of `~/.claude/settings.json` **before and after the look** (equal); the number of its keys; that there is no `<state>/claude-settings/` before or after; the tree's status.
- [ ] **Step 2: the private copy** of the file, outside the checkout and outside `ws`'s state directory, its digest equal to the file's. Without it the host is not updated. Report the numbers of step 1 to the owner; a host whose `allow` list has rules that are not the repository's will wait for an answer, and that is said beforehand.
- [ ] **Step 3: the ordinary update,** by the owner or on the owner's approval, one host at a time: WSL, then RHEL, then Windows. If the file changed since the copy, the copy is made again first.
- [ ] **Step 4: after it,** compare with the private copy, on the host, and report numbers only: every key path the enforced layer does not name is there with an equal
  value; **every permission rule that was there is there**; the guard hooks are first in their events; mode 0600 on Linux, the same access list on Windows; the message said "first run", with the number of rules that were there before, and the record claims none of them; `ws`'s own first copy equals the private one; the exit status is 0, or 4 with a
  conflict that step 1 announced; a second update leaves the bytes and modification times of the file and the record as they are.
- [ ] **Step 5: open conflicts.** A host with an unresolved permission conflict is not accepted, unless the owner accepts that one by name (host, list and number of rules). The person decides it, in their own terminal, from the question file. Nothing of that file goes into the evidence but its numbers.
- [ ] **Step 6: adoption, at the owner's choice and on their approval for each host:** they see that host's numbers and state, and read the rules in its question file; `ws claude-settings --adopt-rules <state>`; the settings are byte-equal before and after, two more copies are there, and `--compare` counts none as "there before". Not adopting is a complete result too.
- [ ] **Step 7: privacy, read-only,** on each host: the owner and the mode, or the access list by SID, of `<state>/claude-settings/`, the record, the question file and one copy: as 6.5 says. The update's output and the logs it wrote are searched, on the host, for each rule in the question file; only the number of hits is reported. It is 0, but for a rule that is an ordinary word (the name of a tool), whose hits are looked at one by one.
  (On RHEL that includes the durable update log.)
- [ ] **Step 8: the guards themselves,** on each host: give each of the two guard scripts, started as Claude Code would start it (on Windows through Git Bash by its full path), one made-up input it must refuse and one it must pass, on standard input. Nothing it names exists. Record the
  answers.
- [ ] **Step 9: in a scratch home on each host,** with the released binary: an empty file, a malformed one, a link, a personal rule, a conflict, the three decisions, one with a state that is no longer true, and an old settings file put back with a made-up rule that the record never saw: it stays, unreported, and the message says to review (case 4 as 6.5 describes it). Compare with 6.2, 6.3, 6.5 and 6.6.
- [ ] **Step 10:** add to the evidence (`docs/superpowers/specs/2026-12-22-ws-phase3-evidence.md`, which holds the design's reviews and is continued by
  every stage, as phase 2's was; no private name, rule or value) and ask for acceptance.

**Rollback of 3.1b:** copy `~/.claude/settings.json`, revert the pull request and update. The old scripts are still in the tree and read the same file, **but they remove a person's own permission rules at every update**, as they
do today (section 11). So no host is updated after the revert before that copy is made. Whoever puts a copy back reviews its permissions against the current `settings.enforced.json` (6.6). Before a second switch `<state>/claude-settings/permissions.json` is renamed on each host, by the owner or on their approval, and its directory left (section 11): that merge is then a recovery.

## Stage 3.1c: Claude settings, the deletion

### Task S8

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

## The review of the size

### Task R1 (after 3.1a is merged, before 3.2a is begun)

- [ ] **Step 1:** count as section 12.2 says, for each part in its table, and set the count beside the prediction.
- [ ] **Step 2:** a new estimate for 3.2a, part by part, from what 3.1a's parts turned out to cost.
- [ ] **Step 3:** for each part over its prediction, and for each safeguard: what it protects against, and what leaving it out would mean. A recommendation for each: keep, simplify, or drop.
- [ ] **Step 4: go on in Rust, or repair the Python?** A genuine comparison for what is left (3.2a to 3.2c), and not a defence of what was begun: cost, maintenance, reliability and speed of both, with the numbers that 3.1a has given (the owner, 2026-12-27).
- [ ] **Step 5: what is held by prose only** (the last general reader's observation on 3.1a, kept by the owner's word of 2026-12-28). `record()` in `provision/transaction.rs` is the function that an edit breaks most easily. What keeps a merge whole is written in comments and held by tests, and not by types:
  - whoever may be asked is asked (`ask()`) before anything that is not the replacement itself;
  - what is encrypted is known before any copy is made, and only `own()` sets that mark;
  - after each writing of the record, what the run knows of it (`basis.record`, `is_pending`) is set anew;
  - `became` is set in `write` alone;
  - `Basis.kind` is a string where it could be an enumeration.

  For each: could a type hold it, what would that cost, and is it worth it before more is built in the same way?
- [ ] **Step 6:** present it to the owner. Stage 3.2a begins on their word. R1 is mandatory before it.

**The same review is due at once, wherever the count reaches 1,300** (section 12.2): during 3.1a, before its pull request is opened; during 3.2a, at that commit. Nothing further is written until the owner has answered. (Held on 2026-12-23. The next one is due where the count reaches 2,300.)

---

## Stage 3.2a: dependency environments, the program (release 0.3.2)

One pull request; its five commits are reviewed one by one.

### Task E1: inputs, key and recipe

**Files:** Create `crates/ws/src/provision/environments.rs`, `crates/ws/tests/fixtures/phase3/recipes.txt`. Modify `crates/wsdev/src/release.rs` (`version-check`).
Test: `crates/ws/tests/provision_environments.rs`, `release.rs`'s own.

**Interfaces:**

```rust
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind { Python, Lsp }
/// Raised when the way of building changes, so that every host builds again.
pub const RECIPE: u32 = 1;
pub struct Manifest {
    pub inputs: Vec<(&'static str, Vec<u8>)>,   // the two files, in a fixed order
    pub launchers: Vec<(String, String)>,       // command name, path below the generation
    pub check: Vec<String>,                     // Python: modules to import. Lsp: empty
}
pub struct Manifests { pub python: Manifest, pub lsp: Manifest }
/// Always both: a name may not be used twice across them, whichever is being built.
pub fn manifests(repo: &Path) -> Result<Manifests, String>;
pub fn key(kind: Kind, runtime: &str, inputs: &[(&str, Vec<u8>)]) -> String;

/// All that decides how a generation is made. `<generation>`, `<runtime>` and `<uv>` stand for paths.
pub struct Recipe { pub copied: Vec<&'static str>, pub build: Step, pub check: Vec<Step>, pub present: Vec<String> }
pub struct Step { pub argv: Vec<String>, pub env: Vec<(&'static str, Option<String>)>, pub directory: &'static str }   // `None`: removed
pub fn recipe(kind: Kind, windows: bool, manifest: &Manifest) -> Recipe;
impl Recipe { pub fn text(&self) -> String; }
```

The key is the first 20 hex digits of the SHA-256 of `"{RECIPE}\n{kind}\n{runtime}\n"` (`kind` is `python` or `lsp`), then for
each input `"{name}\n{length}\n"` and its bytes.

- [ ] **Step 1: failing tests:**
  - `the_key_is_fixed`: `key(Python, "/r/python", [("pyproject.toml", "a"), ("uv.lock", "b\n")])` is `6c98ad77acf33b0970dd`;
    `key(Lsp, "/r/node", [("package.json", "{}"), ("package-lock.json", "{}")])` is `c37f420b7a041f22d930`. One changed byte in
    any field changes it, and moving a byte from the end of one input to the start of the next changes it.
  - `a_way_of_building_has_its_number`: `recipes.txt` has a line `1 <sha256>` for the four recipes' texts together (both kinds, both systems, for a fixed small manifest). The last line's number is `RECIPE` and its digest is the present one. The failure message prints the text and ends
    "if this is meant, raise RECIPE and add a line".
  - `a_released_recipe_is_never_edited` (`release.rs`): `version-check` reads `recipes.txt` in the highest release's tag: each of its lines must stand unchanged at the start of the present file; a tag without the file asks nothing.
  - `the_servers_come_from_the_lock`: for the committed `package-lock.json`, the ten command **names** of today, written out in the
    test. Their paths are compared with `LSP_BINS` only while the old script exists. So a bump that moves an entry point passes,
    and one that adds or drops a command fails until a person has looked at it and changed this list; no release is needed for that.
  - `the_python_lists_come_from_the_manifest`: `launchers` and `check` in order, after `wpy`; refused when the table is
    missing, a list is empty, or a module is not `[A-Za-z_][A-Za-z0-9_]*`.
  - `a_name_or_path_that_could_do_harm_is_refused`: a table with a row for every line of 5.5's first table: a dot, a space, `-x`, 65 letters, `é`; `con`, `Com1`, `LPT9`; every reserved name, in another case too; `Tsc` beside `tsc`; a name in both environments; `wpy` in the manifest;
    paths `/x`, `../x`, `a/../b`, `a//b`, `a\b`, `C:x`, `C:/x`, an empty one, `a b`, `a.`, `nul.js`, `a?b`, `a"b`, `a<b`. For both sources, and for either `Kind` asked for. The committed lock's ten pass. The message names the package and the rule.
  - `a_lock_that_cannot_be_followed_is_refused`: `lockfileVersion` 2; a direct dependency without its `packages` entry; `bin` as text; a scoped package's entry is found.
- [ ] **Step 2:** `cargo test -p ws --test provision_environments`. Expected: FAIL to compile. **Step 3: implement.**
- [ ] **Step 4:** the same command. Expected: PASS. **Step 5: commit** `ws: the dependency environments' inputs, key and recipe`.

### Task E2: launchers

**Files:** Create `crates/ws/src/provision/launchers.rs`; test in `provision_environments.rs`.

**Interfaces:**

```rust
pub fn text(argv: &[String], windows: bool) -> String;
pub enum Place { Free, Ours(Seen), Foreign(String) }    // what it is, for the message
/// What stands at `name` (`name.cmd` on Windows) in `folder`. A look reads at most 64 KiB.
pub fn place(folder: &Folder, name: &str) -> std::io::Result<Place>;
pub enum Written { Yes, Same, Foreign(String) }
/// Writes it where the place is free, or ours and different.
pub fn write(folder: &Folder, name: &str, argv: &[String]) -> std::io::Result<Written>;
```

- [ ] **Step 1: failing tests:**
  - `launcher_text_is_the_pythons`: for argv with a space, `'`, `"`, `$`, `%`, `&` and a non-ASCII letter, the same bytes as
    `tool-env.py`'s `launcher` for both systems (run through the old script on its own system; the other system's text is
    written out).
  - `a_launcher_starts_from_an_odd_home` (review focus 1): `write` into, and naming a stand-in under, a directory of the
    world named `o'brien 100% dir`; the launcher starts it with the arguments `a b`, `%PATH%`, `'` and an empty one, all received as
    given, and `place` says `Ours`. Also with `HOME` spelled with a double slash. On Windows the command line is `cmd /d /s /c "<launcher and arguments>"`, passed with `raw_arg`, and `%PATH%` is left
    out, because `cmd` expands it before the launcher runs.
  - `whose_a_launcher_is`: ours: the text of both writers, for a generation with and without a suffix, and under another root (the data directory was moved). A language server's, whose first word is node and whose second lies in a generation. Not ours: the same with one line added, with neither word in a generation, an empty file, a script of another tool, a
    file of 65 KiB, a link to one of ours, a directory.
  - `another_tools_file_is_never_written_over`: for each of those, `write` answers `Foreign` and the file, its link and its target are the same.
  - `one_that_appears_or_changes_meanwhile_is_foreign_too` *(in the module)*: at `Stage::Written`.
  - `an_unchanged_launcher_is_not_written`, and `a_launcher_that_lost_its_exec_bit_is_written` (Unix).
- [ ] **Step 2 to 4:** as in E1. (`core::process::posix_join` is the `sh` quoting; `Folder::replace` the write.) **Step 5: commit** `ws: launchers, and whose they are`.

### Task E3: the sync

**Files:** Modify `environments.rs`, `crates/ws/src/core/delegate.rs` (`Watch::run_tied`), `crates/ws/src/core/process.rs` (`waiting::Tie` reachable from there; no behaviour changes), `crates/ws/src/core/owned.rs`,
`crates/ws/src/cli.rs` (`OWN`, dispatch: the tests below start the command), `crates/ws/tests/no_python.rs`. Test: `provision_environments.rs`, and `owned.rs`'s own.

**The provisioning lock is made here** (it was in S3 until 2026-12-23). It shares no code with the settings' lock: it is inherited by what it is held for, so it is only ever closed and never unlocked, its wait is counted against one budget for all of a command's locks, and an interrupt ends the wait (5.6). `crates/ws/src/provision/budget.rs`:
`Budget::of(bound)`, `enum Wait { Refused(String), Interrupted }`, `take(path, &mut Budget, Option<&Watch>) -> Result<File, Wait>` (never through a link; polled every 25 ms; says once that it waits; the refusal says which lock, how long for it, how long in all). Tests: `only_waiting_uses_the_budget`, `the_budget_is_for_all_locks_together`,
`a_link_at_the_lock_is_refused`, `the_refusal_says_which_and_how_long`, `an_interrupt_ends_the_wait`, `the_lock_file_is_never_written`.

**Interfaces:**

```rust
/// Where an environment lives. `node` is what the servers' launchers start; the Python's start their generation's own.
pub struct Places { pub kind: Kind, pub root: PathBuf, pub launchers: PathBuf, pub node: Option<PathBuf> }
pub fn python_places() -> Result<Places, String>;               // asks nobody
pub fn server_places(node: &Path) -> Result<Places, String>;
pub enum Tools { Python { python: PathBuf, uv: PathBuf }, Lsp { node: PathBuf } }   // its `Kind` is `tools.kind()`
pub enum Stop { Failed(String), Interrupted }
pub fn tools(kinds: &[Kind], watch: &Watch) -> Result<Vec<Tools>, Stop>;    // only the `mise which` calls that `kinds` need, at the same time

pub enum Failure {
    Unchanged(Stop),                                                     // before `current.json`
    Published { why: Stop, behind: Vec<String> },                        // after it: the launchers that were not written
}
pub struct Synced { pub generation: String, pub built: bool, pub foreign: Vec<(PathBuf, String)> }
pub fn sync(repo: &Path, manifest: &Manifest, places: &Places, tools: &Tools, rebuild: bool, budget: &mut Budget, watch: &Watch) -> Result<Synced, Failure>;

/// What the words after `tool-env` ask for; for the command and, in E5, for the gate. `status` and `--clean` are words from E4 on.
pub struct Asked { pub status: bool, pub kinds: Vec<Kind>, pub rebuild: bool, pub clean: bool }
pub fn words(args: &[String]) -> Result<Asked, String>;
/// Through `guarded(None, …)`; exit statuses as in 4.2; one `Budget::of(120 s)` and one `Watch` for the command.
pub fn main(args: &[OsString]) -> ExitCode;

// core::owned: a failed build is removed with these, and from E4 on an old generation
/// The directory `name` in the held `parent`, opened as itself, never through a link, and held, to be removed. An error for a link or another reparse point.
/// Unix: opened from `parent`, and its removal ends with `unlinkat` from there; `path` is for messages. Windows: by `path`, which cannot lead elsewhere while `parent` is held.
pub(crate) fn existing_in(parent: &Held, name: &str, path: &Path) -> std::io::Result<OwnedDir>;
impl OwnedDir { pub(crate) fn remove_file(&self, name: &str) -> std::io::Result<()>; }   // through the held directory

// core::delegate
impl Watch { /** As `run`. On Windows the program is in a job that ends when `ws` does, and with the program: a helper it left ends too. */ pub fn run_tied(&self, command: Command) -> Result<Finished, Step>; }
```

`watch` is `core::delegate::Watch`, started once in `main` before the first question to mise.

- [ ] **Step 1: failing tests.** The first group is run by the old script and by the binary in two equal worlds and compared (exit
  status, each stand-in's arguments, directory and named variables, files, modes, generations), after `Seen::without_keys`. The named
  differences are: the key; `-I`; the messages; the time and order of the `mise which` calls (the binary asks for all at once, the
  Python asks for node only after the Python environment); the byte the Python writes into `.install.lock` on Windows; the empty `.building` file; the record written before the launchers, which
  shows only in the failed-publication case, where each side is held to its own order; and, for E4's `--clean` on Unix, that `core::owned` opens up a directory without write permission and removes it, where the Python reports it.
  - From `test-tool-env.py`, by the same names: `repeat_reuses_generation_and_repairs_launcher`,
    `changed_lock_publishes_new_generation_and_keeps_old`, `failed_install_keeps_working_launchers_and_retry_succeeds`,
    `failed_smoke_does_not_publish`,
    `rebuild_new_path_is_not_relocated_and_is_reused`, `python_uses_locked_sync_with_selected_runtime`,
    `damaged_published_generation_is_rebuilt_beside_it`, `published_generation_without_marker_is_never_rebuilt_in_place`,
    `failed_rebuild_of_unmarked_published_generation_changes_nothing`,
    `unrecorded_generation_the_launchers_run_is_not_rebuilt_in_place`,
    `failed_validation_publishes_nothing_and_leaves_no_partial_generation`, `corrupt_record_is_rebuilt`,
    `repeat_install_with_nothing_changed_renames_nothing`.
  - `failed_publication_keeps_the_record_and_a_rerun_completes_it` becomes `failed_publication_is_published_and_a_rerun_completes_it`: Unix: the launchers' directory may not be written to; Windows: the third launcher is held open without sharing. Exit 1, the record names the new
    generation, the message names the launchers behind, which run what they ran before; with the obstacle gone the next sync starts no uv or npm and ends right. **Also after `--rebuild` and after a repair**, where the Python builds again.
  - `the_words`: a table: none, `all`, `python`, `lsp`, `--rebuild` before or after the kind; 2 for `env`, two kinds, `--upgrade`. (E4 adds `status`, `--clean`, both options, and 2 for `status --clean`.)
  - `reshim_follows_the_servers_only`: `mise reshim` once after `all` or `lsp`, never after `python`, and not after a failure. `python_fails_and_the_servers_are_not_tried`: as today, the first failure ends `all`.
  - `no_python.rs`: `tool-env lsp` runs with no Python anywhere and never asks mise for one. `pythons_asked_for` refuses every `mise which` but restic's today; it now also allows exactly `which node` and `which uv`, for this
    command alone. `tool-env python` is listed as the one command whose work is a Python (4.6), with a test of its own: by `WSFAKE_RECORD_SELF`, the only Python started is the generation's, by its absolute path, never a tripwire.
    `a_missing_runtime_is_named`: without a pinned Python, `tool-env python` fails and says which runtime is missing and the task that installs it.
  - `the_build_is_the_recipe`, for both kinds, from `WSFAKE_RECORD_ALL`, with the paths put back into placeholders: each call's arguments and directory are the recipe's; its environment is the one `ws` was given with exactly the recipe's changes; what lay in the
    generation when the build was started is `copied` and `.building`; the generation at the end is that, what the stand-in built, and `.complete`. The test's own check: a `ws` that is given one variable more shows it in the comparison.
  - `stopped_at_each_row`: the states of 5.4's table, made by hand or by killing `ws` by its handle at a held stand-in; the next sync does what the table says, and the number of builds is the table's.
  - `a_record_that_names_a_path_is_damaged`: `"generation": "../../x"`: treated as no record; nothing outside the root is looked at.
  - `what_stands_at_a_launchers_place`: a link, a directory and another tool's file, there before the sync or put there during the build: exit 0, the thing unchanged, `current.json` new, every other launcher written, the message names the file and what to do. The next sync says it again and builds
    nothing; with it gone, the launcher is written. **The settings merge that comes later in the same bootstrap is reached**: with the hook's own task line and stand-ins, the task ends with 0.
  - `an_entry_outside_the_generation_is_refused` (Unix; `.build`'s `link`): a link leading out of it at a launcher's path: not published. The virtual environment's `python` is a link to the runtime given in every ordinary case; one leading to another: not published.
  - `a_second_sync_waits_and_finds_the_work_done`: uv held by its stand-in; the second process says once that it waits; after
    the release both exit 0 and uv was started once.
  - `a_wait_that_runs_out_changes_nothing`: bound 300 ms through `WS_DEBUG_TOOL_ENV_WAIT_MS` (debug builds only, as
    `WS_DEBUG_REGISTRY_LOCK_MS`); exit 1; the message names the lock file, the time waited for it and in all, and what was done before; no file changed. `the_wait_is_for_the_whole_command`:
    with `all` and the second root's lock held, the time already waited for the first counts, and a long build does not.
  - `an_old_sync_and_a_new_one_exclude_each_other`: both ways round, Linux and Windows, with the Python's process holding or
    asking. The binary waits for the Python; the Python fails at once against the binary, on Windows at the byte it writes before
    it locks. (That std's lock and `msvcrt.locking` exclude each other is already measured: phase 1's evidence, stage 3.)
  - `ctrl_c_ends_the_build_and_leaves_nothing`: an interrupt to the process group while uv holds: 130, no unmarked directory, the
    published environment unchanged. `ctrl_c_while_waiting_for_the_lock`: 130 within a second. `ctrl_c_while_mise_is_asked`: 130, nothing changed. `ctrl_c_after_publication` (at a seam after `current.json`, debug builds only: `WS_DEBUG_TOOL_ENV_HOLD`, as
    `WS_DEBUG_REGISTRY_HOLD`): every launcher written, no `mise reshim`, 130, the message says that it is published.
  - `a_tool_outlives_ws_only_on_linux`: `ws` killed by its handle while the stand-in holds. Linux: the stand-in lives, and `.building` is locked until the test releases it. Windows: the stand-in is gone within two seconds, without its `.ended` file; `a_helper_the_tool_left_ends_with_it` (Windows, `.spawn`).
  - `the_persons_network_settings_reach_uv_and_npm` (review focus 2): `HTTPS_PROXY`, `SSL_CERT_FILE`, `NODE_EXTRA_CA_CERTS`,
    `UV_INDEX_URL` and `npm_config_registry`, set by the case, are recorded by both stand-ins as set.
  - `a_python_path_does_not_change_the_check`: `PYTHONPATH` set by the case; the check's arguments begin `-I -c`.
- [ ] **Step 2:** `cargo test -p ws --test provision_environments`. Expected: FAIL to compile.
- [ ] **Step 3: implement** in 5.4's order. The choice of generation is one function without effects, `choose(record, key, state_of, rebuild) -> Choice` with
  `Choice::{Check(name), Build(name)}`, tested by a table of the rows of `tool-env.py:199–217`. `.building` is made with `create_new`, locked, and given to the tool as standard input on Linux; `ws` closes its own copy and never unlocks it. On Windows standard input is empty, and `run_tied` starts the tool. The interrupt is looked at before each step up to `current.json`, and after the last launcher. After a failed or interrupted build
  the directory is removed with `existing_in`, and only when the tool has ended; if it cannot be removed, that is said. The LSP check
  is: every launcher's file exists, then `--version` of `typescript-language-server` and `tsc`, as today.
- [ ] **Step 4:** the same command. Expected: PASS on both systems. **Step 5: commit** `ws: build and publish the dependency environments`.

### Task E4: cleaning and status

**Files:** Modify `environments.rs`, `crates/ws/tests/no_python.rs` (`tool-env status`: never asks mise for a Python); test in `provision_environments.rs`; what needs a seam *in the module*.

**Interfaces:**

```rust
// provision::environments
pub struct Cleaned { pub removed: Vec<PathBuf>, pub left: Vec<(PathBuf, String)>, pub interrupted: bool }
pub fn clean(places: &Places, manifest: &Manifest, budget: &mut Budget, watch: &Watch) -> Result<Cleaned, Stop>;
pub struct Status { pub problems: Vec<String>, pub notes: Vec<String>, pub generations: usize, pub runtimes: usize }
impl Status { pub fn line(&self) -> String; pub fn code(&self) -> u8; }          // the line says for each problem what to do about it
pub fn status(repo: &Path, watch: &Watch) -> Result<Status, Stop>;       // asks mise for node and the prunable runtimes, never for a Python
```

- [ ] **Step 1: failing tests:**
  - By the old names: `clean_keeps_only_the_published_generation`, `clean_reports_a_generation_it_could_not_remove`,
    `clean_without_a_published_generation_removes_nothing`, `without_clean_nothing_is_removed`,
    `status_reports_published_and_reclaimable`, `failed_cleanup_exits_nonzero_and_skips_prune`,
    `successful_cleanup_prunes_once`, `one_environment_never_prunes`. (`clean_reports_a_generation_it_could_not_remove`: Windows, with a file held open; on Unix the generation that a stand-in still holds.)
  - `a_removal_begins_with_the_marker`: a generation that cannot be removed whole (Unix: a file that may not be unlinked, by a parameter; Windows: a
    file held open) has no `.complete` afterwards. `one_whose_marker_stays_is_left_whole`: every other file is still there.
  - `clean_never_leaves_its_root`: each with a target outside that holds a `.complete` and a file, compared before and after: a generation's name that is a link or a junction (left and named, exit 1); a link and a junction inside a generation (removed as themselves); a generation swapped for a link between the
    look and the removal *(in the module)*; **the root renamed after it was opened and a link to the target put in its place** *(in the module)* (Unix: what is removed is in the root that was opened, the target is untouched; Windows: the rename fails); the root itself a link or a
    junction (nothing removed, exit 1); a hard link to a file outside (the file stays).
  - Names that are not `^[0-9a-f]{20}(-[0-9a-f]{8})?$` stay.
  - `clean_waits_for_no_orphan_and_removes_none`: `ws` killed in a build whose stand-in holds: `--clean` leaves that directory, says why, exit 1, no prune; the stand-in is released and still writes its `late` files without an error; after it has ended `--clean` removes the directory. Unmarked without `.building`: removed.
  - `clean_removes_nothing_while_a_launcher_lags`: the state after an interrupted publication: `clean` alone removes nothing and says which launcher; `ws tool-env --clean` syncs first and then removes.
  - `ctrl_c_while_cleaning`: while it waits for the lock: 130, nothing removed; while the first of two generations is being removed (*in the module*, on `clean`): that one is gone, the second whole, and `interrupted`; through the command, held by `WS_DEBUG_TOOL_ENV_HOLD`: no prune, 130, and the message says so.
  - `another_tools_file_does_not_stop_a_cleanup`: a foreign file at one place: the old generations go, `status` still names the file.
  - `every_launcher_is_looked_at`: one launcher other than the first has another text, one is missing, and one place holds another tool's file: 1, naming each.
  - `a_generation_deleted_by_hand` (review focus 4): 1; then a sync builds and exits 0.
  - `status_counts_what_mise_would_prune`: from `mise ls --prunable --json`; when that call fails or is not JSON, the line
    says that runtimes were not counted, and the code is that of the rest.
  - `status_changes_nothing`: the world before and after is equal, with an install lock held by another process.
- [ ] **Step 2 to 4:** as in task E3; `owned.rs`'s present tests pass unchanged. **Step 5: commit** `ws: clean up and report the dependency environments`.

### Task E5: the gate, the real tools, the release

**Files:** Modify `checkrepo.rs`, `tests/checkrepo.rs` (`environments` joins the parts that
`the_real_checkout_with_a_pin_passes` copies), `scripts/test-tool-env-real.py`, `.github/workflows/ws-ci.yml` and
`crates/wsdev/tests/workflows.rs` (that script), `crates/ws/Cargo.toml`, `Cargo.lock` (0.3.2), `CLAUDE.md`.

**Interfaces:**
- `checkrepo::environment_inputs(tree, invocations)`, contract name `dependency environments`; it calls `manifests` and `words`.
- `scripts/test-tool-env-real.py --ws <path>`: the same checks through that binary in a scratch home and checkout copy.

- [ ] **Step 1: failing tests:**
  - `tests/checkrepo.rs`: `a_tree_that_syncs_must_have_its_inputs` (each refusal of task E1 is one finding; none in a tree that
    does not call the command); `the_gate_knows_the_words_of_tool_env` (`tool-env env` in a task is a finding; `tool-env all` is not).
- [ ] **Step 2:** run them. Expected: FAIL. **Step 3: implement.**
- [ ] **Step 4: the real tools.** `test-tool-env-real.py` gains `--ws`. It makes one scratch directory with a home, mise directories of its
  own (`MISE_DATA_DIR`, `MISE_CONFIG_DIR`, `MISE_STATE_DIR`, `MISE_CACHE_DIR`), uv and npm caches and a checkout copy (`config.toml` and
  `environments/`, with `[tool.workstation]` added when the tree has none yet), and sets `WS_REPO`. It installs node, python and uv
  there with the lock file off, then **stops with an error unless `mise which node` answers with a path inside the scratch
  directory**: the server launchers are written beside that node. Then: `ws tool-env all` twice, the second building nothing;
  `wpy -c "import duckdb, polars, textual"`; the TypeScript session as now; `--rebuild` and `--clean`, after which one generation is left. On Linux also: `ws` killed by its handle during a build, `--clean` while npm goes on, and again after it has ended. `ws-ci.yml`'s `rust` job runs it on both systems with the
  binary it built, in a step with its own `MISE_ENV`, `MISE_LOCKFILE=false` and `MISE_LOCKED=0`: at job level they would reach
  `cargo test`. Expected: `PASS: locked installs, …`. The old way of calling the script stays until 3.2c.
- [ ] **Step 5:** whole suite, clippy, format, lint. **Commit** `ws 0.3.2: ws tool-env`; pull request with the line count.
- [ ] **Step 6, after the approved merge and release:** verify the release as in 3.1a. On each host, with the released
  binary and the script of step 4, whose isolation is the point (it downloads node, python and uv again): one cold sync, one repeat,
  one `status`; measure uv's and npm's part and `mise reshim`, which section 15 lists as not known. Before and after, compare the
  hashes of the host's live launchers: they must be equal.
  Report against section 9.2. The pin's merge is a separate approval.

**Rollback of 3.2a:** as 3.1a.

## Stage 3.2b: dependency environments, the switch

### Task E6: the callers

**Files:**
- Delete `tasks/tool-env`, `tasks/python-env`.
- Modify `config.toml` (`python-env`, both systems; the comment at the python pin, which names `tasks/python-env`), `config.linux.toml` (`tool-env`), `config.windows.toml` (`tool-env-win`),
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

  - `tasks/health`: `env_out=$("$(mise -C "$HOME" where github:ArrushC/workstation)/ws" tool-env status 2>&1) || env_rc=$?`. For 1 the row shows the line alone: its fixed advice, another sync, does not help against another tool's file
  - `disk-budget.yml`: `mise exec github:ArrushC/workstation -- ws tool-env all` with `WS_REPO` set to the workspace; the paths lose
    `scripts/tool-env.py`. (Its mise directories are already scratch.)
  - `lint.yml`'s `dependency-environments`: also install `github:ArrushC/workstation`, with the job's token, then
    `test-tool-env-real.py --ws "$(mise where github:ArrushC/workstation)/ws"` (`ws.exe` on Windows). So a weekly bump of a lock is tried
    with the released binary that hosts will use.
  - `README.md` lines 13, 136, 342–348 and 1081: the task is the same on both systems; the raw `python …tool-env.py` lines go; one
    sentence says that the environments are built once more after this update; what an interrupted publication leaves (5.4); what it means when another tool's file holds a launcher's place, and what to do about it (5.5).
- [ ] **Step 4:** `uv lock --check` in `environments/python` (the lock does not change), the lint, both install checks, `ws check-repo .` with
  the pinned release. Expected: PASS; no findings.
- [ ] **Step 5: commit** `The dependency environments are built by ws`; pull request.

### Task E7: host acceptance

- [ ] **Step 1: before,** on each host: `current.json` of both roots, the list and hashes of the launchers and of anything of another tool's at their places (5.5), the generations,
  `tool-env.py status`, free space.
- [ ] **Step 2: the ordinary update,** one host at a time, on the owner's approval. Expected: one build of each environment.
- [ ] **Step 3: after,** check: every launcher names the new generation; `wpy -c "import textual, polars, duckdb"`; each language server's
  `--version`; `ws tool-env status`; the old generations are still there; a second update builds nothing and rewrites no launcher; the
  health row is right.
- [ ] **Step 4: unresolved launcher conflicts, looked for by name:** the output of the update and of a second sync, and `ws tool-env status`, on each host. Where step 1 found another tool's file at one of our places, all three name it, the status is 1 and the health row is not green; where there is none, none of them does. **A host with an unresolved conflict is
  not accepted**, unless the owner accepts that file by name; then the evidence records it as degraded, not as passed.
- [ ] **Step 5: at the owner's choice,** `--clean` on each host, and the one command that removes the inert old virtual environment
  (section 11), given as text with the paths found on that host. Not run by an agent.
- [ ] **Step 6:** add to the evidence; ask for acceptance.

**Rollback of 3.2b:** revert the pull request and update. The old key's generation is republished without a download unless `--clean`
ran; then it is built again.

## Stage 3.2c: dependency environments, the deletion

### Task E8

**Files:** Delete `scripts/tool-env.py`, `scripts/test-tool-env.py`. Modify `provision_environments.rs`, `provision_old.rs`,
`scripts/test-tool-env-real.py` (only `--ws` is left; rename to `scripts/test-environments-real.py`), `check-invariants.sh`,
`ci-scope.sh`, `test-ci-scope.sh`, `scripts/test-python-fonts.ps1` (a comment), the workflows, the documentation, and the repository
memory `project-tool-env-rollout.md`.

- [ ] **Step 1:** each differential case becomes an ordinary one: what the old script did there (arguments, files, exit status) is written out as the
  expected value. `an_old_sync_and_a_new_one_exclude_each_other` becomes a test against a helper that takes `flock` or
  `msvcrt.locking` on the file as the old script did: a host that has not been updated for a while can still have one running.
- [ ] **Step 2:** the pull request lists the 31 old cases with the new name of each. The five about renames are
  `provision_folder.rs`'s; `unchanged_launcher_without_exec_bit_is_rewritten` is `a_launcher_that_lost_its_exec_bit_is_written`; `concurrent_installer_refuses_before_work` is replaced by the two waiting tests (decision 4);
  `windows_launcher_quotes_spaces_and_literal_percent` is `launcher_text_is_the_pythons`, with its text written out;
  `only_a_failed_sync_reports_partial_publication` is `failed_publication_is_published_and_a_rerun_completes_it`.
- [ ] **Step 3:** delete. `rg --hidden -n 'tool-env\.py|tasks/(python|tool)-env' -g '!.git' -g '!docs/superpowers/**' -g '!.claude/memory/**'`. Expected: no output.
- [ ] **Step 4:** workspace tests, lint, both real-tool jobs. Expected: PASS. **Commit** `Delete tool-env.py`; pull request.

**Rollback of 3.2c:** revert this pull request, then 3.2b's.

---

## Stage 3.4: evidence and assessment

### Task A1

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
| 3, problems 1, 3 to 7, 14 | S1, S3, S4 |
| 3, problem 2 | S2 |
| 3, problems 8 to 10, 16, 17 | E2, E3, E4; 9 by E6 |
| 3, problems 11, 12, 18 | L1 |
| 3, problem 13 | S6 (Linux; on Windows it stays, as 6.8 says) |
| 3, problem 15 | S5, S6, S7 |
| 4.2 to 4.4 commands, tasks, gate | S5, S6, E3 to E6 |
| 4.5 no circular dependency | S6 and E6 (`ws-install-check` in clean containers) |
| 4.6 no Python needed | S5, E3, E4 (`no_python.rs`) |
| 5.1 to 5.4, 5.7 | E1 to E5 |
| 5.2 recipe | E1 (`a_way_of_building_has_its_number`), E3 (`the_build_is_the_recipe`) |
| 5.3 the budget | S3 (`lock.rs`), E3 |
| 5.5 launchers | E1 (names, paths), E2 (places, ownership), E3 (containment; a conflict that stops nothing else) |
| 5.6 cleanup, orphans | E3, E4 |
| 6.1 | S1 |
| 6.2, 6.3, 6.6 | S2, S4 |
| 6.4 | S2, S4 |
| 6.5 | S3 (the rule, states, the histories), S4 (the three writes, stops and edits, decisions that come too late, the comparison), S5 (the words), S7 (adoption) |
| 6.7, 6.8 | S5, S6, S7 |
| 7 | L1 |
| 9 | step 6 of S5 and E5; A1 |
| 10 | G1 to G3 and each component's tests |
| 11 | the stage table; rollback notes; S7 (no old merge as a preparation), E7 |
| 12.1 | S5 (`disableAllHooks` is reported, and left) |
| 12.2 | the count at every commit; R1 |
| 12.3 | S3, S4, S5, S7; E7 for launcher conflicts |
| 12.4 | S2 (the private directory), S3 (a rule cannot be printed), S4, S5, S6 (README), S7 |
| 13 | no task: nothing of phases 4 to 6 is built here |
