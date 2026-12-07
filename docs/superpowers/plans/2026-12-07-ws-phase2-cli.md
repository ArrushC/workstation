# ws in Rust, phase 2: the rest of the CLI

**Status: a plan for the owner's review and approval. Nothing in it is implemented, and no
stage starts without the owner's word.**

**Goal.** Remove the remaining first-party Python from the `ws` executable and CLI: every
command `ws` has runs in the Rust program, the forwarding to Python and the old-shell bridge
are deleted, and `ws` no longer needs a Python at run time.

**Sources.** The design (`../specs/2026-12-04-ws-rust-design.md`, phase table in section 14),
the phase 1 assessment (`../specs/2026-12-06-ws-phase1-assessment.md`), the release policy
(`../specs/2026-12-07-ws-release-policy-design.md`), and the repository at `0f9cba4`.

**How to read it.** This is the stage-level plan: what each stage ports, in what order, with
what contracts, tests, releases and approvals. Each stage gets its own task-level plan
(files, test names, steps) written when the owner authorises that stage, as phase 1 did.

## 1. What is left in Python

2,352 lines in `scripts/ws` (`wc -l`), all reached through the binary's forwarding
(`cli::FORWARDED`: actions, backup, bench, complete, debug, health, help, open, resume, runs,
services, `_preview`, and the palette for anything else), or directly by a shell that was
open before stage 9.1.

| Module | Lines | What it does | Uses (in `wslib`) | External tools | State it reads or writes |
|---|---|---|---|---|---|
| `ws.py` | 31 | version check (3.6-parseable), then `cli.main` | cli | | |
| `cli.py` | 169 | dispatch; the hand-off of native commands to the binary; `complete`; `ws open`'s option parser; usage text | catalog, core, palette, workflows, workspace | mise (dotfile targets for completion) | |
| `core.py` | 260 | paths, running processes, atomic writes, colour, `WS_OUT` hand-back, the bridge (`PORTED`, `pointer`, `native`) | | mise | `WS_OUT` file |
| `ui.py` | 116 | fzf picker, yes/no, one-letter menu, editor, pager | core | fzf, less, the editor | |
| `catalog.py` | 258 | `actions.toml` (81 actions) into a model; filters by OS, shell and tools on PATH; mise tasks discovered at run time (the checkout's and the current project's); `help` text | core, workspace | mise | reads `scripts/ws/actions.toml` |
| `palette.py` | 287 | the picker and its preview; `ws actions`; dispatch of a pick (the only place a pick becomes a process); the dotfile-target picker; the docs viewer; the health picker; `_preview` | catalog, cli, core, ui | fzf, bat | temporary preview files |
| `workspace.py` | 673 | `ws open`: project discovery (zoxide, configured roots, registry, linked worktrees), identity and session names, herdr-core and zellij sessions, layout injection (KDL), startup commands, new tabs (WezTerm, Windows Terminal), the picker and its preview | core, ui | git files (no git process), zoxide, hc, zellij, wezterm, wt, mise, fzf | reads `projects.toml`; reads and writes `workspaces.json`; writes `workspaces/<name>.kdl` |
| `history.py` | 87 | the record store for runs and benchmarks: one directory per record, `record.json` | core | git, `tasklist` (Windows) | `<state>/<kind>/<stamp>-<id>/record.json` |
| `runs.py` | 150 | `ws runs`: run a command with its output journalled, list, search, show, rerun | core, history, ui | fzf | run records and their output files |
| `bench.py` | 72 | `ws bench`: hyperfine runs kept with revision and host; list, compare | core, history | hyperfine (through mise) | bench records |
| `resume.py` | 85 | `ws resume`: recent projects, notes, queued jobs, failed runs | cli, core, history, ui, workspace | fzf, git, pueue | `<state>/notes/<session>.txt` |
| `backup.py` | 109 | `ws backup`: restic with host preferences | core, ui | restic | reads `backup.toml` |
| `workflows.py` | 54 | `ws services` (process-compose) and `ws debug` (rr, Linux) | core, workspace | process-compose, rr, mise | `<state>/services/` |

### Dependency graph

```
ws.py -> cli -> palette -> catalog -> workspace -> ui -> core
          |       |  \-> cli (a `ws` action re-enters the dispatcher)
          |       \-> ui, core
          |-> workspace            (open; completion of project names)
          |-> workflows -> workspace, core
          \-> runs, bench, resume, backup   (looked up by name)
runs, bench -> history -> core
resume -> workspace, history, cli (open's parser), ui
```

Three things follow for the order of work:

1. **Completion needs workspace discovery** (`ws open <Tab>` and `ws resume <Tab>` list
   project names) and mise's dotfile targets. Discovery is read-only and self-contained, so
   it is ported with completion, ahead of the rest of `workspace`.
2. **The catalogue needs the current project** (`catalog.project_dir`, for a project's own
   mise tasks), a small part of workspace identity. It comes with the catalogue.
3. **`resume` needs `open` and the record store**, so it follows both.

### Outside `scripts/ws`

Nothing else in the repository imports `wslib` or runs `ws.py`. The shells call `ws complete`
through the pointer. `tasks/health` is bash and stays as it is (phase 5). `scripts/tool-env.py`
is a different Python program with its own phase (3).

## 2. Health, and why phase 2 does not pull phase 5 in

`ws health` has two parts today:

- **the report**: `mise run health`, which is `tasks/health`, a bash script. Phase 5 ports
  it. Phase 2 does not touch it.
- **the picker over the report**: `palette.health` runs the report with `WS_HEALTH_ROWS` set,
  reads the rows the task writes there, matches each failing row to a catalogue action
  (`fixes`), and offers to run it. That is palette code: catalogue, picker, dispatch.

Phase 2 ports the second part with the palette (stage 2.3), calling the same task. `ws health
--report` becomes a pass-through to `mise run health`, like `ws update`. After phase 2,
`ws health` needs bash (for the task) and no Python; the task's own use of Python is one row
that checks `wpy`, which is the dependency environment's concern, not `ws`'s. On Windows the
command keeps printing its one line ("The health report is Linux-only…") until phase 5.

## 3. Rust organisation

New modules in `crates/ws/src`, by the design's layout (5.1); names final at each stage:

| Module | Holds | Stage |
|---|---|---|
| `complete.rs` | candidates for the word being completed | 2.1 |
| `workspace/discover.rs`, `workspace/prefs.rs`, `workspace/project.rs` | `projects.toml`, the registry (read), zoxide, roots, linked worktrees, project identity and session names | 2.1 |
| `palette/catalog.rs` | the action model, `actions.toml`, filters, discovered mise tasks, `help` text | 2.2 |
| `palette/picker.rs`, `palette/preview.rs`, `palette/dispatch.rs`, `palette/docs.rs`, `palette/health.rs` | the picker, `_preview`, running a pick, the docs viewer, the health picker | 2.3 |
| `workspace/open.rs`, `workspace/session.rs`, `workspace/layout.rs`, `workspace/tab.rs` | `ws open`: resolve, hc and zellij sessions, KDL injection, tabs, registry (write) | 2.4 |
| `records.rs` | the record store | 2.5 |
| `workflows/runs.rs`, `workflows/bench.rs` | `ws runs`, `ws bench` | 2.5 |
| `workflows/resume.rs`, `workflows/backup.rs`, `workflows/services.rs`, `workflows/debug.rs` | the remaining commands | 2.6 |

Reused from phase 1, as they are or extended:

- `core::paths` (home, checkout, state and config directories: the same rules as
  `core.py`), `core::fs` (atomic and private writes), `core::process` (mise argv, `which`,
  `shell_join`, exit-status mapping, handing the terminal to a child), `core::term`
  (colour, interactive), `core::time`.
- `ui.rs`: the fzf picker, confirm, the one-letter menu and the editor already exist for
  reconcile. The pager is added.
- `dotfiles::store::python_json` writes JSON as Python's `json.dumps` does; it is
  generalised to take the indent (the registry uses 1, records use 2) and moved to `core`.
- `commands.rs`: the pass-through pattern, for `health --report`.
- `cli.rs`: `NATIVE` grows and `FORWARDED` shrinks one stage at a time; the binary keeps
  telling the Python which commands are its own.
- The Windows child supervision in `core::process` stays for as long as anything is
  forwarded, and afterwards for the children `ws` still starts and waits on.

Dependencies: none new is expected. Argument parsing stays hand-written, as in phase 1
(`clap` is `wsdev`'s, not the shipped program's). Two small needs are met without a crate
and recorded as decisions in section 12: a random suffix for record ids, and the host name.
A dependency that turns out to be justified is proposed at the stage that needs it.

## 4. Contracts that must hold

**Command line.** Every command, subcommand and option the Python accepts is accepted with
the same meaning; the same stdout for the same inputs wherever output is data (`--json`,
`--list`, `complete`, `actions`, `help`); the same exit statuses, including 2 for misuse, 127
for a missing pointer or tool where that is today's answer, and a child's own status passed
on. Where an exact message is part of a workflow (the hand-back lines, "cancelled: nothing
ran", the confirmation of a `change` action), it is kept word for word. Deliberate
differences are listed and approved at the stage, as design 5.4 was.

**The shell hand-back.** `WS_OUT` lines `cd<TAB>path` and `insert<TAB>command`, written only
when the variable is set, with the fallbacks printed otherwise. `WS_SHELL` decides whether an
`insert` action can be put on the prompt. The four wrappers do not change in phase 2.

**The palette's safety rules.** The picker returns an action id and nothing else; the argv
comes from the catalogue or from mise's task list; a `change` action prints its command and
asks; Esc and Ctrl-C change nothing; a shell function is inserted on the prompt, never run.

**Environment.** `WS_REPO`, `WS_STATE_DIR`, `WS_CONFIG_DIR`, `WS_OUT`, `WS_SHELL`,
`WS_NONINTERACTIVE`, `WS_COLOR`, `NO_COLOR`, `WS_MUX`, `WS_NO_EXEC`, `HC_TERMINAL_ID`,
`ZELLIJ`, `ZELLIJ_SESSION_NAME`, `ZELLIJ_CONFIG_DIR`, `WEZTERM_PANE`, `WT_SESSION`,
`PROJECT_ROOT`, `PC_PORT_NUM`, `EDITOR`, `VISUAL`, `SHELL`, `RESTIC_REPOSITORY`,
`RESTIC_REPOSITORY_FILE`, `WS_HEALTH_ROWS`: read as today.

**Persistent state. No format changes and no migration code.**

| State | Format | Compatibility needed |
|---|---|---|
| `actions.toml` | TOML, in the checkout at `scripts/ws/actions.toml` | the file does not move in phase 2: the released gate reads it there (section 6) |
| `projects.toml`, `backup.toml` | TOML, per host, written by people | every key read as today; an unreadable file is reported and ignored, as today |
| `workspaces.json` | JSON, `indent=1`, written atomically | byte for byte as Python writes it, while both can write it (stage 2.4 until the Python `open` is gone) |
| `workspaces/<name>.kdl` | generated zellij layout | same content for the same inputs |
| `<state>/<kind>/<stamp>-<id>/record.json` and a run's output files | JSON, `indent=2`, mode 0600 in a 0700 directory | records written by either are read by the other; `id` equals the directory name; `host` equals what Python's `platform.node()` wrote, so "is it still running" keeps working across the change |
| `<state>/notes/<session>.txt`, `<state>/services/` | text; process-compose's own files | paths and names unchanged |

**Platforms.** Linux (EL8, EL9, WSL) and Windows 11, as phase 1. Differences that exist
today and are kept: `ws open` holds a session on Linux (herdr-core, or zellij where
configured) and changes directory or opens a tab on Windows; the health report and `ws debug`
are Linux-only and say so; "is this run still alive" asks `tasklist` on Windows and signal 0
elsewhere; the editor and pager defaults; path separators in what is printed.

**Python 3.6.** `ws.py` stays parseable by EL8's `python3` until it is deleted (lint holds
it).

## 5. How a command moves: four steps, the same every time

The pinned binary and the tree's Python must agree at every commit on `main`, and a host can
be at any commit with the binary that commit pins. Phase 1's stage 9.2 removed the Python's
fallback copies, so the order matters more than it did:

1. **Implement** the command in Rust beside the Python, which is left exactly as it is.
   The binary lists the command as its own (`NATIVE`); a newer binary therefore runs it
   natively and an older one still forwards it to a Python that still has it. This pull
   request changes `crates/ws/src`, so it carries a version bump. *Owner approves the merge.*
2. **Release** follows from the merge (immutable, attested), and the **pin** pull request is
   presented. *Owner approves the pin.* From here every host that updates runs the command
   natively.
3. **Deploy and verify** on the three hosts, representative checks only.
4. **Delete** the command's Python, add it to `core.PORTED` (so a shell still running
   `ws.py` sends it to the pointer), and delete the differential tests that compared the two.
   This changes `scripts/ws` and `crates/ws/tests` only: under the refined release policy it
   needs no version and publishes nothing. *Owner approves the merge.*

Step 4 must not come before step 2: a tree without the Python for a command, pinned to a
binary that still forwards it, is refused by that binary's own gate (its forwarding-target
contract), which is the protection working as intended.

One lint rule changes in the preparation stage to allow step 1: today `check_ws` requires
`core.PORTED` to equal `cli.rs`'s `NATIVE`. It becomes: `PORTED` is a subset of `NATIVE`, and
every `NATIVE` command not in `PORTED` still has its Python (so nothing is ever in neither).

## 6. Compatibility-sensitive points and their release order

| Point | Why it is sensitive | Order |
|---|---|---|
| A command becoming native | an older pinned binary forwards it | section 5: Rust first, pin, then delete |
| `scripts/ws/actions.toml` | the released gate reads the action catalogue at that path to check every `ws` command it names | it stays where it is for the whole of phase 2. Moving it is a separate decision, with a release that knows the new path first |
| `cli.py`'s `SUBCOMMANDS`, `"_preview"`, `BINARY_NATIVE` | the gate of any binary that still forwards requires them | they stay until the pinned binary forwards nothing; the final binary's gate skips the contract when `FORWARDED` is empty (already so in the code) |
| `PORTED` and the bridge | shells opened before stage 9.1 run `ws.py` | kept and extended at each step 4; removed last (stage 2.8) |
| The hooks, config tables, `[env]`, `[settings]` | compared exactly by the gate | not touched by phase 2 |
| The four shell wrappers and completion functions | they call `ws complete` and read `WS_OUT` | not touched by phase 2 |
| The end of forwarding | `forward.rs` and the Python lookup go | the binary that forwards nothing is released and pinned before `scripts/ws/wslib` is deleted |

## 7. Stages

Each stage is independently reviewable, leaves `main` working, and ends at an owner
decision. "Release" means the established sequence: version bump in the pull request,
immutable attested release on merge, pin pull request, owner's merge, deployment check.

### 2.0 Preparation (repository only, no release)

- The differential harness in `crates/ws/tests`: for a command and a scratch home, run the
  Python (through `ws.py`) and the Rust binary on the same inputs and compare stdout, stderr,
  exit status and the state left behind. Phase 1's harness was deleted with what it compared;
  this is the same idea, written for the phase 2 commands.
- Characterisation of today's behaviour, as tests against the Python, for the first commands
  to move (completion, help, actions): the cases the Rust must then satisfy.
- The lint rule of section 5 (`PORTED` a subset of `NATIVE`).
- The benchmark script and its inputs committed, so each stage measures the same way.
- **This stage is the real test-only change the release policy is waiting for.** It adds
  independent integration tests under `crates/ws/tests` and nothing under `src`. It is to
  show: CI runs the suites, `version-rule` passes with the version unchanged, no release
  run publishes, and `wsdev release-state` answers `duplicate`.

Acceptance: the harness runs in `ws-ci` on Linux and Windows; the outstanding verification
is recorded.

### 2.1 Completion (release)

- `ws complete <words…>`: subcommands; project names after `open` and `resume`; the option
  lists; dotfile targets after `edit` and `diff` (one `mise dot status --json`); the
  per-command word lists for `runs`, `bench`, `backup`, `debug`, `services`, `resume`,
  `health`.
- With it, read-only: `projects.toml`, the registry, zoxide, the configured roots, linked
  worktrees, project identity (section 1, point 1).
- Contract: the same candidates, one per line, in the same order, for every input in the
  characterisation set; exit 0; nothing on stderr; an unreadable `projects.toml` or a missing
  zoxide gives fewer candidates, never an error.
- Tests: unit tests of discovery on scratch trees; the differential set; the wrappers'
  completion tests (zsh, bash, Nushell, PowerShell) through the binary; Tab on a pty.
- Measure: `ws complete op`, `ws complete reconcile --`, `ws complete open ""` with a
  realistic number of projects, on the three hosts.
- Then step 4: delete `cli.complete`; `complete` joins `PORTED`.

### 2.2 Catalogue, help, actions (release)

- The action model and `actions.toml`; the OS, shell and tool filters; mise tasks discovered
  from the checkout and from the current project; `ws help` (the cheatsheet per shell);
  `ws actions [--json] [words]`.
- Contract: `ws help` byte for byte for each of the four shells on each OS; `ws actions
  --json` the same document; the same filtering when a tool is missing from PATH; a
  malformed `actions.toml` fails with a message naming the entry, as today.
- Tests: the catalogue tests that exist in Python (8, by name) as Rust tests; the
  differential set on Linux and Windows; the gate's own reading of the catalogue is
  unaffected (it reads the file, not this code).
- Measure: `ws help`, `ws actions --json`.
- Then step 4: delete the `help` and `actions` branches. `catalog.py` itself stays until the
  palette has moved, because the Python palette still imports it.

### 2.3 Palette, dispatch, previews, the health picker (release)

- `ws [words]`: the picker over the catalogue with its preview; `_preview`; dispatch of the
  pick by kind (`run`, `task`, `ws`, `insert`, `cd`, `edit`, `doc`, `text`); the confirmation
  of a `change` action; the dotfile-target picker; the docs viewer; `ws health` and
  `ws health --report` (section 2).
- A `ws` action whose command is still forwarded (open, runs, …) is run by starting the
  binary itself, which forwards it: no special case.
- Contract: section 4's safety rules, each with a test; without a terminal or without fzf
  the same non-interactive answers as today; exit statuses of what was run.
- Tests: dispatch tests by name from the Python (8) and the picker tests on a pty with the
  real fzf (asks before a change, runs on yes, Esc runs nothing); a test for each action
  kind; every catalogue action that names a `ws` command reaches that command; the health
  picker against a stand-in report.
- Measure: `ws <words>` to the picker being drawn (start-up to first paint), `_preview`
  latency (fzf calls it on every cursor move).
- Then step 4: delete `palette.py` and `catalog.py`; the palette words, `health`, `actions`,
  `help` and `_preview` are native.

### 2.4 `ws open` (release)

- Resolve a project; sessions under herdr-core and zellij; layout injection; startup
  commands from `projects.toml` and `--run` only; the registry (write); `--cd`, `--tab`,
  `--list`, `--names`, `--prefs`, `--preview`; the picker.
- Contract: the same session name for the same path (the sha256 suffix); the same argv to
  `hc`, `zellij`, `wezterm` and `wt` for the same inputs; the registry byte for byte;
  `WS_NO_EXEC` and `WS_MUX` as today; nothing typed into a shell that the user did not
  configure.
- Tests: the workspace tests from Python (16, by name) as Rust tests with stand-in `hc`,
  `zellij`, `wezterm`, `wt`; herdr-core with a scratch core (`HC_SESSION` and scratch XDG
  directories, never the real one); the picker on a pty; `--cd` through each wrapper;
  Windows: directory change and tab argv.
- A limit to state plainly at the stage: zellij is not installed on any host, so its path is
  held by stand-in tests only, as it is today.
- Measure: `ws open --list`, `ws open --cd <project>`, the picker's first paint.
- Then step 4: delete the `open` branch and `workspace.py` (after 2.6 if `resume` or
  `workflows` still import it; otherwise here).

### 2.5 The record store, `runs`, `bench` (release)

- `records`: create (0700 directory, time-ordered name, random suffix), save, list, find by
  id, unique prefix or `latest`, context (cwd, host, platform, revision, branch, dirty),
  "still running".
- `ws runs start|list|search|show|rerun`; `ws bench run|list|compare`.
- Contract: records readable both ways while both implementations exist; a run's exit status
  and output recorded as today; `rerun` uses the recorded argv, never rebuilt shell text; an
  id that could leave the store is refused; `compare` refuses mismatched host, directory or
  command without `--allow-mismatch`.
- Tests: the journal tests from Python (4) and the bench and backup cases; records written by
  Python read by Rust and the reverse; a run interrupted; a run on another host shown as not
  running; Windows `tasklist` path.
- Measure: `ws runs list`, `ws runs start -- true` (the overhead added to a command).

### 2.6 `resume`, `backup`, `services`, `debug` (release)

- `ws resume` (list, json, note, cd, tab, the picker); `ws backup config|init|run|snapshots|
  ls|restore|check|verify`; `ws services up|down|list|attach|process|graph`; `ws debug
  check|record|replay`.
- Contract: the same argv to restic, process-compose and rr; restore only into a new or
  empty directory; help for these never runs a tool, opens an editor or writes state (a test
  that exists today).
- Tests: the Python cases by name; stand-ins for restic, process-compose, rr and pueue;
  never a real repository, service or trace.
- After the pin: step 4 for 2.5 and 2.6 together deletes `runs.py`, `bench.py`,
  `history.py`, `resume.py`, `backup.py`, `workflows.py`, `workspace.py`, `ui.py`.

### 2.7 The binary that forwards nothing (release)

- `FORWARDED` is empty; `forward.rs`, the Python lookup (`WS_PYTHON`, `mise which python3`)
  and the hand-off variables (`WS_SELF`, `WS_NATIVE`, `WS_DISPATCH_DEPTH`) are removed from
  the program; an unknown command is the palette's search words, as today.
- The gate: its forwarding-target contract has nothing to check for this binary. Its other
  contracts are unchanged.
- Release, pin, deploy. Until the next stage the Python is still in the tree and is reached
  only by shells running `ws.py` themselves.

### 2.8 Removing the Python (repository only), in two steps

**2.8a: `ws.py` becomes a notice.** `scripts/ws/wslib` and the Python tests of it are
deleted. `ws.py` is reduced to a few lines, still parseable by Python 3.6, with no imports
from the package: it prints one line to stderr, "this shell's ws is from before an update:
open a new shell (or `exec $SHELL`) to get the current one", and then runs this host's
pointer with the same arguments and returns its status, so a stale shell keeps working while
it says so. `PORTED`, the bridge tests and `tests/old_wrappers/` reduce to that one
behaviour. Lint's rules about the Python (the 3.6 parse, every `.py` compiles) reduce to
this file.

**2.8b: `ws.py` is deleted**, with `tests/old_wrappers/`, after an interval the owner
chooses (section 12). A shell still open from before stage 9.1 then gets Python's "can't
open file" and exit 2. That is the only user-visible break in phase 2, it affects only
shells older than the deployment of stage 9.1 (2026-12-06), and 2.8a will have told them.

With 2.8b: `scripts/ws` holds `actions.toml` only; `scripts/test-ws.sh`, `ws-suites.sh` and
the CI steps that run the Python suite go or shrink to what remains (section 8); README,
`CLAUDE.md` and the design's phase table are updated.

## 8. Tests

**Differential, before any deletion.** Stage 2.0's harness, extended at each stage with that
stage's commands: same scratch home, same stand-in tools, Python and Rust side by side;
stdout, stderr, exit status and resulting state compared, with what legitimately differs
(temporary paths, times) normalised and each normalisation listed. A command's Python is
deleted only when its differential set passes on Linux and Windows CI and the stage's pin is
merged. The differential tests are deleted with the Python they compared, and each guarantee
they held is mapped to a Rust test first, as stage 9.2 did (a table per stage).

**The Python tests that exist today** (99, in `scripts/ws/tests`): each is either a test of
Python code that is being deleted, in which case its guarantee moves to a Rust test of the
same name; or a test of something that stays (the shell wrappers, the hook tasks, the
real-mise end-to-end run, the pickers on a pty), in which case it is kept and run through
the binary as now.

**Real shells and terminals.** Kept as real-tool tests: zsh and bash wrappers and completion;
Nushell (`test-config-nu.sh`, the pinned nu); PowerShell (the profile's function and
completer); fzf on a pty for the palette, reconcile and open pickers; real mise in a scratch
configuration. `ws-ci` runs them through the built binary with nothing skipped
(`scripts/ws-suites.sh`); the `pinned-binary` jobs install the pinned release cold on
AlmaLinux 8, AlmaLinux 9 and Windows.

**The harness for those tests** is Python's `unittest` today, and it drives a pty with
Python's `pty` module (one Rust test does the same). That is a test tool in CI, not a
runtime need of `ws`. This plan keeps it through phase 2 and does not rewrite working tests
for their own sake; whether to move it is a question for the owner (section 12).

**Cross-platform.** Every stage's Rust tests run on Linux and Windows in `ws-ci`. Windows
specifics get their own tests at the stage that has them (tabs, `tasklist`, the Linux-only
messages). Host verification after each pin is representative, not the whole suite.

**Failure and state.** Per stage: a missing or failing external tool; an unreadable or
malformed preference or catalogue file; a state file written by the other implementation; a
state file that is damaged; two processes writing the registry or records at once; a
picker cancelled; Ctrl-C while a child runs; no terminal. The rule from phase 1 holds:
nothing a person wrote is overwritten unseen, writes are atomic, private things stay
private (0700 and 0600), and a file `ws` cannot use is reported, not replaced.

## 9. Performance

Measured at every stage for the commands it moved, with the phase 1 method: hyperfine, 5
warm-ups, 40 runs (30 on Windows), no intermediate shell, output discarded, the same home,
state, tools and mise for both sides, outputs compared first. Two "before" figures are
taken, because they answer different questions: the command as it runs today (the binary
forwarding to Python) and the Python started directly. On Windows, where the phase 1
assessment could not compare with the old shell path, the comparison that matters now is
exact: today's forwarding against native, same host, same shell.

Reported per command: mean, spread, the ratio, and the share that is other processes (mise,
fzf, git, the tool being wrapped). Predictions are labelled as predictions. No optimisation
beyond the port is made: where a native command still starts mise, that is recorded as
where the time goes, not changed.

## 10. Recovery

- Every stage is revertible by reverting its pin: the previous binary forwards the command
  and the tree at that commit still has its Python (that is what step 4's ordering
  guarantees until the deletion).
- After a deletion (step 4), going back means reverting the deletion and the pin together;
  the gate refuses the half-way state, so it cannot be deployed by accident.
- A host whose pointer is missing or older than the pin gets today's messages and exit
  statuses (127; 1 with "run mise -C ~ run update"), and `ws update` keeps working.
- State needs no recovery step: no format changes, and both implementations read what the
  other wrote for as long as both exist.

## 11. Acceptance and approval

For every stage the owner receives: the pull request with all checks green; the list of
deliberate differences, if any; the differential and regression results; the measurements;
the independent review and what was done about it; what was verified on a host, in
isolation and in CI, kept apart; what remains unverified.

Owner decisions, in order, for each stage that releases: authorise the stage; merge the
implementation; merge the pin; accept the deployment; merge the deletion. For 2.0 and 2.8:
authorise; merge. Nothing is merged, released into the pin or deleted without the owner's
word, and no stage starts on the strength of the one before it.

Phase 2 is complete when: `cli::FORWARDED` is empty in the pinned binary; `scripts/ws` holds
no Python but, until 2.8b, the notice; no `ws` command starts a Python; the three hosts run
that binary; and the assessment for phase 2 is accepted.

## 12. Decisions for the owner

1. **The order.** As asked, with three dependency-driven adjustments: read-only workspace
   discovery moves up into the completion stage; the record store and `runs`/`bench` come
   before `resume`, which needs both; and the palette (2.3) comes before `open` (2.4) as
   listed. Approve, or reorder.
2. **`--help` text of the option-parsing commands** (`open`, `runs`, `bench`, `resume`,
   `backup`, `services`, `debug`). The Python's is generated by `argparse`. Proposed: the
   same options, descriptions, exit statuses (0 for help, 2 for misuse) and the first usage
   line, written by hand, without reproducing argparse's line wrapping byte for byte.
   `argparse` also accepts unambiguous abbreviations of long options (`--li` for `--list`);
   proposed: keep that, since it is behaviour someone may rely on. The alternative for both
   is byte-identical output, at a real cost in code.
3. **`actions.toml` stays at `scripts/ws/actions.toml`** through phase 2 (section 6), leaving
   a `scripts/ws` directory with one data file in it. Moving it is cheap later and needs a
   release first.
4. **The interval between 2.8a and 2.8b**: how long a stale shell is told to reload before
   `ws.py` goes. Proposed: until every host has been updated past 2.8a and at least two
   weeks have passed; or never delete the notice, at the cost of one small Python file that
   only stale shells reach.
5. **The test harness stays Python through phase 2** (section 8), as a CI tool. The
   alternative, porting the wrapper and pty tests to Rust, needs a pty in Rust tests (a
   dev-dependency or raw calls) and is better weighed with phase 6.
6. **No new dependencies**, with two things done by hand: the record id's random suffix from
   the standard library's randomly seeded hasher (uniqueness, not secrecy; the name is
   already time-ordered), and the host name from the system call on Unix and the
   environment on Windows, held equal to what Python recorded by a differential test.
7. **Version numbers**: continue 0.1.x through phase 2, one release per stage 2.1 to 2.7
   (seven), or mark the end of forwarding (2.7) as 0.2.0.

## 13. Risks

| Risk | Answer |
|---|---|
| The palette and `open` are interactive and hard to compare mechanically | pty tests with the real fzf for the paths people use; the argv and state of every outcome compared without a terminal |
| Session handling differs between herdr-core versions; zellij is absent | herdr-core on a scratch core at the pinned version; zellij by stand-in only, said plainly |
| Two writers of one state file during a stage | byte-compatible writes and atomic replacement; the store tests of phase 1 as the pattern; the window is one stage long |
| TOML read by a different parser (`tomllib` then, the `toml` crate now) | the differential set includes the real `actions.toml` and preference files with every construct they use; a file one accepts and the other refuses is a finding |
| A stage's Rust is released and found wrong after the pin | revert the pin (section 10); the Python is still there until step 4 |
| The work is larger than phase 1 suggests: about 2,300 lines of Python, and phase 1's ratio was three and a half lines of Rust for one of Python | stages are sized so that each is reviewable alone; the plan does not promise a line count |
| More releases | seven, each with a real change to the program; test-only work no longer adds any |

## 14. Not in phase 2

Health checks themselves (phase 5). `tool-env.py`, the Claude settings merge and the tool
inventory (phase 3). Bootstrap and update (phase 4). Performance work beyond the port: the
measurements say the remaining time is in starting mise and, on Windows, in starting
processes, and neither is addressed here. No change to the shell wrappers, the hooks, the
gate's contracts or the release process.
