# ws in Rust, phase 2: the rest of the CLI

**Status: approved by the owner on 2026-12-07** as the overall architecture and sequence,
with the seven decisions of section 12 settled and six refinements written in (transitional
dispatch, what enforces compatibility, differential method, state and concurrency, the
final removal, stage sizing). **Stage 2.0 alone is authorised.** No other stage starts
without the owner's word.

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

Step 4 must not come before step 2. What holds that order is stated exactly in section 6a:
the gate holds part of it, and the rest is held by the deployed pin, a dependency audit and
tests that run the commands.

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

### 6a. What enforces compatibility, and what does not

The gate (`ws check-repo`, the pinned binary's, on every pull request) is not weakened and
is not asked to do more than it does. For the Python it forwards to, it checks that
`ws.py`, `cli.py` and `core.py` exist and are not empty, that `cli.py`'s `SUBCOMMANDS`
names every command that binary forwards, that `"_preview"` appears, and that the text
`BINARY_NATIVE` appears. That is a check of files, declarations and markers. **It does not
show that the Python behind a declared command still works**: a tree that keeps the name in
`SUBCOMMANDS` and deletes the module passes the gate and fails at run time.

So a deletion (step 4) is justified by all of these, each recorded in the stage's evidence,
and never by a passing `check-repo` alone:

| What must be true | What shows it |
|---|---|
| The binary every host runs has the command natively | the pin merged on `main` is the release that made it native, and the deployment check on the three hosts shows that version active |
| Nothing that remains in Python imports or calls what is deleted | the dependency audit (the AST test of stage 9.2, extended to the modules of this stage), plus a search of the shell-level tests and fixtures, which stage 9.2 showed the AST audit does not see |
| Every route into the deleted code is redirected or refused, by name | the transitional dispatch tests of section 6b, for each route |
| The commands still work, through the pinned release, on a tree without the Python | the Python suite, the Nushell checks and the Rust suite through the released binary, nothing skipped; then the host check |
| No guarantee is lost with the differential tests | the table mapping each deleted test to the Rust test that holds its guarantee |

**Rollback restores a pair, not a pin.** The repository's Python and the pinned binary must
be a combination that worked on `main` before:

- *Before a stage's deletion* (after steps 1 to 3): reverting the pin pull request is
  enough. The previous binary forwards the command and the tree still has its Python.
- *After a stage's deletion* (step 4): reverting the pin alone leaves an older binary
  forwarding a command to Python that is no longer there. The rollback is to revert the
  deletion first (restoring the Python and its tests), confirm with the older release's gate
  **and** the suites through that older release, and only then revert the pin. Each stage's
  evidence names the two commits to revert and the order, and that sequence is rehearsed in
  a scratch clone before the deletion is merged.
- Rolling back never rewrites a release: an older, already published version is pinned
  again; nothing is republished.

### 6b. Dispatch while both exist

Today's Python dispatcher (`cli._main`) decides in this order: `_preview` (before anything
else), then `-h`/`--help` (prints the usage text), then whether the first word is one of
`SUBCOMMANDS`; a first word that is not, or no word at all, is the palette. Only after that
does it hand a ported command to the binary. So when the palette's Python is deleted,
adding names to `PORTED` is not enough: four routes do not pass through a command name.

**Routes.** Before any route that is not a command name is ported (so before stage 2.3's
deletion, as a repository-only change to `cli.py` with its own tests and its own review;
as built, the owner authorised the restructuring and the deletion as one repository-only
pull request, reviewed together, 2026-12-10),
the dispatcher is restructured to name the route of an invocation first, before it does
anything else, and to make every later decision on the route. Stage 2.0 does not touch the
dispatcher. The routes:

| Invocation | Route |
|---|---|
| `ws` (no arguments) | `palette` |
| `ws <words>` where the first word is not a subcommand | `palette` |
| `ws _preview …` | `_preview` |
| `ws -h`, `ws --help` | `usage` |
| `ws <subcommand> …` | that subcommand |

`SUBCOMMANDS` stays complete in `cli.py` until `ws.py` is deleted, and phase 2 adds no
subcommand name, so a command is never taken for search words by either implementation,
old or new. (A binary also treats an unknown first word as search words; with a fixed set of
names, the two always agree on which words are commands.)

**Who serves a route.** Two lists, one rule, the same for commands and for the three routes
that are not commands:

- the binary tells the Python what it serves itself (`WS_NATIVE`, today command names; from
  the stage that makes them native it also names `_preview`, `palette` and `usage`);
- `core.PORTED` lists what the Python no longer has (today commands; extended with the same
  three names at their step 4).

| Python was started by | Route is in that binary's list | Route is in `PORTED` | What happens |
|---|---|---|---|
| a binary | yes | either | handed back to that binary (one hop; it does not forward what it lists) |
| a binary | no | no | the Python serves it, as now |
| a binary | no | yes | refused: exit 127, "… is the ws program's now, and the one that started this is too old to have it: `mise -C ~ run update` brings it up to date". The Python does not have it, and the binary that asked does not either |
| no binary (a shell running `ws.py` itself) | n/a | yes | handed to this host's pointer; with no pointer, 127 with the same update command |
| no binary | n/a | no | the Python serves it |

The third row is the distinction the owner asked to keep: **a command native in the calling
binary** goes back to it; **a command only a newer pointer has** is not quietly sent to that
pointer on the calling binary's behalf. The calling binary is the one the wrapper, a hook or
a person chose; it is told it is too old.

**No recursion, by construction and by a bound.** A binary never forwards a route it lists,
so a hand-back ends there. A hand-off to the pointer from a shell running `ws.py` reaches a
binary that either lists the route (ends) or does not and forwards it back with itself as
the caller (row three: refused). `WS_DISPATCH_DEPTH` still stops anything else at eight
hand-offs with exit 70, and its test stays.

**Stage 2.3 in particular** (palette, `_preview`, `usage`; `help` and `actions` moved at
2.2). After its step 4 the tree has no `palette.py` or `catalog.py`:

| Case | From a current shell (wrapper starts the pointer) | From a shell that runs `ws.py` itself |
|---|---|---|
| `ws` with no arguments | the binary's palette | route `palette` is in `PORTED`: the pointer, which draws the palette |
| `ws <search words>` | the binary's palette with those words | the same, the words passed on unchanged |
| `ws _preview <dir> <id>` | the binary (fzf was started by the binary and calls it by its own path) | the pointer; in practice only a picker started before the update asks, and it gets the new binary's preview of the same files |
| `ws --help`, `ws -h` | the binary prints the usage text | route `usage` in `PORTED`: the pointer |
| a palette pick whose action is a `ws` command still in Python (`open`, `runs`, …) | the binary runs that command through its own dispatch, which forwards it to the Python with itself as the caller; one forward, no palette code involved | the same, after the hand-off to the pointer |
| preview callbacks of a Python picker (`open --preview`, `runs show`) | `core.self_argv` names the calling binary, which forwards `open` or `runs` to the Python again | the same |
| the shell hand-back | `WS_OUT` and `WS_SHELL` are inherited through every hop; the native palette writes `insert` and `cd` lines itself, and a forwarded command writes its own | the same; the old wrapper reads the same file |
| an older binary at the pointer after the tree has moved on | its own safeguard first (below); if it forwards a deleted route, row three: 127 | the pointer is that older binary: the same |

Each cell is a test at stage 2.3, with the old-wrapper fixtures for the right-hand column,
and one test that no route reaches an import of a deleted module (every route is run with
the deleted modules absent and must end in a hand-off, a refusal or the Python that
remains).

**The outdated-binary safeguard, extended.** Since phase 1 a binary older than the
checkout's pin refuses the commands that judge the checkout ("ws X is older than this
checkout's pin Y: run mise -C ~ run update", exit 1), and `update`, `--version`,
`check-repo` and `activate` are never refused, so recovery is always available. As commands
become native the same rule is applied to each on its merits, decided and tested at its
stage:

| Command | Refused when the binary is older than the pin? | Why |
|---|---|---|
| `update`, `--version`, `check-repo`, `activate` | never | recovery and identity |
| `complete` | no; it answers from what it has, quietly | a completion must never print an error into a prompt; it changes nothing |
| `help`, `actions`, the palette, `_preview`, `health` | yes | they interpret the checkout's `actions.toml`, which a newer tree may write in a way an older binary misreads; the palette can run what it reads |
| `open`, `resume` | yes | they write the registry and start sessions |
| `runs`, `bench`, `backup`, `services`, `debug` | yes | they write state or act on the host |

## 7. Stages

If a stage proves too large to review safely (2.3, 2.4 and 2.6 are the candidates), it is
split into smaller stages with their own releases, proposed to the owner before the work
is accumulated into one pull request. The number of releases is therefore not fixed: one
per stage that changes the program, plus any correction a compatibility-sensitive defect
genuinely needs.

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
- The lint rule of section 5 (`PORTED` a subset of `NATIVE`, and nothing in neither).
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
- **Execution refuses what listing tolerates (the owner's requirement, 2026-12-08, from
  stage 2.2's review).** The catalogue model of stage 2.2 keeps an action with a reported
  fault so that `ws help` and `ws actions` list it as the Python does; a problem line, or
  the absence of one, says nothing about whether an action may be run. The native
  execution path therefore validates the action it is about to run, itself, and refuses
  before any side effect (no process started, nothing written, nothing put on the
  prompt, no directory changed), with a message naming the action and the reason:
  - an id that is not unique among the curated actions and the discovered tasks together
    (a duplicate curated id; a discovered `task:` or `project:` id that collides with a
    curated one or with another discovered one);
  - no runner, or more than one;
  - a kind that is not one of `read`, `change`, `open`, `info` (the kind decides whether
    the person is asked first);
  - an execution-relevant field it cannot use as given: `pick` without `run`, an empty
    argv, a `cwd` that is not a directory, a placeholder left unfilled, a `doc` or `edit`
    target outside what the action names;
  - a discovered task whose name was not text in mise's output (stage 2.2 shows such a
    name converted, for display only);
  - anything whose `requires` was satisfied only by the listing's approximate check: the
    program is started by the operating system or not at all, never on that check's word.
  Each refusal is a test, with the stand-in for the runner showing it was never started.
  The picker may still show such an action, marked as not runnable. This is added to the
  action model at stage 2.3; stage 2.2's listing behaviour is not changed by it.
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

*As built (0.1.14, 2026-12-09; evidence, "Stage 2.3"):* the usage route moved with the
rest, so the binary forwards only named subcommands. Rows are numbered and a picker's
answer is a verified row of that call, not an id. Previews are files named by row number;
`_preview` reads one plain file of the directory it is given. Who asks before a `change`
is one rule over runner and kind, and a `change` through a `ws` command that does not ask
for itself is asked about (the Python did not ask). A curated id may not begin `task:` or
`project:`. The gate reads `core.PORTED` from this release: a tree whose Python has given
up a command the checking binary forwards, or hands over a route it lacks, is refused.
The Python dispatcher's restructuring around routes (section 6b) is still to do, before
step 4, as written there.

*Step 4, as built (2026-12-10, repository only; evidence, "Stage 2.3 cleanup"):* done
together with the restructuring, in one change, after the owner accepted 0.1.14 on the
three hosts. `cli.route` names the route first; `PORTED` has `health`, `palette`,
`_preview` and `usage`; `palette.py`, `catalog.py`, the `health` branch and the usage text
are deleted, with four helpers only they used. The 87 cases are recorded cases against the
Python's 156 snapshots. Each cell of section 6b's table is a test (`test_commands.py`
in-process, `test_wrappers.py` through the old wrapper fixtures).

### 2.4 `ws open` (release)

*Decided by the owner, 2026-12-10, before any of it was written.* The stage is three
changes, each presented for a merge decision of its own:

| | What | Release | Rolled back by |
|---|---|---|---|
| 2.4a | The read-only workspace model (identity, sessions, ordering, argument resolution, on the discovery of stage 2.1) and native `open --list`, `--names`, `--preview <project>` | 0.1.15 | reverting the pin: the Python is untouched |
| 2.4b | The rest of `open`: the registry write, herdr-core and zellij sessions, layouts, the directory and tab fallback, the picker, `--prefs`; `open` becomes native | 0.1.16 | reverting the pin: the Python still has `open` |
| 2.4c | Repository only, after 0.1.16 is deployed and accepted: the Python's `open` branch removed, `resume`'s two calls into it sent through the binary, `workspace.py` cut down to what `resume` and `workflows` use | none | reverting it first, then the pin |

**The exception approved for 2.4a.** Until now a command was the binary's or the Python's,
never both (section 6b). For 2.4a alone the binary answers three *forms* of a command
that is still the Python's:

- `open` stays in `FORWARDED`. It is not added to `NATIVE`, to what the binary tells the
  Python it serves (`WS_NATIVE`), or to `core.PORTED`. So the Python never hands `open`
  back, whatever form it is: no loop is possible, and a shell that runs `ws.py` itself is
  served by the Python as before. The gate and the recovery paths are as they were.
- The binary reads the command line with a parser of its own (`workspace::args`), in the
  Python's order of precedence (`--prefs`, then `--preview`, then `--list` or `--names`,
  then opening), and answers only a preview of a named project, the names, or the list.
  It is not a search for three flags: the options are read as the Python's parser reads
  them (shortened, with `=`, mixed with a project and with options a listing ignores).
- Whatever that parser is not sure of is forwarded with its words unchanged, and the
  Python parses it itself: the help, a usage error, `--` anywhere, a word beginning with
  one `-` (`-`, `-1`, `-x`), an unknown or ambiguous option, `=` after an option that takes
  no value, a value that is missing or begins with `-`, a second project, a word that is
  not Unicode. Forwarding a form that could have been answered is always right; answering
  a form that should have been forwarded never is.
- No form that edits the preferences, changes directory, writes the registry, creates a
  session or opens a terminal is answered natively.
- The three forms are held to the pin like everything that reads this host's data: a
  binary older than the checkout's pin refuses them and still forwards the rest.

2.4a writes nothing: not the registry (which it does not repair, migrate or normalise),
not the preferences, not a session. 2.4b is not begun before 2.4a is released, pinned,
deployed and accepted.

*As first written:*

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
  the program; an unknown command is the palette's search words, as today. The Windows
  child supervision is not part of this removal (stage 2.8's note).
- Version 0.2.0.
- The no-Python test (stage 2.8's note) is added here and must pass before the release.
- The gate: its forwarding-target contract has nothing to check for this binary. Its other
  contracts are unchanged.
- Release, pin, deploy. Until the next stage the Python is still in the tree and is reached
  only by shells running `ws.py` themselves.

### 2.8 Removing the Python (repository only), in two steps

**What is production and what is test infrastructure.** `scripts/ws/ws.py` and
`scripts/ws/wslib/` are the production Python, and they go. `scripts/ws/tests/` holds two
kinds of thing, and only one goes:

| In `scripts/ws/tests` | Kind | At 2.8 |
|---|---|---|
| Tests that import `wslib` and test its functions (catalogue, dispatch internals, workspace internals, the journal) | tests of production Python | deleted with the code, each guarantee already held by a Rust test (the mapping table of its stage) |
| `test_wrappers.py` (zsh and bash functions, old and new, and the real binary), `test_hook_tasks.py` (the three hook tasks), `test_mise.py` (the end-to-end run against real mise), `test_fzf.py` (pickers on a pty with the real fzf), the PowerShell profile tests, `helpers.py`, `run_parallel.py`, `old_wrappers/` | test infrastructure for things that stay: shells, hooks, pickers, the whole program | **kept**. They already run `ws` as a program through `WS_BIN`; any that still import `wslib` for a fixture are changed to build the fixture through the binary first |

The kept tests move, in one rename with no content change beyond paths, to `tests/ws/` at
the top of the checkout (proposed; the place is confirmed at the stage), so that
`scripts/ws` holds `actions.toml` and, for a time, the notice, and nothing under it is
mistaken for production code. `scripts/test-ws.sh`, `scripts/ws-suites.sh`, `ws-ci.yml`,
`scripts/ci-scope.sh` and `check_ci_coverage` follow the path. CI keeps running them through
the built binary with nothing skipped, and the `pinned-binary` jobs are unchanged. Python
remains needed to *run these tests*, in CI and on a developer's machine; that is the
harness, by decision 5, not a requirement of `ws`.

**No Python at run time, shown and not assumed.** A test added at 2.7 and kept for good runs
every `ws` command and route with no Python anywhere it could be found: `PATH` without
`python`, `python3` or `wpy`, and a stand-in mise whose `which python` fails and records
that it was asked. Each command must behave as documented and the stand-in must show that
mise was never asked for an interpreter. On the hosts, after the 2.7 pin, the same is
checked once with the real commands under a `PATH` stripped of Python. An external tool the
user selects (an editor, a debugger, a task a catalogue action runs) may have its own
dependencies, Python included; that is that tool's concern and is outside this claim.

**Windows child supervision stays.** The supervisor in `core::process` (Ctrl-C left to the
child, the child taken down if `ws.exe` is killed) was written for forwarding to Python,
but the need is not Python's: the native palette, pickers, editor, `runs start` and the
session tools are all children `ws.exe` starts and waits for at a console. It is kept, its
tests are re-pointed from a Python child to a native one, and nothing in 2.7 removes it.

**2.8a: `ws.py` becomes a notice.** `scripts/ws/wslib` and the tests of production Python
are deleted (the table above). `ws.py` is reduced to a few lines, still parseable by Python 3.6, with no imports
from the package: it prints one line to stderr, "this shell's ws is from before an update:
open a new shell (or `exec $SHELL`) to get the current one", and then runs this host's
pointer with the same arguments and returns its status, so a stale shell keeps working while
it says so. `PORTED`, the bridge tests and `old_wrappers/` reduce to that one
behaviour. Lint's rules about the Python (the 3.6 parse, every `.py` compiles) reduce to
this file. No current wrapper depends on it: lint already refuses a wrapper that names
`ws.py` or asks mise for an interpreter, and that check stays. Only a shell still holding a
pre-9.1 function reaches the notice, and for that shell alone it uses Python.

**2.8b: `ws.py` is deleted**, with `old_wrappers/` and the bridge tests, no sooner than two
weeks after every host has deployed 2.8a, and only on the owner's explicit approval
(decision 4). A shell still open from before stage 9.1 then gets Python's "can't
open file" and exit 2. That is the only user-visible break in phase 2, it affects only
shells older than the deployment of stage 9.1 (2026-12-06), and 2.8a will have told them.

With 2.8b: `scripts/ws` holds `actions.toml` only; the kept tests are where 2.8a put them
and still run in CI; README, `CLAUDE.md` and the design's phase table are updated.

## 8. Tests

**Differential, before any deletion.** Stage 2.0's harness, extended at each stage with that
stage's commands. Its rules:

- **Two isolated worlds, built identically.** Each case is a function that builds a scratch
  home, checkout, state and configuration. It is called twice, into two separate
  directories, and each implementation runs in its own. The two never share a file that
  either can write, and they are never run one after the other against the same fixture.
  This holds for read-only commands too, so that the rule has no exceptions to remember.
- **What is compared:** stdout, stderr and the exit status; the argv, working directory and
  selected environment of every external program started (the stand-ins record them); the
  shell hand-back file (`WS_OUT`); and the resulting state as a listing of every file under
  the scratch root with its content and, on Unix, its mode.
- **Normalisation is a named list, and a short one.** The only differences removed are ones
  that must differ between two correct runs: the scratch directory's own path, and, where a
  command writes them, times and random ids. Each is replaced by a fixed token by a named
  rule, each rule is listed in the harness with the reason, and a test of the harness
  itself shows that a real difference in the same position is still reported (a wrong
  path under the scratch root, a different count, a different word). Nothing is normalised
  by pattern across whole outputs.
- **The Python side is the Python.** Since stage 9.1 a `ws.py` that nobody's binary started
  sends ported commands to the pointer, and a binary given a command it owns never asks the
  Python. So the harness starts the Python explicitly (the interpreter and `ws.py`, with no
  `WS_SELF`), only for commands the Python still implements, and proves which side
  answered: the Rust side runs with no interpreter reachable (a `WS_PYTHON` that fails if
  started), the Python side with no `ws` binary reachable (a scratch home has no pointer,
  and a hand-off would exit 127). A case whose two sides turn out to be the same
  implementation fails for that reason.
- **Windows is covered only where it is really run.** The stand-in programs are the Rust
  `wsfake` binary the Rust suite already builds for both platforms, not shell scripts, so a
  case that uses them runs natively on Windows CI. A case that needs a Bash-only stand-in
  is marked Unix-only and is reported as such; it is not counted as Windows coverage.

A command's Python is deleted only when its differential set passes on Linux and Windows
CI and the conditions of section 6a hold. The differential tests are deleted with the
Python they compared, and each guarantee they held is mapped to a Rust test first, as stage
9.2 did (a table per stage).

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

### Interactive tests: never on a live home (the owner's rule, 2026-12-08)

Added after the stage 2.1 key-press incident (evidence document). It binds every later
stage, the palette and `ws open` above all, where a mistyped line can start a session.

- No automated key presses against a shell working on a real host's live home, repository
  or persistent state. Native interactive acceptance on the owner's Windows environment
  is the owner's.
- Automated interactive tests run in a genuinely isolated scratch environment: checkout,
  executable pointer, configuration, state, working directory and the external tools' data
  (mise, zoxide, atuin, shell history). `HOME` alone is not isolation.
- Stand-ins for anything that can change real state or start a workload.
- Ctrl-C is never assumed to have cleared the line; a session is ended from the controlling
  process, never by typing into a buffer of unknown content.
- Before-and-after evidence for anything that could affect persistent state.
- On unintended execution: stop, keep the evidence, report, and get approval before any
  further state-changing repair.
- Authorised deployment and narrow read-only host verification remain allowed.

### State and concurrency

Atomic replacement keeps a reader from seeing half a file. It does not stop two writers
that each read, change and write from losing one of the changes. The plan does not claim
otherwise:

- **The workspace registry (`workspaces.json`).** Today's Python reads it, adds or moves one
  entry and writes it back atomically, with no lock: two `ws open` at the same moment can
  lose one "last opened" entry. That is today's behaviour and its cost is small (an
  ordering hint, rebuilt on the next open). Stage 2.4 first **characterises** it with
  tests: two Python writers, two Rust writers, and one of each, on one file, recording what
  is lost and that the file is always whole and readable by both. The Rust `open` then
  matches the Python (same format, atomic replacement, no lock) while both can write.
  If a stronger guarantee is wanted, it needs either a lock both implementations take
  (a change to the Python) or to wait until the Python `open` is gone; either is **put to
  the owner as its own proposal before anything is implemented**. No lock file, lock
  protocol or format change is introduced silently.
- **Run and benchmark records.** Each record is its own directory, so there is no shared
  file to lose. The Rust store creates the directory exclusively (create, fail if it
  exists) and on a collision retries with a new random suffix, a bounded number of times,
  then fails with a message; it never reuses or merges into an existing directory. Kept
  exactly: the name `YYYYmmdd-HHMMSS-ffffff-<12 hex>` in UTC, so that names sort
  chronologically and `latest` is the newest; `id` equal to the directory name; 0700
  directories and 0600 files; and every record already on a host stays readable (the
  characterisation set includes records written by the current Python, and a record with
  fields this version does not know).
- **Host identity.** "Is this run still running" compares the record's `host` with this
  host's name. The Rust value must equal what Python's `platform.node()` returns, or runs
  recorded before the change would all look foreign. This is verified on each supported
  host, not assumed: WSL, the RHEL 8.10 host with its directory-backed account, and Windows
  11, by running both and comparing, with the result recorded at stage 2.5. If they differ
  on any host (a fully qualified name on one side, case on Windows), the difference is
  resolved towards what the existing records hold.
- **Notes, generated layouts, service files:** single-writer by nature; written atomically.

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

- Rollback restores a compatible pair of repository and pin, in the order section 6a gives:
  before a stage's deletion, reverting the pin is enough; after it, the deletion is
  reverted first and verified with the older release, and only then the pin. Reverting
  only the pin after a deletion is not a rollback.
- The gate catches some half-way states (a forwarded command no longer declared) and not
  others (a declared command whose module is gone). The suites through the release to be
  pinned are what show a combination works.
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

## 12. Decided by the owner (2026-12-07)

1. **The order** as proposed, with read-only workspace discovery in the completion stage
   and the record store ahead of `resume`.
2. **Arguments.** Existing semantics, options, unambiguous abbreviations of long options,
   the handling of ambiguous ones, and exit statuses are preserved. Help text for the
   `argparse`-based commands is written by hand; `argparse`'s line wrapping is not
   reproduced byte for byte.
3. **`actions.toml` stays at `scripts/ws/actions.toml`** throughout phase 2.
4. **The reload notice** stays for at least two weeks after every host has deployed the
   notice stage (2.8a). Deleting it (2.8b) needs the owner's explicit approval.
5. **Python remains a development and CI test-harness language.** Removing the production
   runtime dependency does not mean rewriting working test infrastructure.
6. **Dependencies:** existing ones and the standard library are preferred. A dependency that
   materially improves correctness, portability or maintainability may be proposed at the
   stage that needs it.
7. **Versions:** 0.1.x through the intermediate stages; **0.2.0 for stage 2.7**, the end of
   Python forwarding.

## 13. Risks

| Risk | Answer |
|---|---|
| The palette and `open` are interactive and hard to compare mechanically | pty tests with the real fzf for the paths people use; the argv and state of every outcome compared without a terminal |
| Session handling differs between herdr-core versions; zellij is absent | herdr-core on a scratch core at the pinned version; zellij by stand-in only, said plainly |
| Two writers of one state file during a stage | byte-compatible writes and atomic replacement; the store tests of phase 1 as the pattern; the window is one stage long |
| TOML read by a different parser (`tomllib` then, the `toml` crate now) | the differential set includes the real `actions.toml` and preference files with every construct they use; a file one accepts and the other refuses is a finding |
| A stage's Rust is released and found wrong after the pin | revert the pin (section 10); the Python is still there until step 4 |
| The work is larger than phase 1 suggests: about 2,300 lines of Python, and phase 1's ratio was three and a half lines of Rust for one of Python | stages are sized so that each is reviewable alone; the plan does not promise a line count |
| More releases | one per stage that changes the program (seven as staged, more if a stage is split or a correction is needed); test-only work no longer adds any |

## 14. Not in phase 2

Health checks themselves (phase 5). `tool-env.py`, the Claude settings merge and the tool
inventory (phase 3). Bootstrap and update (phase 4). Performance work beyond the port: the
measurements say the remaining time is in starting mise and, on Windows, in starting
processes, and neither is addressed here. No change to the shell wrappers, the hooks, the
gate's contracts or the release process.
