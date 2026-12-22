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

### 2.4b: the plan (approved by the owner 2026-12-10 with the decisions and amendments in I and J; step 0 merged as #229; implemented in #230, released as 0.1.16, pinned in #232, deployed on the three hosts and **accepted by the owner on 2026-12-13** after their own 21 manual checks. 2.4c, the removal of the Python's `open`, is PR #234: repository only, for the owner's merge decision)

What the implementation is, what it differs in, and what was measured: the evidence,
"Stage 2.4b: `open`, native". The text below is the plan as approved; where the
implementation's terms differ (the executor's `Effects` trait in place of a list of
steps; `hc send` by address, which the pinned version's documentation establishes; the
re-checks before the registry write), the evidence says so.

Target: 0.1.16. What follows was written from reading `workspace.py`, `cli.py`,
`resume.py` and `crates/ws/src/workspace/` as they are on `main` (`11bd58c`), and from
one measurement (the registry, D). Where a thing is inferred and not observed it says so.
The decisions that were the owner's are collected in H, and the owner's answers, which
**supersede the text above them wherever the two differ**, are I.

#### A. The whole command line, natively

`workspace::args::parse` today answers `Some(Open)` or `None` ("not sure": forwarded).
It becomes total:

```
parse(words) -> Parsed::Open(Open) | Parsed::Help | Parsed::Error(UsageError)
```

- The remaining argparse rules are implemented, not approximated: `--` (the Python's own
  rules: `p --list --` is an error and `--list p --` is not), a word beginning with one
  `-` (`-` and `-1` are a project; `-x` is an error; `-h` is the help, also inside a
  cluster as argparse reads it), `=` after an option that takes no value, a missing
  value, a value that begins with `-`, an unknown or ambiguous prefix, a second project.
- **The record stays the reference and is extended, never regenerated from the Rust.**
  The 20,477 cases keep their answers. `open_args.py` gains, for every case that is an
  error, argparse's own message (`ws open: error: …`), and the record is rewritten by the
  pinned Python (3.14.8) only: a second file beside the first, so that the first is
  byte for byte what was accepted. The Rust must then give the Python's answer for
  **every** case (today: for every case it answers at all), the message included.
- **Not Unicode.** A word that is not Unicode cannot be a `String`; the Python gets it
  through `surrogateescape` and carries on. Proposed: a usage error naming it (H1).
- **The help and the usage line.** argparse wraps both to the terminal's width, and
  3.14 colours them at a terminal; the text also differs between Python versions (the
  Linux hosts have been forwarding under 3.13). Proposed: one fixed text, the pinned
  3.14.8's at 80 columns, uncoloured, recorded by the Python into a fixture and held by
  a test; not a port of argparse's formatter (H2). Exit statuses as argparse's: 0 for
  the help, 2 for a usage error, the error on stderr after the usage line.
- **Then the exception ends.** `open` leaves `FORWARDED` and enters `NATIVE` (so it is
  listed in `WS_NATIVE`); `read_only` and the "not sure, forward" branch are deleted;
  the `open` arm is `guarded()` as a whole. `core.PORTED` and the Python's `open` branch
  do not change in this release (section 5: the binary first; G).

Known gaps to settle in the first step, each to be reported with what both sides do:
argparse's messages for a non-ASCII or empty option word, and `--preview` with no
project (the Python: an error of its own from `Path(None)`, a traceback; proposed: a
usage error, H1).

#### B. The Windows boundary for an identity

The identity is of the **resolved** path's text, so the boundary is drawn on that text,
after resolution, by one function (`identity::established`), with no access of ours to
any share: the only resolution is of the path the person asked for.

| Path form | What both programs do | Status proposed |
|---|---|---|
| A local drive path, under 260 UTF-16 units, asked plainly or relative to such a directory | the same system call; the prefix rule is `ntpath.realpath`'s (13 pairs, tested) | **established** |
| A short (8.3) name | resolved to the long name by the system for both (seen in CI: the runner's temporary directory) | **established** |
| Another case of the same path (`c:\users\…`) | the system returns the stored case to both (inferred; not tested) | established **only if** a differential test in CI shows it (step 0); else refused |
| A junction or a directory link | the system follows it for both (inferred; not tested) | the same condition: a CI test with a junction made in the test's own directory |
| Asked in the extended form (`\\?\C:\…`), a volume GUID path, a device name (`nul`) | kept as given, or known to differ | **refused** |
| 260 units or more | the Python strips the prefix only where long paths are enabled; not held equal (and today's count is of characters, not units: to be corrected with this) | **refused** |
| Resolves to a share (`\\server\share\…`): UNC asked plainly, a mapped drive, DFS | rule equal by source; never observed on a real share, by instruction | **refused** (not established) |
| A `subst` drive | resolves to its target; if that is a local drive path it is an ordinary one | by the resolved text, as above |
| Relative, when the current directory is itself extended | known to differ | **refused** |
| Not Unicode | the Python stops with an encoding error | **refused** (as 0.1.15 already says by name) |

"Refused" means, before anything else happens: no registry write, no session, no
hand-back, no tab; exit 1 and one line that names the path as resolved and the reason
("its workspace name is not established to be the one earlier versions gave it"). The
identity format does not change and no second key is ever written. The read-only forms
keep showing such a project as 0.1.15 does (display is not authority).

The cost, stated: on Windows a project on a share can then not be opened with `ws open`
at all, where the Python changes directory to it today. The alternative that keeps the
use and still never persists an unestablished identity: change directory or open the tab
**without recording** it (no registry entry; said in one line). The owner's instruction
reads as the refusal; the alternative is put as H3 because the cost falls on a real use.

Unix: every path is established (the name is of the path's own bytes; tested, a
non-UTF-8 name included), with one exception that is about the registry, not the
identity (D): a path that is not UTF-8.

#### C. Architecture

One rule carried over from stage 2.3: **`plan::validate` is the only way to a `Plan`,
and only a `Plan` is executed.** Everything that can have an effect is a typed step with
an explicit argv; no shell text is rebuilt and run.

| Module (`crates/ws/src/workspace/`) | Holds | Reuses |
|---|---|---|
| `args.rs` | the total parser (A) | |
| `discover.rs`, `identity.rs` | unchanged: the one model, the one name | |
| `sessions.rs` | as now for display; for execution a three-valued answer: `Live(map)`, `None here`, `Unknown(why)` (a failed, timed-out or malformed query is not "no sessions") | `discover::output_within` |
| `registry.rs` (new) | the strict reader, the Python-compatible writer, `remember` (D). The lenient reader `discover::registry` moves here as its display view: one parser of the file | `core::fs::atomic_write`, `core::time::now_iso` |
| `select.rs` (new; `open.rs`'s `resolve`, `resolve_with`, `ordered` move here) | a word to one project or candidates; the picker | `ui::fzf_row` (rows numbered, only a row read back) |
| `prefs.rs` (new) | the template (text in `src`, held equal to the Python's by a test while it exists), create-if-absent (exclusive create, not check-then-write), the editor argv; the per-project view (`project_prefs`) moves here from `open.rs` | `ui::editor_argv`, `ui::edit` |
| `layout.rs` (new) | `layout_file`, `kdl_str`, `inject` (the Python's line rules, ported and held to a record of the Python's output) | `shlex.rs` |
| `hc.rs`, `zellij.rs`, `terminal.rs` (new) | pure functions from facts to argv: create, attach, switch, resurrect; `wezterm cli spawn`, `wt new-tab`; nothing here starts a process | |
| `plan.rs` (new) | `Request` (the parsed command line) + `Facts` (preferences, mux, live sessions, the "inside" variables, what is on `PATH`, the registry's entry for the name) → `Result<Plan, Refusal>`; pure, so every decision is a unit test | all of the above |
| `execute.rs` (new) | runs a `Plan`'s steps in order: `Record`, `WriteLayout`, `Run{argv, cwd, env, limit}`, `Type{argv}` (an `hc send`), `HandBack(cd)`, `HandOver{argv, cwd, env}`, `Say` | `core::process::{hand_over, …}`; the hand-back writer moves from `palette/dispatch.rs` to one shared function with its control-character rule |
| `open.rs` | the three read-only forms (unchanged output) and `main`: parse → gather facts → validate → execute | |

`Facts` is gathered once and read by both the preview and the plan, so "what the preview
says will happen" and "what happens" come from the same values. Nothing is computed
twice: discovery, preferences and identity each have one function.

#### D. The registry

**The format, from the Python's writer** (`json.dumps(doc, indent=1) + "\n"`):

- `{"version": 1, "workspaces": {<session>: {"path": <text>, "opened": <time>}}}`, one
  space of indent a level, `": "` and `,` + newline, ASCII only (every character outside
  space to `~` as `\uXXXX`, lower-case hex, `\u007f` included, pairs for what is beyond
  the BMP), LF on both systems, a final newline; written through `.workspaces.json.ws-tmp-<pid>`
  and a rename; mode from the umask (measured 0644: it is not a private file).
- `opened` is UTC to the second, `2026-12-10T22:43:30+00:00` (`core::time::now_iso`
  already writes exactly that; the ordering inverts its digits as text).
- `serde_json`'s pretty writer does not escape non-ASCII or `\u007f`: the Rust writer is
  a formatter of its own, held byte for byte to files the Python wrote (fixtures written
  by the Python: empty, ASCII, non-ASCII, astral, Windows paths, many entries).

**What one Python open does to an existing file** (measured in a scratch state
directory, 2026-12-10):

| Existing content | After |
|---|---|
| Other entries, with fields this version does not know | kept, in their order, fields included |
| The reopened entry | stays in its place; replaced whole by `path` and `opened` (its unknown fields go) |
| A new entry | appended last |
| `version` not 1; unknown top-level keys | `version` becomes 1; the other keys are dropped |
| A file that is not JSON (cut short) | **replaced by a file holding only the new entry**, silently |

The Rust writer does the first three identically. The last two it does not do at all
(decided, I: H4): a registry that is damaged, malformed, of a version or shape this
program does not know, or that it cannot carry faithfully is left byte for byte as it is
and the open is refused with what is wrong; nothing is renamed, kept aside, repaired or
recreated. Only a file that is genuinely not there is created. The Python's silent
replacement is recorded as what it did, not as something to reproduce.

**A registry the Rust cannot read whole though the Python can.** A path that is not
UTF-8 is written by the Python as lone surrogates (`"\udcff"`); `serde_json` refuses
those (inferred from its documentation; the first step's test settles it). Until a
reader exists that carries such a string through unchanged, a registry holding one is
**never rewritten by the Rust** (it is not damaged: moving it aside would take it from
the Python), and a project whose own path is not UTF-8 is not recorded. Whether the open
then goes on unrecorded or is refused is H5.

**Concurrent writers** (measured: the Python's `remember` alone, N processes started
together on one seeded file, 100 trials each, scratch home and state):

| Writers | File whole and readable | Entries lost | The entry already there kept | Temporary files left |
|---|---|---|---|---|
| 2 | 100 of 100 | 6 of 200 | 100 of 100 | 0 |
| 8 | 100 of 100 | 122 of 800 | 100 of 100 | 0 |

So: never a partial file; lost updates are real and ordinary under coincidence. What is
lost is a "last opened" time (an ordering hint; the next open rewrites it). Not
measured: Windows, where a rename onto a file another process holds open can fail
(inferred); the Python then stops with a traceback before opening anything.

During coexistence the Python keeps writing: `resume --note`, `resume <project>` and
`resume`'s picker (its own `open`), and `open` from a shell that still runs `ws.py`.
Proposed handling, proportionate to an ordering hint:

1. Same format, atomic replacement, **no lock** (the standing position of section 8).
2. The Rust narrows its own window without any protocol: it takes the file's
   fingerprint when it reads, and immediately before the rename reads it again; if it
   changed, it reads, validates and merges afresh and tries again, at most three times;
   if the file is still changing then, it **fails** (decided, I: H6) and never replaces
   unconditionally. This cannot lose another writer's entry except in the instant
   between that last check and the rename, which stays open; it does nothing for two
   Pythons; it is not a lock and does not end lost updates.
3. A lock both would have to take is **not** proposed now: a Rust-only lock file would
   protect only Rust against Rust, and a shared one changes the Python. If wanted it is
   a proposal of its own after stage 2.6, when no Python writes (H6).
4. Failure: the rename retried on Windows as `atomic_write` already does (two error
   codes, one second); a write that still fails stops the open before any session or
   hand-back, exit 1, as the Python's exception does today.

Step 0 records all of this as tests: two Python writers, two Rust, one of each; the file
always whole and readable by both; what was lost counted, not asserted to be zero.

#### E. Effects, and what is checked before each

Order in the Python: parse → (`--prefs`: write, editor) → discover → resolve or pick →
**registry write** → session query → messages → layout file → sessions. So today a
refused open (no layout file, a pane that is not there) is already recorded as opened.

Order proposed: parse → discover → resolve or pick → **gather facts → validate → Plan**
→ record → the Plan's other steps. Every refusal is before the first effect; a refused
open is not recorded (a difference: H7).

| Effect | Where | What must hold first |
|---|---|---|
| Write `projects.toml` | `--prefs`, only when absent | exclusive create of the template; an existing file is never rewritten |
| Start an editor | `--prefs` | the argv from `VISUAL`/`EDITOR` as `ui::edit` does it today for `ws edit`; no project value is involved |
| Write the registry | every open that is not refused | the identity established (B); the registry readable (D) |
| Write a generated layout (`state/workspaces/<name>.kdl`) | zellij, creating, with startup commands | the layout is a file; every named pane exists exactly as named; pane names, commands and the directory free of control characters, and a pane name free of `"`, `\`, `{`, `}` (it is placed in the layout unescaped today: unsafe injection, H8) |
| Create a session | `hc run --bg --keep --no-parent --name <n> --cwd <dir>`; `zellij --session … --new-session-with-layout …` or `attach --create-background` | the session state is **known** and is "none"; the directory exists; the name is not held by another project (below) |
| Type into a shell | `hc send <name> <line>`, on create only, after `hc run` succeeded | only `export EDITOR=… VISUAL=…` from the person's own `editor` preference or `--editor`, and `mise run <task>` from `--run`: both quoted as one argv (`shell_join`), neither holding a control character; nothing from the project, ever |
| Attach, switch, resurrect | `hc attach --history 1000 <n>`; `zellij attach <n>`; `zellij action switch-session <n>` | state known and "running" (or "exited" for a resurrection); **no startup command, typed line or layout on any of these**: creating and attaching are different `Plan` variants and the type holds no place for a command on the attaching ones |
| Hand back a `cd` | `--cd`, `--tab` without a terminal, no mux, Windows | the path free of control characters (the wrappers read the file by line: a newline in a directory name can today add an `insert` line; H8) |
| Open a tab | `wezterm cli spawn --cwd <dir>`; `wt -w 0 new-tab -d <dir>` | the terminal's variable set and the tool on `PATH`, as today |
| Hand over the process | the last step of an attach or create outside a session | `WS_NO_EXEC=1` runs and waits instead, as today |

Held from 2.4a's condition (malformed configuration shown is not configuration
authorised): for **execution**, `editor`, `layout` and a startup command must be text
(a startup command may be a list of text); `suspended` a boolean; a quote never closed
refuses the open. Anything else in the project's own table refuses that open with the
key named, where the Python would turn a list or a date into text and run it (H9).
Unknown keys are ignored as today. `--run` is passed as `mise run <task>` unchanged; a
task that begins with `-` or holds a control character is refused (H9).

Cases the owner named:

- **A picker's answer** is a row number of this call's rows (`ui::fzf_row`); the project
  is the one offered at that row. The Python's fallback (`describe(path)` for an id it
  did not offer) is not ported.
- **A name held by another project.** Two paths can clean to one label and share six hex
  digits (24 bits). Today the second silently attaches to the first's session and takes
  over its registry entry. Proposed: when the registry's entry for the name records a
  different path that still resolves to a different directory, refuse and name both
  (H10). herdr-core's form (lower case, 32) adds no collision of its own: a name is at
  most 31 characters and keeps its digits.
- **A session query that fails, times out or is malformed** is `Unknown`: refused with
  the reason, nothing created or attached. Today it reads as "no sessions" and a create
  is attempted (herdr-core then refuses a taken name; zellij's answer was not observed).
- **Discovery that fails in part** (zoxide missing or slow, a root unreadable): as
  today, the projects found are offered; a word that then matches nothing is "no project
  matches", exit 1, nothing done.
- **A path that is not a directory, or is gone between resolve and execute:** checked in
  `validate` and again by the tool's own `--cwd`; refused before the record.
- **A tool that fails part-way** (`hc run` succeeded and `hc send` failed; the
  background create succeeded and the switch failed): reported with what was done and
  what was not, exit non-zero, nothing undone (a created session is not killed: that
  would be an effect nobody asked for). The Python ignores a failed `hc send`.
- **Inside a session** (`HC_TERMINAL_ID`, `ZELLIJ`, `ZELLIJ_SESSION_NAME`): as today, no
  nested attach; "already in" is success with no effect but the record.

#### F. Tests

**Step 0, before any Python or Rust source changes (tests and fixtures only; no release):**

- The Python's answers for the 88 cases of 2.4a recorded as snapshots on Linux and on
  Windows (written by the Python; kept under `WS_BLESS`'s rule: never regenerated from
  the Rust), and the cases moved to the form the earlier stages use (`RECORDED` when the
  Python goes).
- New differential cases for everything that has an effect, run against the Python
  alone first, in closed worlds: the stand-ins' call logs (argv, working directory, the
  environment's `EDITOR`/`VISUAL`), the registry's bytes (time masked), the generated
  layout's bytes, the hand-back file, stdout, stderr, status.
- The deferred coverage: relative words (`.`, `..`, `./x`, `sub/dir`), `~`, the actual
  `resolve` wrapper (today only `resolve_with` is exercised), the zoxide query of last
  resort.
- The registry characterisation (D) and the identity tests B depends on (case, a
  junction made inside the test's directory, the 260 rule in UTF-16 units).

**With the implementation:**

| Area | Tests |
|---|---|
| Parser | the whole record, messages included; the help and usage fixtures |
| Plan | unit tests of `validate` over `Facts`: every row of E's tables, every refusal, no process started |
| Session transitions | none → create; running → attach; exited → resurrect; current → nothing; inside → switch or the herdr-core message; `Unknown` → refusal; for both muxes, by stand-in |
| Terminal argv | `hc`, `zellij`, `wezterm`, `wt`: the same argv as the Python's for the same inputs |
| Startup commands | quoting through `shlex` and into the layout; `suspended`; a pane that is not there; a pane named twice; the Python's 16 workspace tests by name |
| `WS_NO_EXEC`, `WS_MUX` | both values of each, a mux named and not installed |
| Cancellation and failure | the picker cancelled (0, nothing done); each tool failing at each step; the registry unwritable; an interrupt while a tool runs (status passed on) |
| The four shell wrappers | `--cd` through zsh and bash (`test_wrappers.py`), Nushell (`test-config-nu.sh`) and PowerShell 5.1 and 7 (`test-ws-completion.ps1`'s harness): the shell ends in the project; a refused open leaves it where it was |
| Registry interoperability | a file written by each read by the other; alternate writers; entries, order and unknown fields kept |
| Isolation | every one of these through `World::refuse_unless_isolated`; `hc`, `zellij`, `zoxide`, `mise`, `fzf`, `wezterm`, `wt` and the editor are stand-ins; the picker by stand-in, and on a pty only in `test_fzf.py`'s `Isolated` world |

A real herdr-core is **not** needed for any of the above. If the owner wants one test of
the real argv against a real core, it would be opt-in (`WS_TEST_HC=<the binary>`), with
its own `HC_SESSION` and scratch `XDG_RUNTIME_DIR`, `XDG_STATE_HOME` and
`XDG_CONFIG_HOME` in a short path, creating and listing only (attaching needs a
terminal and stays a stand-in), refused by the harness unless all four are inside the
world, and ended by the test through the pid it started. Not proposed by default (H11).

Measured at the stage, as deferred from 2.4a: `open --cd <project>` and the picker's
first paint, in a scratch world.

For the owner's hands: on Windows the picker and its preview callback (carried over from
2.4a), `--cd` in PowerShell 7 and Nushell, `--tab` in Windows Terminal and WezTerm; on
Linux the first real `ws open` against the real herdr-core. None of it automated.

#### G. What the Python keeps

In the 0.1.16 release **nothing in `scripts/ws` changes**: `cli.py`'s `open` branch and
`_open_parser`, all of `workspace.py`, and `core.PORTED` stay as they are (the Python
still opens projects for `resume`, and for a shell that runs `ws.py` itself).

After 0.1.16 is deployed and accepted, 2.4c (its own approval) can take out only what
nothing else calls. Who calls what today:

| Kept for | Names |
|---|---|
| `resume` (list, json, note) | `Project`, `describe`, `toplevel`, `discover` (with `load_prefs`, `roots`, `zoxide_dirs`, `_project_root`, `_children`, `linked_worktrees`, `_gitdir`, `session_name`), `resolve`, `load_registry`, `registry_path`, `remember`, `sessions` (with `mux`, `hc_name`) |
| `resume <project>` and `resume`'s picker | today `workspace.main` through `cli._open_parser`, and `workspace.open_project`: **the whole of the Python's `open`**. 2.4c sends these two calls to the binary (`open <path> [--cd] [--tab]`) and only then can the rest go |
| `services`, `debug` | `toplevel` |
| The shipped-preferences test | `PREFS_TEMPLATE`, until the Rust's copy is the only one |

Removable in 2.4c, once `resume` no longer calls them: `main`, `_pick`, `open_project`,
`_open_hc`, `_fallback`, `_exec`, `preview`, `_state_words`, `ordered`, `_neg`,
`state_of`, `project_prefs`, `prefs_path`'s editor path, `startup_commands`,
`project_tasks`, `inject`, `layout_file`, `kdl_str`, `cli._open_parser` and the `open`
branch; `open` joins `PORTED`. The Python stays a registry writer (`resume --note`)
until stage 2.6.

#### Is a further split justified?

Two pull requests, one release:

1. **Step 0** (repository only, tests and fixtures; no release input): the references
   of F, the characterisations of B and D. Presented and merged before any Rust.
2. **The implementation** (0.1.16): A to E in one release, in commits in this order:
   parser; registry; plan and the directory, tab and preferences forms; herdr-core;
   zellij; the routing change last.

A second release (the directory and preferences forms first, sessions later) is **not**
proposed: it would need the binary to decide between native and forwarded on what it
finds at run time (is a mux installed, what do the preferences say), which is a wider
exception than the one being retired, for a saving of perhaps a third of the review.

#### H. Decisions that were the owner's (as proposed; the answers are in I)

| | Question | Proposed |
|---|---|---|
| H1 | A word that is not Unicode, and `--preview` with no project (a Python traceback today) | a usage error, exit 2 |
| H2 | The help and usage text | fixed: the pinned Python's at 80 columns, uncoloured; not width-dependent |
| H3 | A Windows path whose identity is not established | refuse before any effect (as instructed); or, the alternative, open without recording |
| H4 | A registry that is not JSON | keep it as `workspaces.json.damaged-<stamp>`, then write as the Python would (the Python: overwrite silently) |
| H5 | A registry or a path the Rust cannot carry (not UTF-8) | never rewrite it; refuse the open with the reason |
| H6 | Lost updates between concurrent writers | no lock; re-read before the rename; a shared lock only as a later proposal |
| H7 | A refused open | not recorded as opened (the Python records it first) |
| H8 | Control characters in a path handed back, typed, or put in a layout; `"`, `\`, braces in a pane name | refuse (the Python passes them on) |
| H9 | A preference of the wrong type used for execution; a `--run` task beginning with `-` | refuse, naming the key (the Python converts and runs) |
| H10 | A session name already recorded for another existing directory | refuse and name both (the Python attaches) |
| H11 | A test against a real, isolated herdr-core | none by default |
| H12 | One release preceded by a repository-only reference pull request | as above |

#### I. The owner's decisions and amendments (2026-12-10)

Stage 2.4a is accepted as complete. The architecture and the two pull requests with one
release (0.1.16) are approved. **Authorised now: step 0 only.** No production Rust is
begun until the reference pull request has been reviewed and accepted.

| | Decided |
|---|---|
| H1 | Approved: a usage error, exit 2 |
| H2 | Approved: the fixed text. **The help does not depend on the compatibility pin** (it is answered before the pin guard), and the command line is parsed and a usage error reported before any workspace operation is attempted |
| H3 | Approved: refuse. Never open without recording. Losing `ws open` on unsupported network paths is accepted for now |
| H4 | **Revised.** A registry that is damaged, malformed or cannot be interpreted faithfully is preserved byte for byte and the open is refused with a useful diagnostic. Never renamed, backed up, replaced, repaired or recreated automatically; recovery needs its own authorisation. A missing file is created normally; missing is distinguished from unreadable; a future `version` is never silently rewritten |
| H5 | Approved: execution is refused when a registry or a project path cannot be represented faithfully. The read-only forms keep their approved behaviour |
| H6 | **Revised.** Bounded optimistic retries; when the budget is spent and the file is still changing, fail, never replace unconditionally. The check-to-rename instant and the absence of any protection between Python writers are documented; nothing claims lost updates are gone. A shared lock waits until after stage 2.6 |
| H7 | Approved: validation completes before the record. A validation refusal (nothing recorded) is distinguished from an external tool failing afterwards (an entry may exist) |
| H8 | Approved: unsafe control characters in executable paths, commands and hand-back values, and unsafe pane names, are refused. Spaces, Unicode and quotes stay wherever they can be represented safely |
| H9 | Approved: strict execution-time validation of preference types, startup arguments and task names |
| H10 | **Strengthened**, below |
| H11 | Approved: no real herdr-core test by default; no real session operation in any automated test |
| H12 | Approved |

**H10, as decided.** A collision is looked for against both the workspace identity and
the name the selected mux is actually given. `hc_name` is not injective: it lowers case
and folds every run outside `a-z0-9_-`, so `Project.Dev-a1b2c3` and `project-dev-a1b2c3`
are two workspaces and one herdr-core terminal. (The plan's earlier sentence that
herdr-core's form "adds no collision of its own" was wrong and is withdrawn.) A
conflicting registry entry is never silently taken over, including one whose recorded
directory is missing or cannot be resolved: when ownership cannot be established the
open is refused. A live session with no registry evidence that this project owns it is
neither adopted nor attached to: the ambiguity is reported, not guessed at.

A consequence to state at step 0, from the Python's own behaviour: the Python records a
project before it creates its session, so a session the Python (or the SSH launchers'
`hcs`, which records nothing) created may have no entry. What counts as ownership
evidence, and what a person does about a session that has none, is to be laid out with
the reference pull request from what the fixtures show, before the implementation.

**Architecture.**

- A `Plan` cannot be constructed except by `validate`: its fields and the step types are
  private to `plan.rs`, and `execute` takes a `Plan` by value and nothing else. It has
  no entry that accepts an argv.
- Creation, attachment, resurrection and the terminal fallback are separate variants.
  The attaching and resurrecting variants have no field that could hold a startup
  command, a typed line or a layout.
- Gathering facts is read-only and is a separate phase from persistent writes and from
  external execution. A fact that could not be gathered is `Unknown`, and `Unknown` is
  never permission to create.
- The preview is advisory: it is not evidence of the state execution will find.
- Between validation and execution things can change. Before each consequential step
  the assumptions it rests on are looked at again where practical (the directory is
  still that directory; the session state is still what the plan was made for). This
  narrows the window and does not close it, and is not said to.
- herdr-core: a line is typed only into the terminal this invocation created. The
  target is what `hc run` itself reported for the terminal it made (its address or id,
  as the reference material shows it), never a name looked up afterwards; if `hc run`
  gives no such handle, nothing is typed (and that is then a limit to report, not to
  work round).
- No herdr-core capability is invented. The command contract is taken from the
  reference material available (the Python's own calls, `hcs`, the documented
  commands, recorded fixtures) and never from the live core.

**The Windows boundary.** B is accepted, with:

- both the form asked for and the resolved text are checked: a path asked for in the
  extended form is refused even where resolution strips the prefix;
- a drive letter is not proof of a local drive: the drive's kind is read from local
  metadata (`GetDriveTypeW` on the root, the volume's own device name), with no share
  probed; a remote, redirected or unknown kind is refused;
- 260 is counted in UTF-16 units;
- case variants and junctions are supported only after the differential CI evidence of
  step 0 shows the two programs agree;
- what the boundary cannot establish is written down with it, and every uncertain
  identity is refused before a persistent write, a session or a hand-back.

**The registry.**

- Format, timestamps, order and interoperability as in D.
- The fingerprint check is made as late as practical: after the replacement content is
  fully prepared (and written to the temporary file), immediately before the rename. A
  change found there starts again from a fresh read: validation, collision checks and
  merge are all redone against what was read.
- When the retries are spent, the write fails, or the registry cannot be represented:
  no session operation and no hand-back follows.
- The temporary file is this process's own (its pid in the name); another writer's
  temporary file is never deleted.
- Tests distinguish the Python-only reference measurements (step 0) from the Rust and
  mixed-writer tests, which can exist only with the implementation.
- No new schema, lock protocol or recovery command.

**Layouts and typed commands.**

- The Python's layout output is preserved for the inputs supported.
- A layout that cannot be transformed with confidence is refused: a pane name matching
  more than one pane, a pane that already has `command` or `args`, duplicate names, a
  malformed block, a match inside a comment, a match in a swap layout. Step 0 records
  what the Python does with each. No general KDL parser without a concrete need and
  approval.
- Typing into a herdr-core shell assumes a shell language. POSIX quoting is right for
  sh, bash and zsh and is not right for Nushell, PowerShell or others. A line is typed
  only when the terminal is the one just created **and** the shell it runs is one whose
  syntax is established (from the core's configured shell or the account's, read
  locally); otherwise nothing is typed and the person is told what was not done.
- Startup configuration the person wrote in their own `projects.toml` is authorised;
  anything from a project's directory is data and is never run.
- The hand-back writer moves to shared code with every palette guarantee and recorded
  regression intact.

**Step 0, as authorised** (repository only: no production source, no version bump, no
executable; presented for a merge decision of its own):

1. The 88 cases of 2.4a recorded against the original Python, on Linux and on Windows.
2. The 20,477-case parser record kept byte for byte.
3. The pinned Python's help and error-message fixtures.
4. The Python's workspace execution transcripts, by stand-ins.
5. Windows: local-path identity, case variants, junctions, the UTF-16 length rule.
6. The registry: representation, malformed inputs, the Python's concurrent writers.
7. The deferred resolution cases.
8. Every approved behavioural difference, documented.

Where the Python does something unsafe, the record is historical evidence of what it
did, marked as such, and not a requirement on the Rust.

**Boundaries.** 0.1.16; the partial-routing exception ends when all of `open` is native;
no Python production cleanup in that release; `resume` keeps its dependencies until
2.4c, where its opener is redirected so that **the project selected is exactly the
project opened** (by its path, with no second lookup that could match another). No live
session query, real share, automated live key press, speculative optimisation, unrelated
debt, or further change to the transitional interrupt handling.

#### J. The owner's acceptance of the references, and the implementation's terms (2026-12-11)

The reference strategy and coverage of #229 are accepted, with the corrections recorded
in the evidence ("Stage 2.4b, step 0"). On its merge and verification the
implementation of 2.4b (0.1.16) is authorised on this plan and these terms, with no
further planning approval unless a material architectural decision or behavioural
difference arises. Its pull request is presented, not merged, released, pinned or
deployed by me. 2.4c is not begun; `resume`'s Python is not touched; production Python
is unchanged in the release.

**The registry (H4, confirmed and widened).** Only a registry that is genuinely absent
is created. Refused, with the file preserved byte for byte and no recovery, rename,
replacement or repair: an empty file; no `workspaces` key; a byte order mark; another
`version`; an unreadable file; a malformed structure, an entry that is not a table
among them; **duplicate keys** (an interpretation that would drop an entry or a field in
silence); anything the Rust cannot represent faithfully; `NaN` and `Infinity`. Numbers
in fields this version does not know keep their **values** exactly: the Python's spelling
is reproduced where that loses nothing; a large integer is never rounded, an unknown
field never dropped, an unrepresentable value never replaced. Refusal before data loss.

**herdr-core: the shell.** The account's login shell, the current shell and `SHELL` are
not assumed to be what herdr-core starts. Its shell-selection rule and its commands'
arguments are established from the documentation or source of the pinned version, never
from the live core. Where the default can be established from that and the local
configuration it may be used; otherwise the shell is unknown. A creation that types
nothing proceeds. Attach and resurrect never type. A creation that would have to type
(an editor export, a task asked for with `--run`) with a shell whose syntax is not
established is **refused before recording or creating**, with how a supported
configuration is reached; a task that was asked for is never dropped in silence. POSIX
quoting is for POSIX shells only; the supported syntaxes are documented.

**herdr-core: the target.** The terminal is the identity this invocation's successful
`hc run` returned. An address-targeted `hc send` is preferred **if the pinned version
has one**; support for it is not invented. A fresh listing followed by a send by name
still has a check-to-use race and is not proof. Where reliable targeting cannot be
established, the path that types is refused. For an attach, registry ownership is
necessary evidence under this design and not proof the terminal was never replaced: any
contradicting information that is available refuses, and the residual race is documented.

**Commits, in order:** (1) the whole parser, help and usage errors; (2) supported-path
identity and strict registry persistence; (3) typed plans, project selection,
preferences, the directory hand-back and tabs; (4) herdr-core; (5) zellij and safe
layout transformation; (6) the routing: `open` leaves `FORWARDED` for `NATIVE` only when
all of it is there, and the partial-routing exception goes.

**Tests the implementation owes.** Every accepted reference and record kept. For a
record marked "not a requirement", the decided safe behaviour asserted on its own, not
equality with the Python. Explicitly: words that are not Unicode and unsupported paths;
the Windows length threshold in UTF-16 units; local against redirected drives; invalid
and unwritable registries; retry exhaustion; registry and mux-name collisions; a session
state that changes after validation; the real resolution wrapper and relative paths;
failed and ambiguous answers from a create; unknown shell syntax and unestablished
targeting; malformed layouts and unsafe startup configuration; all four shell wrappers;
Rust and Python writers on one registry, with the check-to-rename race documented.
Ordering, which the transcripts do not hold, proved directly: validation before any
persistent write; a failed registry transaction stops every session operation and the
hand-back; creation succeeds before anything is typed; a failed creation types nothing
and attaches to nothing; a failed startup step reports the partial outcome and stops;
attach and resurrect cannot run a startup command. Independent containment limits on
every automated run and mutation; stand-ins for every session operation.

**Measured at the stage:** `open --cd` and the picker's start, in equivalent isolated
worlds. No speculative optimisation.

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

### 2.5: the plan (approved by the owner on 2026-12-13 with the decisions and amendments in L, which supersede the text of A to K where they differ; **only step 0 is authorised: references, tests and documentation, no production Rust**)

Authorised for planning only (2026-12-13), target 0.1.17. Read from the tree at
`05db09f`. What is measured is said to be; everything else is from reading the Python.

#### A. What exists, and who depends on it

| File | Lines | What it is |
|---|---|---|
| `wslib/history.py` | 87 | the record store: `root`, `create`, `save`, `records`, `find`, `context`, `running`, `status` |
| `wslib/runs.py` | 150 | `ws runs start \| list \| search \| show \| rerun`, and the picker when no action is given |
| `wslib/bench.py` | 72 | `ws bench run \| list \| compare` |

Callers outside the two commands: **`resume.py`** reads `history.records("runs")` and
`history.running(record)` for every row (running jobs, the last failed run, the newest
start time). Nothing else. `resume` stays Python until 2.6, so after 0.1.17 a Python
reader goes on reading records a Rust writer made. `ui.fzf` (the runs picker) is shared
with `resume` and `backup`'s `ui.edit`: `ui.py` stays.

The catalogue (`scripts/ws/actions.toml`) offers `runs` and `bench` actions, which the
palette today forwards to the Python (`FORWARDS_WHAT_WAS_PICKED` in `phase2.rs`): with
0.1.17 the binary runs them itself.

A store on disk, as the Python makes it:

    <state>/runs/<id>/record.json     0600, written whole by temp file and rename
    <state>/runs/<id>/output.log      0600, created exclusively, appended as the child writes
    <state>/bench/<id>/record.json
    <state>/bench/<id>/hyperfine.json  written by hyperfine itself

- `<state>/<kind>` and each `<id>` directory are 0700.
- `<id>` is `YYYYMMDD-HHMMSS-ffffff-<12 hex>`: UTC to the microsecond, then the first 12
  hex digits of a random UUID. The time orders records (`latest` is the greatest name);
  the suffix separates two made in the same microsecond. The directory is made with a
  plain `mkdir`, so a collision is an error, not a shared record.
- A record is a JSON object, `json.dumps(indent=2)` and a newline, ASCII-escaped. A
  record whose `id` is not its directory's name, or that does not parse, is skipped by
  every reader without a word.
- There is no index and no lock: each run owns one directory.

A run's record, in the order its members are written: `cwd`, `host`, `platform`,
`revision`, `branch`, `dirty`, `started`, `id`, `argv`, `label`, `pid`, `status`; and on
finishing `status` becomes `finished` in place and, after it, `error` (only when the
program could not be started), `exit_code`, `duration` (seconds, a float), `ended`. A
benchmark's: the same seven of context, then `id`, `label`, `command`, `runs`, `warmup`,
`status`, and on finishing `exit_code`, `ended`, and `result` when hyperfine exited 0.

#### B. Found while reading: `ws bench list` and `compare` do not work with the pinned hyperfine

**Measured on WSL (2026-12-13):** the pinned hyperfine is 2.0.0, and its `--export-json`
no longer has `mean` (or `stddev`) at the top of `results[0]`: that object's members are
`command`, `measurements` and `summary`, with the statistics under
`summary.time_wall_clock`. The Python stores `results[0]` as `result` and reads
`result["mean"]`. So today, with the pinned tools: `ws bench run` records a result;
`ws bench list` prints `exit=0` where the time should be; `ws bench compare` ends with
`ws: 'mean'`. Records made under hyperfine 1.x have `mean` at the top and still work.
This is not caused by the migration and has not been changed. It needs a decision
(H3) before `bench` is ported, because "the Python's behaviour" is here a failure.

#### C. The native store (`crates/ws/src/records/`)

One module both commands use, and later `resume`. Nothing in it starts a program.

| Function | Contract |
|---|---|
| `root(kind)` | `state_dir()/kind` (the existing `core::paths::state_dir`) |
| `create(kind)` | `core::fs::private_dir(root)`, then one exclusive `create_dir` of the id with mode 0700 (Unix: `DirBuilder::mode`; the same call the backup sets are claimed with). The name's time is UTC to the microsecond (`chrono`, already a dependency) |
| `save(dir, record)` | `core::fs::atomic_write(dir/record.json, bytes, 0600)`: the existing temp-and-rename |
| `records(kind)` | every `*/record.json`, greatest name first; one that cannot be read, is not an object, or whose `id` is not its directory's name is skipped, as the Python skips it |
| `find(kind, ident)` | `ident` must match `[A-Za-z0-9_-]+` (so no path can be named); `latest` is the first of `records`; otherwise the records whose id starts with it; anything but exactly one is the Python's error, worded as it words it (`python_repr`, which exists) |
| `context(cwd)` | the seven members: below |
| `running(record)`, `status(record)` | below (E) |

**Serialisation.** The Python's bytes, by the writer that already exists for the
registry (`workspace/json.rs`: Python's separators, ASCII escapes, its float spelling),
moved to `core` and given the indent as a parameter (2 here, 1 for the registry; and
none, with `", "` and `": "`, for the form `runs list <query>` searches in: F). A record
this program did not write is never rewritten by it: a run rewrites only its own, and
members are kept in the order read (serde_json's `preserve_order`, already on), numbers
as their text (`arbitrary_precision`, already on).

**The random suffix.** No UUID or random-number crate is a dependency. What the suffix
must do is separate two records made in the same microsecond; what makes a record
exclusive is the `mkdir`, not the suffix. Proposed: 48 bits from the standard library's
`RandomState` (seeded by the operating system), mixed with the process id and the
clock; on `AlreadyExists`, a new suffix, at most three times, then failure with nothing
made (H1).

**Context.** `cwd`: the resolved path (the resolver `open` already has,
`workspace::open::real`, which is held to Python's `realpath`; moved where both can use
it). `started`: `core::time::now_iso`, as now. `revision`, `branch`, `dirty`:
`git -C <cwd> rev-parse HEAD`, `branch --show-current`, `status --porcelain`, five
seconds each, empty or false when git fails (the existing `run_within`). `host` and
`platform` are the two that are not straightforward:

- **`host`** is `platform.node()`. It is compared, not just shown: `running()` treats a
  record from another host as not running, and `bench compare` refuses records from
  different hosts. While `resume` is Python it compares the `host` a **Rust** `runs
  start` wrote with its own `platform.node()`. They must be the same bytes on each host
  or every running job disappears from `ws resume`. On Linux that is `uname`'s node
  name (`gethostname`), on Windows what `socket.gethostname()` returns. To be
  **measured in step 0** on the three hosts (read-only: both values printed and
  compared), not assumed.
- **`platform`** is `platform.platform()`: on WSL today
  `Linux-6.6.87.2-microsoft-standard-WSL2-x86_64-with-glibc2.42`. The last part is the
  C library **of the Python interpreter** (it reads its own executable), not a property
  of the host; the ws binary is a static musl build and has none to report. So this
  string cannot be reproduced honestly by the binary. It is used for one thing:
  `bench compare` lists `platform` among what must match. Decision H2.

#### D. `ws runs start` and `rerun`

Argument handling as now: everything after `start` is the command (`argparse.REMAINDER`),
one leading `--` is dropped, `--label` before it; no command is exit 2 with the Python's
sentence; a working directory that is gone is exit 1. `rerun <id>` starts the recorded
`argv` in the recorded `cwd` with the recorded `label`: never a rebuilt command line.

| Step | The Python | Proposed |
|---|---|---|
| Record | created, saved with `status: running` and **this program's own pid** | the same (the pid recorded is the supervisor's, as now: E) |
| First line | `ws runs: <id>` on stdout, flushed | the same |
| The child | `argv` as given, in `cwd`, the environment inherited, stdin inherited, stdout and stderr joined in one pipe; a new session on Unix (`start_new_session`) | the same. Unix: `setsid` in the child before `exec` (H4). Windows: the existing job-object tie (`waiting::Tie` in `core/process.rs`, private to `hand_over` today and to be shared), so the child's tree ends with it |
| Output | read as it comes (up to 64 KiB), appended to `output.log` and flushed, then written to stdout; a reader of stdout that has gone is ignored and the log goes on | the same |
| Exit | the child's status; a signal as 128 + its number | `core::process`'s existing mapping |
| A program that cannot be started | `ws: <the error>` on stderr, `error` in the record, exit 127 | the same; the wording of "no such file" is the Python's (already ported for the palette), other errors the system's own |
| Interrupt (Ctrl-C) | exit 130; the child's group is sent SIGINT (Windows: terminated), waited for five seconds, then killed | the same, which needs this program to **outlive** the interrupt: H5 |
| Always, at the end | `status: finished`, `exit_code`, `duration`, `ended` saved | the same; if the save fails it is said and the exit status is still the child's |

Failure ordering, stated as requirements: the record directory exists before the child
is started (a run that cannot be recorded is not run); `output.log` is created
exclusively before the child is started; the child is never started twice; the final
save happens on every path on which the child was started, and a failed final save
never changes the exit status.

Not proposed: a general process supervisor. What is needed is one child, one pipe, one
signal to pass on and a five-second wait. On Windows the pieces exist
(`waiting::Tie`, `leave_interrupts_to_the_child`); on Unix `hand_over` replaces the
process and so has nothing to reuse for a child that must be waited for.

#### E. Running, finished, failed, interrupted

`status(record)`: a record whose `status` is `running` is shown as `running` if
`running(record)`, else `interrupted`; any other record shows its `exit_code`, else its
`status`, else `unknown`. `running(record)`: `status` is `running`, **and** `host` is
this host's, **and** a process with the recorded `pid` exists.

| | The Python | Proposed |
|---|---|---|
| Linux: does the pid exist | `kill(pid, 0)`: no such process is "no"; permission denied is "yes" | the same call |
| Windows | runs `tasklist /FI "PID eq N" /FO CSV /NH` and reads its CSV (five seconds) | asks the system directly (`OpenProcess` with limited query rights, then whether it has exited): no process started, no output parsed. A process that cannot be opened for want of rights counts as running, as on Linux |
| A pid that is not a number, or missing | not running | the same |

Limits, to be stated in the code and not hidden:

- **The pid is the supervisor's** (`ws runs start` itself), not the command's. A run is
  "running" while its supervisor lives.
- **Pid reuse.** After the supervisor dies without finishing its record (killed, power
  loss), another process may be given that pid, and the record then shows `running`
  again for as long as that process lives. The Python has the same property. Closing it
  needs the process's start time in the record: a new member. Decision H6.
- **Host identity** is a name. Two hosts with one name sharing a state directory would
  read each other's records as local; a renamed host shows its old running records as
  interrupted. As now.
- A record from another host is never "running" here, whatever its pid.

#### F. `list`, `search`, `show`, the picker

| | Contract (the Python's) | Notes for the port |
|---|---|---|
| `runs list [query] [--failed] [--json]` | records, newest first; `query` is matched, lower-cased, against the lower-cased **compact JSON text** of each record (`json.dumps(r)`); `--failed`: an `exit_code` that is neither absent nor 0 | the compact form is the same writer with no indent, so a query that matched a member's text still does |
| its lines | `<id>\t<status, 11 wide> <duration, 7.1f>s  <label> <the command, shell-quoted>  <cwd>` | `core::process::shell_join` exists and is held to the Python's |
| `runs list --json` | the records, `indent=2` | the writer |
| `runs show <id>` | `<id>  exit=<status>  <cwd>`, `$ <command>`, a blank line, then the log's bytes unchanged, then `error` if there is one | streamed, never loaded whole |
| `runs search <text> [--id <id>]` | each line of each log containing the text, compared by `casefold`, printed as `<id>:<n>: <line, right-stripped>`; the log decoded as UTF-8 with replacement, lines split as Python's text mode splits them | `casefold` is Unicode's full case folding, not lower-casing (`ß` matches `SS`). Proposed: a generated table from the pinned Python, as `workspace/unicode.rs` is, held to it by a test (H7) |
| `runs` (no action) at a terminal with fzf | a picker over the list's lines; Enter shows, Ctrl-R reruns; the preview is `ws runs show <id>` | by the rule the palette and `open` already follow: rows are numbered, only a row number is read back (`ui::fzf_row`, which has `expect`), and the preview is `ws _preview <dir> <row>` reading a file this run wrote. The id is never taken from the picker's text |
| `runs` (no action) otherwise | the list, or "No recorded runs. …" | |

#### G. `ws bench`

| | Contract |
|---|---|
| `bench run '<command>' [--label L] [--runs N] [--warmup W]` | `--runs` below 2 or `--warmup` below 0 is exit 2 before anything is made. The record is created and saved (`status: running`). Then `mise exec hyperfine -- hyperfine --runs N --warmup W --export-json <dir>/hyperfine.json -- <command>` is run with this terminal (nothing captured); `<command>` is **one argument, exactly as given**: hyperfine gives it to a shell, by design. The record is finished with hyperfine's exit status and, when that is 0, `result` = `results[0]` of the file. `ws bench: <id>` is printed; the exit status is hyperfine's |
| `bench list [--json]` | newest first: `<id>  <mean, .4f>s  <revision, 10>  <host>  <label>  <command>`, or `exit=<code>` where there is no mean |
| `bench compare <baseline> [candidate=latest] [--allow-mismatch]` | refuses (exit 2), naming them, when `host`, `platform`, `cwd` or `command` differ, unless `--allow-mismatch`; refuses when either has no result; else the two means, the change in percent, the caution about spread, and each record's `stddev`, `revision` and `dirty` |

Unchanged in substance: hyperfine owns the timing, through mise's pinned tool; ws keeps
the result and its context. `result` is kept as hyperfine wrote it (numbers as their
text). Where the mean is read from is H3.

**Containment.** `ws bench run` runs a person's own command in their own terminal: that
is the feature, and nothing about it changes. The containment rules the owner approved
are about *measuring ws* (`scripts/ws-bench.sh`, `ws-bench.ps1`): no start may take
itself to be at a terminal, every start has a closed input, a pipe and a deadline, and
a workspace command is timed only among stand-ins. Those scripts are not redesigned.
What 2.5 adds to them is one rule of the same kind: a case of `runs start`, `runs
rerun` or `bench run` **starts a workload**, so it is timed only among stand-ins and in
a scratch state directory (the check that today names `open` and `resume` names them
too). In the tests, hyperfine, mise and git are stand-ins that record how they were
started; no test runs a real benchmark or a real project command.

#### H. Decisions asked of the owner

| # | Question | Recommendation |
|---|---|---|
| H1 | The id's random suffix without a new dependency (`RandomState`, pid and clock), with up to three tries on a collision and failure after | as described. The alternative is a `getrandom` or `uuid` dependency for no property the store needs |
| H2 | `platform`: the Python's string cannot be produced by the binary (it describes the interpreter's C library). (a) Write `<system>-<release>-<machine>` (Linux: the Python's string without `-with-…`; Windows: the Python's form, from the system's version) and have `bench compare` compare `platform` **without** a `-with-…` suffix, so a baseline recorded by the Python still compares with a candidate recorded by the binary on the same host; or (b) write that string and compare exactly, so every older baseline needs `--allow-mismatch` once | (a) |
| H3 | hyperfine 2.0's result has no `mean` at the top (B). (a) Read the mean and spread from `summary.time_wall_clock` when they are not at the top, in `list` and `compare`, and keep storing `results[0]` whole; or (b) reproduce the Python (list shows `exit=0`, compare fails) and treat it as a separate fix | (a): it is a regression of the pinned tool against the Python, and porting a failure serves nobody. It would be a stated difference from the Python, with a record made under each hyperfine in the tests |
| H4 | The child of `runs start` on Unix: a new **session** (`setsid`, as the Python: the child has no controlling terminal and still inherits the terminal as its input) or only a new **process group** (the standard library's safe call: the child stays in the session, and one that reads the terminal is stopped by job control) | `setsid`, to keep what a command that asks a question does today. It is one call in the child before `exec` |
| H5 | Outliving Ctrl-C on Unix needs a signal handler and `kill` on a process group, which the crate does not have (Windows has its console handler already). (a) Depend on `libc` directly, Unix only, for `sigaction`, `setsid` and `kill`. It is named in `Cargo.lock` already (through `sha2`'s `cpufeatures` and `chrono`'s Android support) but nothing builds it for our two targets today, so for them it is a new crate in the build; or (b) declare those three C functions by hand, as the Windows calls are declared | (a): hand-declared `sigaction` layouts differ by platform; `libc` is the maintained statement of them |
| H6 | Pid reuse (E): (a) keep the schema and document the limit, as the Python; or (b) add a member (the supervisor's start time) that the Python ignores and the binary checks | (a) for 0.1.17. (b) is a schema addition and belongs with `resume`'s port, when no Python reads the records |
| H7 | `runs search` compares by Unicode case folding. (a) A generated folding table held to the pinned Python; or (b) lower-casing, with the difference stated | (a) |
| H8 | The runs picker: the binary's numbered-row contract and native preview, instead of the Python's "the id is the first field of the chosen line" | yes: it is the rule every native picker follows |
| H9 | Subdivision: below | one release |

#### I. Reference and regression (step 0, tests and fixtures only, as for 2.4b)

Before any of it is ported, the Python's behaviour is written down, in closed worlds
with stand-ins for git, mise, hyperfine and fzf, and the commands that are run are
small programs of the test's own (the test Python printing and exiting):

- **Transcripts** of each command and failure: stdout, stderr, exit status, every
  program started with its arguments and directory, and the record and log left behind,
  with only a run's own id, times, duration, pid and host masked. Cases: start (exit 0,
  non-zero, a signal), output on both streams, binary output, no trailing newline, a
  reader of stdout that goes away, a missing program, a directory that is gone, an
  empty command, `--label`, arguments with spaces, quotes and a leading dash; rerun in
  the recorded directory; list with a query, `--failed`, `--json`, no records; show by
  id, prefix, `latest`, an ambiguous prefix, an id with a path in it; search (case
  folding, `--id`, undecodable bytes, long lines); bench run (exit 0, non-zero, hyperfine
  missing, `--runs 1`), list and compare (matching, each mismatch, `--allow-mismatch`,
  a record with no result, a record from each hyperfine).
- **Bytes**: a reference of `record.json` for each kind, for the writer (member order,
  floats, non-ASCII, the trailing newline), written by the Python.
- **Interoperability**: a record written by each program read by the other (`resume`'s
  reading included: its `--json` lists a Rust-written run as running, then as finished).
- **Interruption**: a run interrupted (the test signals **its own** child's process
  group, by a handle it holds) leaves `exit_code` 130, `status: finished`, the output so
  far and no process behind; a supervisor killed outright leaves `running`, shown as
  `interrupted`. A record with a live pid of another host is not running. On Windows the
  same through the system's own calls. No test signals anything it did not start.
- **Ordering**: the record before the child; nothing started when the record cannot be
  made; the final save on every path; two starts in the same instant get two records.
- **Cross-platform**: Linux and Windows in CI, natively, as now.

Marked `historical` where a decision above departs from the Python (H2, H3, H8), each
then asserted on its own, as in 2.4b.

#### J. Performance (after the implementation, released binaries, isolated)

What is native overhead and what is the workload are kept apart:

| Workload | What it shows |
|---|---|
| `ws runs list` over a scratch store of 200 records (none, then 200) | the store's reading; against 0.1.16 forwarding and the Python alone |
| `ws runs start -- true` against `true` alone | the overhead added to a command: the difference, and of that how much is the three git questions (measured with a stand-in git and with the real one in a scratch directory) |
| `ws runs show latest` on a 10 MiB log | streaming, to a pipe |
| `ws bench list` over 50 records | |
| `ws bench run` | **not timed**: its time is hyperfine's and the command's. Only its own start and finish around a stand-in hyperfine that exits at once |

Scratch state and home, stand-ins on PATH, `WS_NONINTERACTIVE=1`, a closed input, a
pipe and a deadline for every start, as the benchmark scripts already require.

#### K. Stages and boundaries

| Step | What | Release |
|---|---|---|
| 2.5 step 0 | the references of I: tests and fixtures only | none |
| 2.5 | `records`, `runs`, `bench` native; `NATIVE` gains both, `FORWARDED` loses them (it becomes `backup`, `debug`, `resume`, `services`); the Python keeps its two modules and branches | **0.1.17**, then its pin, then deployment on the three hosts and the owner's acceptance |
| 2.5c | repository only: `runs.py` and `bench.py` removed, their branch in `cli.py` with them, both names into `PORTED`. `history.py` **stays**, reduced to what `resume` calls (`records`, `running`, and what they need), until 2.6 | none |

Proposed as one release and not two: `bench` is 72 lines over the same store, and a
release that had the store and `runs` without it would leave a Python writer of records
beside a Rust one for no gain. In reviewable commits: the writer moved to `core`; the
store; `runs` read-only (`list`, `show`, `search`); `runs start` and `rerun`; the
picker; `bench`; the routing.

Not in 2.5: `resume` (2.6), which keeps reading the store through `history.py`; any
change to the record schema (H6); a lock (there is nothing shared to lock); a redesign
of the benchmark scripts; a process supervisor beyond the one child of D.

#### L. The owner's decisions and amendments (2026-12-13)

The owner approved the architecture and the target, 0.1.17. Where this section and the
text above differ, this section is what is to be built.

**The decisions.**

| # | Decided |
|---|---|
| H1 | The existing identifier format, a 48-bit suffix and exclusive directory creation, from the standard library. `RandomState` is not a contractual cryptographic randomness API and is not to be described as one; these identifiers are not security credentials; the exclusive `mkdir` is what makes a record unique. **Three creation attempts in total**, retrying only `AlreadyExists`; any other error is returned at once; an existing record directory is never reused |
| H2 | The native platform description, with legacy compatibility **conservatively**: the original strings stay in the records as they are; only the **recognised** legacy Python libc suffix is set aside, and only where a legacy record is compared with a native one: text after `-with-` is not stripped in general. A real difference of operating system, kernel, architecture or host is never hidden. Where a comparison rests on ignoring the interpreter's suffix it says so, and does not imply the two environments were identical. Host-name equivalence and the Windows platform string are measured on the three hosts in step 0 |
| H3 | Both hyperfine formats are read: the legacy top-level statistics and hyperfine 2.0's `summary.time_wall_clock`. Field names, units and number forms are established from real recorded outputs. `results[0]` is kept whole; existing records are not migrated and no statistic is made up. A measurement that is invalid, not finite or otherwise unusable is refused with a clear message; a zero baseline does not divide by zero. Where records of different hyperfine formats or versions are compared, the possible difference of method is said; the warning that this is not a significance test stays |
| H4 | `setsid` on Unix: the Python's separate session |
| H5 | `libc` as a direct, Unix-only dependency: its maintained declarations, no hand-declared signal structures |
| H6 | The record schema is kept; pid reuse and host-name limits are documented. **Required for stage 2.6:** design a stronger identity for the supervisor, compatible with the records that exist |
| H7 | The generated Unicode case-folding table, held to the pinned Python's. Lower-casing for `list`'s query and full case folding for `search` stay two different things |
| H8 | Numbered picker rows, native preview, validated selection |
| H9 | A separate reference PR; one release, 0.1.17, with `runs` and `bench`; then a repository-only cleanup |

**Persistence and failure ordering.** Paths, the identifier format, member order,
indentation, ASCII escaping, timestamp precision, the trailing newline, number forms and
Unix permissions are preserved, with the existing serializer and filesystem primitives
where practical. Moving shared JSON or path helpers must not change the accepted
workspace registry's behaviour: its regression suite is run. Then:

- The first save of the record and the exclusive creation of `output.log` both succeed
  before a workload is started. No workload starts twice.
- If `output.log` cannot be written or flushed once the workload is running, the journal
  failure is reported and the owned workload is safely stopped: it does not go on
  running unrecorded. A broken **stdout** pipe is a different thing: capture goes on
  into the log.
- A failed final save is visible. A non-zero child status is preserved; if the child
  succeeded and the required record could not be saved, the command returns non-zero,
  not success. The child's observed status is kept wherever it can be persisted
  faithfully.
- Incomplete record directories and interrupted records are documented. No automatic
  cleanup or repair of historical data.

**Process lifecycle.** The one-child model is accepted with its cancellation and cleanup
made explicit. This is not authorisation for a general-purpose supervisor: if closing a
containment gap needs substantial new machinery or a material change to how a normal
workload behaves, that decision is presented separately. The accepted Python
forwarding interrupt bridge is not touched.

- *Unix.* The separate session and the inherited stdin stay. Notification from the
  signal handler is signal-safe: no allocation, no lock, nothing complex in the
  handler. A blocking read of the output must not keep an interrupt from being
  handled. Interruption is handled during spawn, output streaming, waiting and
  finalisation. Signals go only to the process or group this invocation established;
  never to a recycled process identity or an unverified group. Five seconds of grace,
  then escalation where needed.
- *Windows.* The existing Job Object infrastructure where it suits, accounting for the
  race between spawning and assigning and for a failed assignment; a job assigned after
  the spawn is not claimed to hold descendants made before it. A console handler that
  merely discards interrupts is not reused where the supervisor must act on them.
  Successful completion, interruption, a failed wait and failed containment stay
  distinct. Background processes a workload leaves on purpose after completing
  normally are preserved where the existing behaviour permits them.
- *Both.* stdout and stderr are combined without changing their bytes. No deadlock when
  the child writes nothing, writes a great deal, or a descendant keeps an inherited
  pipe open; cancellation stays bounded even then. A process whose termination cannot
  be established is reported. Output already captured is kept. Records are finalised
  only with truthful status. Nothing is promised about SIGKILL, power loss or the like.
  Detached descendants are documented as a containment limit unless their termination
  is really established.

**Exit statuses and liveness.**

- A child ended by a Unix signal: the Python stores the **negative** signal number in
  `exit_code` and returns **128 plus** the number to the shell. Both are preserved, as
  two different things. A Ctrl-C the supervisor handled is recorded and returned as 130.
- Windows: full process exit codes are kept distinct from Unix signal-derived statuses;
  a non-zero result is never truncated to success.
- The recorded pid is the supervisor's.
- A pid that is invalid, zero, negative or out of range is refused **before** any
  operating-system call; a zero or negative value from a record is never passed to
  `kill`, not even with signal 0. Liveness is asked only for records that are running
  and of this host.
- Windows: an exited process is told from an active one through a proper handle and
  query; a process that really exited with the code `STILL_ACTIVE` is not taken for a
  running one; every handle is closed.
- What permission-denied and an indeterminate answer mean is documented. Pid reuse is
  tested as the known limit of the schema it is, not as proof of ownership.

**Rerun, records and the picker.**

- The recorded `argv` is a vector, never a rebuilt command line. Dropping one leading
  `--` belongs to parsing `runs start`: a recorded `argv` loses nothing on rerun.
- A record's members are validated before they are used to start anything: a malformed
  `argv`, a working directory that is not one, an argument that cannot be represented,
  are refused; a different command is never started in their place.
- Read-only commands meet damaged or incomplete records and logs without a panic and
  without writing. When a record is skipped, and when one asked for by name is refused,
  is defined.
- The picker accepts one offered, numbered row and an action it supports: Enter shows,
  Ctrl-R reruns. A malformed, multi-row or unoffered answer and an unexpected key are
  refused. The selected record's identity is kept: a record that has gone is not looked
  for again as a prefix or as `latest`. The native preview is confined to its scratch
  data and the offered record.
- No automated test starts a real recorded workload.

**`bench`.** hyperfine's shell-command semantics, the exact command argument, `--runs`
and `--warmup` are preserved. Numeric bounds and overflow are checked before a record
is made. A non-zero hyperfine exit never produces a successful result. If hyperfine
exits 0 and its export is missing, malformed or without the expected result, that is a
command-level failure: the observed exit status and the fact that no usable result was
recorded are both kept, and no misleading successful measurement is left. Interruption
and finalisation are established for `bench run` as for `runs start`. The benchmark
scripts keep their containment rules, with the narrow extension planned (G); and since
a `runs start` or `rerun` child is in a session of its own, ending the outer benchmark
process group is **not** containment of it: the isolated harness accounts for the
workloads it started by itself. The harness is not redesigned without a concrete
blocker presented for approval.

**Step 0, in addition to I.** Parser precedence, argument errors and help for every
form of `runs` and `bench`; exact bytes for binary output, mixed streams, a missing
final newline and Windows newlines; normal completion, a child ended by a signal and an
interrupt the supervisor handled, as three cases; a child that cannot be started, a log
that cannot be written, a final save that fails; cancelling a silent child and one whose
descendant holds the output pipe; a child that exits leaving a background process on
purpose; malformed, incomplete and foreign-host records; invalid pids; host-name
equivalence on WSL, RHEL and Windows; legacy and hyperfine 2.0 result records, malformed
exports and zero baselines; rerun's argument boundaries and a missing working directory;
the exact Unix permissions and record-creation rules; the Python `resume` reading a
record that is running and then finished.

Step 0 records what the **Python** does. Rust regressions and mixed Python and Rust
verification belong to the implementation. A behaviour that is unsafe or was decided
against is marked so in its record, not blessed as a requirement. No existing workspace
or earlier-stage fixture is changed. Every process a test starts is uniquely
identified and the test's own, with time and containment limits independent of what is
under test; nothing is ever ended by name or by command-line pattern. External tools
and project workloads are stand-ins: no live project command, no live session
operation, no automated live key press.

**Performance.** The workloads of J are accepted. Native storage and process-management
overhead are kept apart from git's start, the workload, terminal handling and
hyperfine's timing; outputs and state changes are shown equivalent before anything is
timed; `runs start` is timed only with a harmless, controlled workload in a fully
isolated world. No speculative optimisation, no change of output semantics, no relaxing
of persistence for a number. Released, cross-platform measurements come after
deployment.

**Boundary.** After this plan is merged and `main` verified: step 0 only, presented for
the owner's review and separate merge decision. No production Rust before the
references are accepted; no release, deployment or host configuration change. Stage 2.6
is not started. Still recorded and required: the registry lock after 2.6, the direct
passing of the selected project by native `resume`, and (H6) a stronger supervisor
identity designed in 2.6.

#### M. Step 0: the references (2026-12-13, presented in #236 for the owner's decision)

The Python's behaviour is on record (`tests/records_reference.rs` and its fixtures;
phase 2 evidence, "Stage 2.5, step 0"). No production Rust exists for 2.5 and none is
authorised until the references are accepted. What the references changed in what this
plan knew, each for the owner:

- **A record can hold text that is not Unicode** (an argument or directory that was not
  UTF-8: the Python writes `\udcXX`, and reruns it byte for byte). A strict JSON reader
  refuses the file. C and D do not say how the native store reads such a legacy record
  or what it writes for such an argument: to be decided before the store is written.
- **SIGTERM** is not spoken of in L. The Python does nothing with it (the record stays
  `running`, the workload goes on).
- **The legacy hyperfine format is known from hyperfine 1.20.0's source only**: no 1.x
  binary was run. `ws bench` was added with hyperfine already at 2.0.0, so no version of
  `ws` ever wrote a record its own `list` and `compare` could read; H3's "legacy"
  records exist only where an older hyperfine was on someone's PATH.
- **The libc suffix of a platform string is the interpreter's, not the host's** (two
  Pythons on one host say 2.34 and 2.42). The plan's earlier figure for WSL (2.42) was
  the second. H2's rule stands and matters more than was thought: two legacy records of
  one host can differ in that suffix alone.
- **Windows host names**: every form but the fully qualified one coincides on the
  owner's host (15 characters). The Python's name is
  `GetComputerNameExW(ComputerNamePhysicalDnsHostname)` (CPython's `socket.gethostname`
  on Windows, read in its source), and the native program asks for that form.
- **Interruption on Windows has no reference** (a console interrupt cannot be confined
  to a test's own process). Its tests are the implementation's, on a console of their
  own.
- Unmarked quirks that become requirements unless said otherwise are listed in the
  evidence ("For the owner's decision").

#### N. The owner's decisions on the references, and the implementation's terms (2026-12-13)

The owner accepted the references of step 0 (#236): the 17,541 parser cases, the 393
transcripts (Python 3.14 on Linux, 3.13 on Windows), the 39 records of bytes, the
recorded hyperfine 2.0 export and the constructed 1.x one, the measured host names and
platform strings, and the review's findings and limits. These decisions settle what M
left open, and stand beside L (and over it where they differ).

**1. Unicode.** Native record creation and execution use strict, faithfully
representable Unicode. A command argument, label or working directory that is not
Unicode is refused **before** a record is made or a workload started. An existing record
holding lone surrogates or other unrepresentable data is preserved byte for byte: never
repaired, rewritten, deleted or read lossily. A listing may skip an unreadable record
with a concise diagnostic on stderr; an explicit request for one fails clearly. A record
asked for that cannot be read never resolves to another record for a rerun: where
`latest` would silently become an older record because the newest cannot be
interpreted, the rerun refuses. Valid Unicode, legitimate JSON surrogate pairs for
supplementary characters included, is supported. `output.log` is not record metadata:
captured output stays arbitrary bytes, `show` streams it unchanged, and `search` keeps
its UTF-8 replacement. No surrogate-compatible parser and no alternative schema.

**2. SIGTERM.** The native Unix supervisor (and `bench run` where it applies) handles
SIGTERM: it starts no further workload, sends SIGTERM to the specifically owned child
or the process group it established, keeps the captured output, allows the same bounded
five seconds of grace, escalates only against an identity or group whose ownership is
still established, and records and returns **143** when it can finalise. A handled
SIGINT stays 130. A child ended by a signal on its own keeps the negative number in
`exit_code` and returns 128 plus the number. Interruption is accounted for before the
spawn, during it, while streaming, while waiting and during finalisation; repeated
signals never restart or extend the grace; a group leader once reaped is never assumed
to keep its number for later signalling. Where ownership, termination or containment
cannot be established, the supervisor says so and never claims every descendant gone.
Background processes left on purpose by a normal completion are kept: no tree is
destroyed as a side effect of success. SIGKILL, power loss, detached descendants and
other unhandled endings stay documented limits. A narrow command-recording supervisor,
not a process-management service.

**3. hyperfine.** The constructed 1.20.0 fixture is accepted, with its provenance
(`fixtures/phase2/records/PROVENANCE.md`); no older binary is downloaded or run. The
reader supports both forms (H3). For 2.0 it verifies the wall-clock metric and its unit
before reading numbers; missing or invalid statistics are never shown as timings; an
unavailable standard deviation may be shown as unavailable, never made up; the whole
`results[0]` is kept in the record.

**4. Historical quirks.** Kept: a list query matches the record's serialised JSON text
(member names and escaped Unicode included); Python's integer syntax for `--runs` and
`--warmup` (underscores, signs, surrounding whitespace), within validated bounds;
case-sensitive id matching; full Unicode case folding and universal newlines in
`search`; an interrupted record with no observed non-zero status is not among
`--failed`. Corrected: an empty filtered result says nothing matched, apart from there
being no runs; a `null` exit code is shown as `unknown`; a numeric or otherwise
malformed label (or other execution metadata) refuses a rerun before a record is made;
a pid is only a positive, representable JSON integer, and a Boolean, text, a fraction,
zero, a negative, missing or out-of-range value is rejected without calling the
operating system. Execution metadata is never coerced into another meaning; read-only
inspection stays robust against incomplete and malformed records.

**5. Windows interruption.** No historical reference, and none is to be got by sending
console interrupts into a shared console. The implementation's tests use a dedicated,
isolated console, controlled helpers and the test's own process handles where safe,
and verify cancellation, a failed Job Object assignment, output-pipe handling, full
unsigned exit codes and a normal completion that keeps descendants on purpose. The
supervisor must act on its own cancellation notification (a handler that merely
consumes the event is not enough). If an isolated console cannot be established safely,
that is presented for decision. Real console acceptance is the owner's; no key presses
on live shells or desktops.

**6. The harness**, corrected and confirmed in #236: the Python's liveness question for
fixture pids that are not the test's (0, -1, -4194304, 1) is intercepted, its exact
arguments recorded, and the answer marked as simulated; real questions go only to the
test's own processes (the numbers of the ended ones, its own child and each `ws` it
reaped, are checked to be unused on Linux before they are asked about, and the child's
handle is kept on Windows); output collection has its own bound and a failure on the way
out ends the test's child and tells its workloads to end; the unsupported machines
(root, an unusual umask, a process that ignores SIGINT, no `/proc` to tell) are refused by
name before anything is compared, never skipped quietly.

**7. Authorised after #236 is merged and `main` verified: the 2.5 implementation, for
0.1.17**, in reviewable commits: (1) shared JSON serialisation and the record store;
(2) record context and process liveness; (3) `runs list`, `show`, `search`; (4) the
narrow supervisor, `runs start` and `rerun`; (5) the numbered picker and native
preview; (6) `bench run`, `list`, `compare`; (7) native routing of `runs` and `bench`.
Production Python unchanged. Existing Rust infrastructure reused where practical; the
direct Unix-only `libc` dependency approved; the accepted registry behaviour preserved
when helpers are shared. No new record schema, registry lock, general supervisor or
benchmark-harness redesign.

**8. What the implementation demonstrates**: compatibility with the accepted records;
an assertion of its own for every approved difference; strict identifier creation and
collisions; persistence and failure ordering; truthful child and supervisor statuses;
bounded cancellation of silent children and children whose output a descendant holds;
SIGINT and SIGTERM; no silent journal loss; safe record selection and exact rerun
arguments; Windows-native process behaviour and full exit codes; mixed Python and Rust
records (the Python's `resume` seeing a Rust-written record running, then finished);
both hyperfine forms; the workspace, palette and dispatch suites unchanged. Independent
review on process ownership, signalling, output streaming, finalisation, Windows
containment and malformed records. Stand-ins and harmless test-owned workloads only;
the approved isolated workloads measured, without speculative optimisation. The
finished PR is presented for the owner's merge decision: no automatic merge, release,
pin, deployment or removal of the Python. Stage 2.6 is not started.

#### O. The owner's decisions on #237 (2026-12-14)

The owner reviewed #237 at `ec71fb81` and accepted the implementation, its seven
commits, the reference results, the five review rounds and the development measurements,
and decided the two questions it put, before 0.1.17 is released:

**1. What a command writes in its grace is logged.** After a handled signal the command's
output is still recorded (never shown) until it ends, within the existing five seconds
of grace and two of confirmation after a kill, which more output never extends; what the
reader had already taken is logged; a descendant that keeps the output open is not
waited for past those deadlines, and output collection cut short is said to be
incomplete; journal failures are handled as before; a stalled reader of stdout delays
nothing. An approved improvement over the Python's interruption, which kept nothing
after the signal: the native assertions say so (`records_reference.rs`,
`logs_its_last_words`), and the Python's recorded outputs are not rewritten.

**2. SIGHUP is handled on Unix** as SIGINT and SIGTERM are, through the same narrow
supervision: passed to the command's group (`bench run`: to hyperfine, whose own
workloads stay its to end, the documented limit), the same ownership checks, grace,
escalation and output rules, recorded and returned as 129. A SIGHUP ignored at start
stays ignored. The first handled signal decides the end; later ones do not extend it.
`runs start`, `runs rerun`, `bench run`. No Windows window-close, logoff or shutdown
handling. The history, corrected: the Python's `runs start` already ran the command in
a session of its own on Unix (`start_new_session=True`), so its isolation from the
terminal's SIGHUP is not new in the binary.

**3. Corrections enforcing what was already decided.** (A) A failed read of the
command's output is a failure, never the end of the output: what was read is kept, the
failure is said, a command still running is stopped as for a log that cannot be written,
and the statuses are truthful; tested through a failure made up in debug builds only.
(B) A store that cannot be listed is told from one that is not there; a record whose file
cannot be looked at is unreadable; a newer directory with a record's name and no
`record.json` is never stood in for by an older record when the newest is to be run
(`rerun latest` refuses); listings still pass over what they cannot read, and nothing is
repaired, removed or migrated. (C) `bench list` says when a run that exited 0 left no
usable result; `compare` refuses a record whose result sits beside a failed, unfinished
or erroneous end, and never gives a percentage that is not finite; the result object and
hyperfine's status are kept.

**4. Accepted limits.** The Windows job assignment after the start, and its simulated
failure in debug builds; the isolated console tests; whole unsigned exit codes. Kept:
what a successful command leaves running. Not claimed: detached descendants, process
groups that cannot be observed (a failed look through `/proc` is never "none left"),
SIGKILL, power loss. Benchmark workloads stay bounded and test-owned on their own: a
`runs start` workload's session is beyond the benchmark script's process group, and the
script's scratch-state and stand-in checks are safeguards, not a sandbox. No benchmark
infrastructure redesign.

**5–6. Then:** focused regressions, one focused independent review, native Linux and
Windows CI on the final code; the affected `runs start` measurement repeated only to
show the earlier 20 ms regression has not come back. Once those pass, #237 may be merged
and 0.1.17 published without another request; the release is verified (the merged
commit, immutability, both assets' attestations against the workflow and commit, each
archive holding only its executable, the released gate accepting the pin tree, a pin PR
changing only the version, the lock entries and the generated inventory, production-pin
and cold-install checks on every platform), and the pin PR is presented for the owner's
separate merge decision: no automatic pin merge or deployment. Not 2.5c, not 2.6; the
Python's `runs`, `bench` and `history` stay; no record schema, registry locking or
herdr-core configuration change. The 2.6 follow-ups (stronger process identity, running
resume's selected project directly) and the registry-locking follow-up after 2.6 remain.

#### P. Stage 2.5 accepted; 2.5c authorised (2026-12-15)

The owner accepted stage 2.5 and 0.1.17 on all three hosts after performing the 32 manual
checks themselves (evidence, "Stage 2.5 accepted"), and authorised 2.5c, repository only:
no release, pin, deployment or change to a release input; the production binary stays
0.1.17. Its terms:

1. **Audit first**, then remove `runs.py`, `bench.py`, their branch, the picker callbacks
   and preview helpers left without callers, the record writing, lookup and context helpers
   left without callers, and whatever else the removal makes redundant. `runs` and `bench`
   go into `PORTED`; `SUBCOMMANDS`, `COMPLETED`, `ROUTES` and the gate's expected structure
   stay; no Python fallback for either.
2. **`history.py` stays for `resume`**: `records("runs")`, `running(record)` and `root()`.
   No early port of `resume`, no abstraction only to ease its later removal; `resume`'s
   listing, JSON, discovery, recent, failed and running information, notes and openings
   unchanged.
3. **The pid rule of N.4 applies to `running`**: a positive, representable JSON integer
   before any question to the system; nothing coerced; never zero or a negative number to
   `kill`; the host check and the reading of a refusal kept; tests that an invalid pid
   reaches no system call. A malformed record is refused or passed over, said, not coerced.
   No stronger identity, no schema change (2.6's).
4. **Dispatch through `core.owned`**, unchanged: the starting binary's identity, the active
   pointer for old wrappers, exact argv, `WS_OUT`/`WS_SHELL`, exit and signal statuses, the
   depth bound, refusal by a binary too old, recovery by the update task; the interrupt
   bridge untouched. Released 0.1.17 accepts the tree, 0.1.16 refuses it; `resume`,
   `backup`, `services` and `debug` keep working.
5. **Records unchanged and protected**: the 17,541 parser lines, the 210 and 186
   transcripts, the 39 serialisation records, the hyperfine 2.0 export, the constructed
   legacy fixture and every earlier reference. Regeneration paths whose Python is gone are
   removed; live comparisons become frozen-record assertions; each removed live and Python
   test accounted for; a gap with no native holder gets a released-binary test or goes to
   the owner. Nothing re-blessed.
6. Independent review; the PR presented for the owner's separate merge decision, never
   merged automatically. 2.6 does not begin before 2.5c is accepted.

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
- **Required of native `resume` (the owner, 2026-12-13):** a row picked from its list is
  opened by passing the selected `Project` itself into the shared, validated workspace
  execution path (`plan::validate` on facts gathered for that project). No second lookup
  of the project by a word: that removes the window that exists while `resume` is Python
  and hands `ws open` a path or a session name for the binary to resolve again (stage
  2.4c's evidence).
- **Required follow-up once that deletion has removed the last Python writer of the
  workspace registry (the owner, 2026-12-11; a condition of phase 2's acceptance):**
  serialise the registry's read-modify-write transactions with an appropriate shared
  lock, and verify that concurrent writers lose nothing, before phase 2 is accepted.
  Until then the bounded optimistic retries and their fail-closed exhaustion stay as
  they are, and writers started together can lose entries (measured at 2.4b: the
  evidence, "Registry interoperability"). No lock protocol and no registry schema
  change before that point.

### 2.6: the plan (approved by the owner on 2026-12-15 with the decisions and amendments in M, which supersede the text of A to L where they differ; step 0a merged as #243; 2.6a's implementation, authorised in O, is #244 (0.1.18); the owner accepted it on 2026-12-15 subject to targeted corrections (mise's environment checked where restic is given it, the configuration's presence and TOML diagnostics, the owned directory held from its making, a failed interrupt handler an error), after which its merge and the 0.1.18 release are approved and the pin PR is for the owner's separate decision; #244 merged as `e9658820` and released as 0.1.18, pin #245 merged as `1d104c69` on the owner's approval, deployed on WSL, RHEL 8.10 and Windows on 2026-12-16 (evidence, "Stage 2.6a deployed") and the deployment accepted by the owner that day, the owner's manual acceptance passed (23 of 23 checks, the owner's own, 2026-12-16) and stage 2.6a accepted; step 0b authorised that day (P), presented as #247 and accepted by the owner with the decisions in Q, its merge approved; #247 merged as `a595548b` and `main` verified; 2.6b's implementation (0.1.19) is #248; the owner accepted it at `bf21b64e` except for two decisions (linked state directories allowed; `run_within`'s polling corrected in the PR), which were implemented, measured and reviewed (evidence, "Stage 2.6b: native `resume` and the supervisor identity"); #248 squash-merged as `7c4966da` on the owner's approval and released as 0.1.19, pin #249 merged as `11aeaf6b`, deployed on WSL, RHEL 8.10 and Windows on 2026-12-17 (evidence, "Stage 2.6b deployed"), and the deployment and 0.1.19 accepted by the owner; 2.6c authorised by the owner on that acceptance: the Python of all four removed (A: `resume.py`, `backup.py`, `workflows.py`, `workspace.py`, `history.py` and `ui.py`, the branches in `cli.py` and the `core` helpers whose callers went; all four in `PORTED`; the bridge kept), repository only, the live replays of the deleted Python removed from the Rust tests with every record frozen and the binary held to it, presented as #251, accepted by the owner on 2026-12-17 with four corrections, merged as `1c2c8fc7` on their approval and verified on `main` (evidence, "Stage 2.6c merged and verified"); the planning and reference phase of registry locking (2.6d) authorised then, its plan below ("2.6d: registry concurrency safety") and nothing of it implemented; 2.7 not begun)

The owner accepted stage 2.5c and authorised planning stage 2.6 (2026-12-15). They set its
terms: reuse the native infrastructure that already exists and build no parallel framework;
a project picked in `resume` goes straight into the validated open path; stronger
supervisor identity; preserve historical data; a step 0 reference PR before any
implementation; the approval boundaries through to 2.8. This section answers those terms.
What it says of the code is from reading it at `b94f58a8`. The few things observed on the
hosts were read-only, and are in the evidence ("Stage 2.6 planning: read-only
observations"); what is inferred is said to be. The decisions that are the owner's are in
L.

It supersedes the outline above where the two differ: `ws services` has no subcommands of
its own (everything after it goes to process-compose), and 2.5's Python was removed by
2.5c, not here.

#### A. What is left in Python, and who depends on it

`scripts/ws/wslib` has 1,229 lines. The binary forwards four commands to it
(`cli.rs` `FORWARDED`); nothing else in the repository runs them in Python (no task, hook,
configuration or dotfile; `actions.toml` names them as `ws …`, which reaches the binary).

| Module | Lines | Holds | Called by |
|---|---|---|---|
| `resume.py` | 168 | `main`, `rows`, `_runs`, `note_path`, `_open`, `_word_for`, `_open_picked` | `cli` |
| `backup.py` | 109 | `TEMPLATE`, `settings`, `restic`, `main` | `cli` |
| `workflows.py` | 54 | `main` (`services` and `debug`) | `cli` |
| `workspace.py` | 315 | `Project`, `session_name`, `toplevel`, `describe`, `discover`, `resolve`, `load_registry`, `remember`, `sessions`, `mux`, preferences; `hc_name` (no caller) | `resume`, `workflows` (`toplevel`) |
| `history.py` | 67 | `root`, `records`, `running`, `pid_of` | `resume` |
| `ui.py` | 87 | `fzf`, `Pick` (`resume`); `edit`, `editor_argv` (`backup config`); `choose` (no caller) | `resume`, `backup` |
| `core.py` | 339 | the bridge to the binary (`BINARY`, `BINARY_NATIVE`, `DEPTH`, `PORTED`, `UPDATE`, `MAX_DEPTH`, `pointer`, `owned`, `native`, the interrupt hold, `die`, `IS_WINDOWS`); helpers whose only callers are the modules above (`home`, `repo` with `WS_DIR`, `state_dir`, `config_dir`, `expand`, `tilde`, `which`, `run`, `mise_argv`, `atomic_write`, `private_dir`, `now_iso`, `paint` with `color_on`, `interactive`, `shell_join`); three with no caller at all (`read_bytes`, `stamp`, `OS`) | every module |
| `cli.py` | 89 | `route`, `SUBCOMMANDS`, `COMPLETED`, `ROUTES`, the hand-over and the branches for the four | `ws.py` |
| `ws.py` | 33 | the entry, its 3.6 check | shells from before stage 9.1 |

The programs these commands start, which are the dependencies to keep or stand in for:

| Command | Starts |
|---|---|
| `resume` | `git` (one `status` per project), `hc` or `zellij` (the sessions), `zoxide` (discovery, resolving a word), `fzf` (the picker), `pueue` (the queue); the binary for openings |
| `backup` | `mise -C <home> exec restic -- restic …`; the editor for `config` (`$VISUAL`, `$EDITOR`, else `hx`, `nvim`, `vim`, `vi`, `notepad`) |
| `services` | `mise exec process-compose -- process-compose …` (mise **not** pinned to the home: the project's environment) |
| `debug` | `rr` directly (from the system packages, not mise) |
| (`history`, Windows) | `tasklist` |

**The cleanup boundary.** Once the four are native, released, deployed and accepted, a
repository-only cleanup (C, "2.6c") deletes `resume.py`, `backup.py`, `workflows.py`,
`workspace.py`, `history.py` and `ui.py`, the branches in `cli.py`, and every `core`
helper whose callers have gone; it puts the four names in `PORTED`. It also takes out what
tests and checks those modules: the Python tests that import them (in
`scripts/ws/tests/test_commands.py`, `test_workspace.py`, `test_fzf.py` and
`test_wrappers.py`, each guarantee accounted for as in 2.5c), and their mentions in
`scripts/lib/ws-ported.sh`, `check-invariants.sh`, `test-ws-ported.sh`,
`test-ci-scope.sh`, `pyrightconfig.json`, `ws-bench.sh`/`.ps1` and `test-config-nu.sh` where
they name a module rather than a command. What stays is what stage 2.8 removes: `ws.py`,
`cli.py`'s route and hand-over, and `core.py`'s bridge, so that a shell from before stage
9.1 still reaches the binary. `SUBCOMMANDS` and `COMPLETED` keep every name. The binary's
`FORWARDED` is empty from the release that makes the last of the four native, so the
gate's forwarding-target check has nothing left to check (`checkrepo.rs:832`); stage 2.7
then removes the forwarding machinery itself (0.2.0).

**The registry writer that goes.** The only Python writer of `workspaces.json` is
`workspace.remember` (`workspace.py:158`), and its only caller is `ws resume --note`
(`resume.py:144`). It reads the registry leniently (`load_registry`: a damaged file reads
as empty), sets one entry and replaces the whole file: no look-again, no retry, no refusal.
**So today `ws resume --note` can replace a damaged registry with a single entry.** The
native writer (`registry.rs:292`) refuses a damaged, unknown-version or unknown-member
registry and never takes a name recorded for another directory. With native `resume`
deployed, no Python writes the registry; with 2.6c, no Python that could is left. The
registry-locking follow-up (C, "2.6d") then has one writer to serialise.

#### B. What the native code reuses, and the few pieces it adds

Reused as it is (`file:line` at `b94f58a8`):

- **Workspace.** `discover::discover` (`discover.rs:656`; the Python's order: zoxide,
  roots, the registry, linked worktrees, the checkout), `describe` (`:576`), `toplevel`
  (`:520`), `project_root` and the markers (`:548`, `:22`), `identity::of` and
  `session_name` (`identity.rs:303`, `:69`: the same names, so the same notes files and
  registry entries), `sessions::query` (`sessions.rs:192`, `Known` or `Unknown`),
  `sessions::mux` (`:48`), the resolver `ws open` uses (`open.rs:388`), `gather`
  (`open.rs:520`), `plan::validate` (`plan.rs:431`), `execute::carry_out` (`execute.rs:82`).
- **Registry.** `registry::load` (`registry.rs:261`) and `record` (`:350`).
- **Records.** `store::entries`, `readable`, `read_at` (`store.rs:234`, `:340`, `:311`), and
  `runs::running` with `live` (`runs.rs:117`, `live.rs`).
- **Processes.** `process::mise_argv` (`process.rs:16`: `mise -C <home> …`), `which`,
  `hand_over` (`:71`: exec on Unix; on Windows the Ctrl-C hand-off and the kill-on-close
  job), `exit_code` (128 plus the signal), `catalog::run_within` (`catalog.rs:864`: a
  bounded, captured run).
- **UI.** `ui::fzf_row` (`ui.rs:67`: numbered rows, only an offered row read back),
  `ui::edit` and `editor_argv` (`:433`, `:396`), `term::interactive` (`WS_NONINTERACTIVE`),
  `handback` (`WS_OUT`).
- **Files.** `paths::state_dir`, `config_dir`, `home`; `discover::expand`;
  `fs::private_dir`, `atomic_write`, `PRIVATE`, `fingerprint`; `core::json` (Python's
  `json.dumps` bytes).
- **Parsing.** The argparse procedure of `records/args.rs` (a table-driven engine with
  subcommands, `REMAINDER`, fixed 80-column help), held to the Python by recorded answers.
- **The pin guard.** As for `open`, `runs` and `bench`: each of the four answers `--help`
  and a usage error before the version-pin guard and without starting a tool, opening an
  editor or writing anything; everything else goes through the guard (`cli.rs:96-114`),
  as plan section 6 classifies them (they write state or act on the host).

Added, each a function in an existing module, not a framework:

1. `open::open_project(project, asked, prefs, open) -> ExitCode`: gather, validate,
   execute, hand back. `open::run` is changed to call it after choosing (a pure
   extraction, held by the 2.4b references), and `resume` calls it with the project it
   listed. This is the "shared validated native workspace execution path".
2. `process::run_and_wait(command) -> ExitCode`: `hand_over`'s Windows supervision, but it
   returns, for the two commands that must do something after the tool ends (`backup
   verify` removes its directory; `debug check` replays after recording). On Unix, while it
   waits, `ws` takes the interrupt with a handler that does nothing and puts the previous
   one back afterwards, as the Python bridge does (`core._hold_interrupt`). Never by
   ignoring it (`SIG_IGN`): an ignored interrupt is inherited by the child, which would then
   not be interrupted at all. The child receives it from the terminal and is never ended by
   `ws`; a test holds that the child is interrupted. (The records'
   supervisor in `records/supervise.rs` captures output through a pipe and is not for
   tools that need the terminal.)
3. `fs::remove_tree(path)`: removes a directory `ws` made, never following a link or
   junction inside it, making each directory writable (Unix: owner `rwx`; Windows: the
   read-only attribute cleared on what it removes) before removing its contents, and
   returning every path it could not remove. `Scratch`'s drop ignores errors and would
   leave a read-only restored tree behind silently, so `verify` and `debug check` use this.
4. The argparse engine moved from `records/args.rs` to `core/argparse.rs` unchanged (`runs`
   and `bench` stay held to their 17,541 recorded lines), with tables for `resume`,
   `backup` and `debug`. `services` keeps its hand-written help (the Python has no parser).
5. `workspace/notes.rs`: a note's path, read and atomic write.
6. A directory's identity (D): Unix device and inode from `std`; Windows
   `GetFileInformationByHandleEx` with `FileIdInfo` (volume serial and 128-bit file id), on
   a handle opened for the directory itself (`std`'s volume serial and file index accessors
   are unstable). Where `FileIdInfo` is not supported (FAT and exFAT, which removable
   drives often use), `GetFileInformationByHandle`'s volume serial and 64-bit file index
   instead; if neither can be read the pick is refused and the reason said (L8), so such a
   project can still be opened with `ws open`.
7. Supervisor identity in `records/live.rs` and the record writer (E).

Modules: `workspace/resume.rs` (with `notes.rs`), and `workflows/backup.rs`,
`workflows/services.rs`, `workflows/debug.rs`, as section 3 of this plan laid out. No new
crate: the Windows calls (`GetProcessTimes`, `GetCurrentProcess`,
`GetFileInformationByHandleEx`) are declared by hand, as `live.rs` and `context.rs` already
do theirs.

#### C. Order, and how the releases are divided

Recommended (decision L1). No two of these boundaries are merged: each release has its own
references, implementation, independent review, release, pin approval, deployment and
manual acceptance by the owner, and each cleanup follows an acceptance.

| Step | What | Boundary |
|---|---|---|
| 2.6 plan | this section | the owner's decisions |
| 2.6a step 0 | references for `services`, `debug`, `backup` (I) | the owner accepts them |
| 2.6a | the three, native; independent review | **0.1.18**: release, pin approval, deployment, the owner's acceptance. `FORWARDED` is then `["resume"]` |
| 2.6b step 0 | references for `resume` and for liveness (I) | the owner accepts them |
| 2.6b | `resume` native; supervisor identity in records (D, E); independent review | **0.1.19**: as above. `FORWARDED` is then empty |
| 2.6c | the Python of all four removed (A), repository only | the owner's merge |
| 2.6d | registry read-modify-write serialised by a lock; concurrent writers lose nothing; independent review | **0.1.20**: as above (a production change) |
| 2.7 | the binary forwards nothing | **0.2.0** |
| 2.8a, 2.8b | `ws.py` a notice, then gone | as section 2.8 |

Why two releases: the three thin commands have no open design questions and little risk;
`resume` carries the identity design, a possible record-schema extension and the workspace
execution path. Splitting lets the three be accepted without waiting on those decisions,
and keeps each review and each manual acceptance small. The cost is one more release,
deployment and acceptance. The alternative is the provisional single 0.1.18 with all four
and one step 0; the content of D to I is the same either way. Within each part the order
is smallest first: `debug`, `services`, `backup`; then `open_project`'s extraction, the
listing and JSON, notes, the picker and openings, then identity.

Rolling back: until 2.6c the Python still has all four, so 0.1.17 and 0.1.18 can run the
tree they were pinned with. After 2.6c a binary that forwards any of the four is refused
by the gate's forwarding-target check (as 0.1.16 is refused since 2.5c), and the way back
is the update.

#### D. Native `resume`

**What it does now** (`resume.py`), to be kept unless L says otherwise:

- Precedence: `--note` (on the named project, else the worktree around the current
  directory, else the directory), then an explicit project, then the list.
- An explicit project is `ws open [--cd] [--tab] -- <word>`: one resolution by `ws open`'s
  rules. Natively: `open::run` with that word, in the same process (no hand-over, no
  second lookup).
- The rows: every discovered project, plus the worktree (or directory) around each usable
  run record's `cwd`; for each, the runs whose `cwd` lies under it (by path components),
  the later of the registry's `opened` and the newest such run's `started` (text only),
  the note, `git -C <path> status --porcelain` within 3 s (dirty when it prints anything;
  a missing git or a time-out is clean), the session state (`hc ls --json` or `zellij
  list-sessions`), the newest related run with an exit code other than 0 or null, and the
  running ones. Sorted by that time, newest first, stably.
- `--json`: those rows as Python's `json.dumps(indent=2)` writes them (keys `path`,
  `label`, `session`, `branch`, `dirty`, `opened`, `note`, `failed_run`, `running`).
- Otherwise lines `path<TAB>label  branch[*]  session  opened  jobs=N  failed=ID|-
  note` (newlines in a note as spaces), or "No recent projects. Open one with ws open
  <path>."; then, when `pueue` is on PATH, a blank line, "Queued jobs (pueue):" and
  `pueue status` on the terminal within 5 s. With a terminal, fzf and no `--list`, the
  picker instead (prompt `resume>`, its header), and no queue.
- A pick: exactly one offered row, still a directory, opened. Cancelled: nothing, 0.
  Anything else: refused, 1, nothing opened.
- `--note TEXT`: resolved by the general resolver (an exact name, else a unique partial
  match, else a directory, else zoxide); none or several: "project not found or ambiguous;
  give its path", 2. Written as UTF-8 to `<state>/notes/<session>.txt` (directory 0700,
  file 0600, atomically; an empty note leaves an empty file), the registry's `opened`
  updated (`remember`), "Note saved for <label>".

**Where the rows come from natively.** Discovery reads the registry as `ws open` does
(unchanged). The `opened` column comes from `registry::load`; when it refuses the file
(damaged, unfamiliar), that is said once on stderr and the rows are listed without it (L9).
Run records come from `store::entries` and `readable`, which says on stderr each record it
passes over; the Python passed over unreadable records silently (recorded in step 0;
proposed to keep the native line, L9).

**The picked project, directly** (the owner's requirement, 2026-12-13): each row holds
the `Project` it was built from and the identity of its directory when listed (B6: device
and inode on Unix; volume serial and file id on Windows, read through the directory itself,
so a junction or link at that path gives its target's identity). A pick is the row's
number (`fzf_row`). Before anything is opened the directory is looked at again: still a
directory, the same identity; otherwise refused, nothing opened (L8); an identity that
cannot be read is a refusal too (unknown is not permission). Network paths do not arise:
`ws open` already opens only local-drive paths on Windows (`identity::windows_boundary`).
Then `open_project(&row.project, None, &prefs, &Open { cd, tab, .. })`: `gather` derives
the session from that project, `validate` decides, `carry_out` acts. No word, session name
or enclosing-root lookup is made, so stage 2.4c's window (`_word_for` naming the row, then
`ws open` resolving that word again) is gone, and so is `_word_for`'s refusal of a
directory inside another worktree whose name is not unique. Every guarantee of `validate`
and `carry_out` applies unchanged: a live session without a registry entry for this
directory is refused, herdr-core is addressed only by address, unknown is never
permission.

**Historical data.** Notes keep their paths (the same session names) and bytes; the
registry is read by `registry::load` and written only by `registry::record`, which never
rewrites a damaged or unfamiliar file (L9). Nothing converts or rewrites a note, a record
or the registry on reading.

**Where the Python was unsafe or fragile** (each recorded in step 0, decided in L): a note
that is not UTF-8, unreadable, or a directory stopped `resume` with a traceback; a damaged
registry read as empty, and `--note` then replaced it; any exit code but `0`, `0.0`,
`false` and null counted as a failure (`true`, `"0"`, `1.5`, `"abc"` included); a session
tool's failure read as "no sessions"; `--note` text that is not Unicode stopped it.

#### E. Supervisor identity

**What 0.1.17 records** (`runs.rs:494`): `pid` is the supervisor's own (`ws runs start`,
which waits for the command), written with `status: running` before the command starts.
Readers ask whether a process has that number on this host (`kill(pid, 0)`, or opening it
on Windows). A supervisor that died without finishing its record leaves a number the
system can give to anything, and the record then reads as running for as long as that
process lives (`live.rs:21-26`, the H6 limit). Liveness is only ever displayed: nothing is
refused or started because of it (`rerun` of a "running" record proceeds:
`rerun-of-one-that-is-running`). Bench records carry no pid and are not asked about; they
are unchanged.

**Proposed representation** (decision L3): one optional member, written by new binaries
when a record is made, of the supervisor itself:

    "supervisor": {"system": "linux", "boot": "<boot id>", "start": <ticks>}
    "supervisor": {"system": "windows", "start": <creation time>}

- Linux: `boot` is `/proc/sys/kernel/random/boot_id` (new at every boot, the same in every
  pid namespace); `start` is field 22 of `/proc/self/stat` (clock ticks since boot), read
  after the last `)` because the command's name may hold spaces and parentheses. Both are
  of the boot clock: a change to the wall clock does not move them. Observed read-only on
  WSL (kernel 6.6) and on RHEL 8.10 (kernel 4.18): the boot id is readable and the stat
  line has 52 fields (evidence).
- Windows: `start` is the creation time from `GetProcessTimes(GetCurrentProcess())`, a
  64-bit count of 100 ns since 1601, fixed for the process's life; no boot id is needed (a
  process after a reboot has a later creation time).
- Why one object: one new name at the top of the record; `system` makes a record read on
  another system of the same name (WSL and Windows share a host name) recognisable; old
  readers see one unknown member. The alternatives (two flat members; one opaque string)
  are equivalent in behaviour.

**Reading** (`live.rs`, for `runs list`, `show`, `search` and `resume` alike):

| The record | What is asked | Answer |
|---|---|---|
| `status` not `running`, or another host's name | nothing | as now |
| `supervisor` there, `system` this one's, well formed | Linux: read `/proc/<pid>/stat` (state and start in one read) and the boot id; Windows: open the process (limited query and synchronize), wait on it for no time and read its creation time through that one handle, closed on every path | **running** only when the boot and start (Windows: start) are the recorded ones and the process has not ended; otherwise **gone**. A Linux process shown as `Z` has ended only when no thread of it is left (`Threads:` at most 1, stage 2.5's lesson, M2); with threads left it is running, the start read again and required unchanged. Nothing it could read: **unknown** |
| `supervisor` there but of another system, or malformed (a member missing, of another kind, or a number out of range) | nothing | **unknown** (never coerced) |
| no `supervisor` (every record from before: the Python's and 0.1.17's) | whether a process has the pid (`/proc/<pid>` on Linux; the Windows query); and its start against the record's `started`, with two seconds' slack (both are whole seconds: `started` is cut to the second, Linux's boot time is in seconds) | none: **gone**. There and started no later than the record: **unverified** (L4), never running. There but started after the record: **unknown**, said as "a process started after this record has its number" |
| Permission denied (Windows error 5; an unreadable `/proc` entry) | | **unknown** (L5; 0.1.17 takes it as running, and so does the Python on Unix; the Python on Windows asks `tasklist`, which lists every user's processes) |

- A supervisor always starts before its record is written (`started` is stamped after its
  three git questions), and a process given its number later always starts after it. On
  Linux a process's start in wall time is the boot time plus its ticks, and the boot time
  moves when the wall clock is changed, so a clock set forward after the record can make a
  real supervisor look later: it then reads unknown, never running and never gone.
  Windows' creation time does not move.
- No signal is sent to any recorded process, not even signal 0: on Linux the answer is
  read from `/proc`, and `kill` is no longer called. Identification gives no permission to
  signal anything. (The binary is released for Linux and Windows only; a build for another
  Unix answers at most "unverified".)
- A process that ends between two reads is read as it was at the first; the next look sees
  it gone. On Windows the one handle held across the queries keeps the number from being
  reused in between. On Linux the state and the start come from one read of `stat`, and a
  second read where one is needed (the thread count) is checked against the first start.
- **This is evidence of identity, not proof (M2).** Boot and start are not unique by
  construction: the start is counted in clock ticks (100 a second on the hosts observed),
  so two processes can share one. A record from a pid namespace other than the reader's (a
  container, a sandbox, another WSL distribution sharing the state directory: all WSL
  distributions share one kernel and one boot id) names a number in that namespace; a
  process of the reader's with the same number that started in the same tick of the same
  boot would read as running. That is unlikely and possible, and is documented as a limit.
  The same holds for host names (two hosts of one name, WSL and Windows on one machine) and
  for the wall clock (the legacy comparison above). Nothing here is called infallible.
- Two machines of one name sharing a state directory (an unsupported arrangement: state is
  per host) read each other's records as of another boot: gone. Documented, not solved; no
  machine id is recorded (it is a stable identifier of the machine; L6).

**What is shown.** `runs list`, `show` and `search` show a running record's state as now:
`running` (now only when verified), `interrupted` (gone), `unknown`; and the new word
`unverified` (L4). `--failed` reads exit codes only and is unchanged. `resume`'s `running`
list (and `jobs=N`) holds verified runs only; `--json` gains a key `unverified` with the
others (an added key; L4).

**The accepted references this touches**, none of them rewritten:

- Eighteen accepted cases (36 transcripts, Linux and Windows) show a record from before
  whose pid is the test's own live process as `running`: `list`, `list-damaged`,
  `list-query-as-json-escapes-it`, `list-query-empty`, `no-action`, `show-running`, the
  eleven picker cases (`picker-an-answer-never-offered`, `-another-key`, `-cancel`,
  `-enter`, `-latest-never-offered`, `-list-at-a-terminal`, `-no-key-line`,
  `-nothing-matches`, `-rerun`, `-terminal-without-fzf`, `-two-rows`) and
  `resume-reads-the-runs` (its `running` list). Under L4 that word becomes `unverified`
  (and `resume`'s id moves to its `unverified` list). They stay held to their records with
  exactly that difference marked (`rust_expectation`), so every other byte is still held.
  (Found by reading every transcript for a computed state, not only the cases' names: the
  other cases built on the same worlds echo the record's own `status`, which does not
  change, and stay required as they are. Five `pid-*` cases also show `running`, for a
  value that is no pid; they are marked already, 2.5's decision N.4, and are unchanged.)
- The 93 transcripts that show a run record being written (78 of them `start` or `rerun`
  cases by name) would show the new member in a new record. The comparison checks the
  member's form and leaves it out before comparing: a relaxation of those comparisons, for
  that member only, which is the owner's to decide with the schema (L3).
- `held-running-then-finished` stays required as it is: its record is written by the new
  binary, verified, and reads `running` and then finished.
- L7's search change affects only new records (old ones have no member).

**Compatibility.** No record is rewritten. The released 0.1.17 reads a new record, keeps
and shows the unknown member and decides by pid alone, as it does now (a rollback is no
worse than today). The Python's `history.running` reads only `status`, `host` and `pid` and
ignores the member; it serves `resume` only until 2.6b is deployed. `runs list --json`
shows the stored record whole, the member included; `runs show` and `runs search` keep
their output as it is (no identity added to what a person reads), and `runs search` and
`runs list <words>` leave the member out of what they match (L7, M2).

**Tests** (step 0b and 2.6b): `/proc/<pid>/stat` read with names holding `) (` and spaces; a
record naming a live process of the test's own with the wrong start or boot: gone; the
right ones (a held `runs start`): running, then finished; a zombie supervisor: gone; each
malformed form: unknown, with no system question; another system's record: unknown; a
record from before with a live unrelated process: unverified, or unknown when it started
after the record; no `kill` call on any path (a seam, as `SurvivingHistory` does for the
Python); the released 0.1.17 and the Python reading new records (by pid, as before);
Windows: the creation time of the test's own child, an ended child, access denied through
a seam.

#### F. Native `backup`

Restic owns repositories, encryption, snapshots, backup and restore; `ws backup` only
builds its argument list from `backup.toml` and runs `mise -C <home> exec restic --
restic <options> <action>` on the terminal, returning its exit status.

**Kept:** the template's bytes and `config` (created 0600 in a 0700 directory only when
absent, then the editor, its status); the precedence (`repository` in the file, else
`RESTIC_REPOSITORY`; with neither and no `RESTIC_REPOSITORY_FILE`: "choose a repository
with ws backup config, or set RESTIC_REPOSITORY", 2); `--password-file` only from the file
(`~` expanded), otherwise restic's own variables, inherited and never read by `ws`;
`paths` and `exclude` arrays of text, checked; each action's argument list exactly (`run
[--dry-run]` with `--exclude` per pattern, `--` and the paths; `init`; `snapshots
[--json]`; `ls -- <snapshot>`; `check [--read-data]`; `restore --target <t> --overwrite
never --verify [--include …] -- <snapshot>` only into a new or empty directory; `verify`
into a new temporary directory with `--verify [--include …]`, the message on success, the
directory removed); the exit statuses (restic's; 2 for every refusal of its own).

**To be improved, not reproduced** (L11 to L15, L18 to L21):

- **A repository named in the file and in `RESTIC_REPOSITORY` (or `_FILE`).** The file wins
  silently today. Proposed: refused when both are set, naming the two sources and never
  their values (L11). The environment's sources are restic's repository variables,
  `RESTIC_REPOSITORY` and `RESTIC_REPOSITORY_FILE` as its documentation gives them (any
  other the pinned 0.20 has is found from its documentation in step 0; no real restic is
  run).
- **The repository in the argument list.** Today `--repo <repository>` is passed whenever
  the repository came from the file *or* from `RESTIC_REPOSITORY`, so a URL's user
  information is visible to every local user in the process list, as is the password
  file's path (not a secret). Proposed: the repository goes to restic in its environment
  (`RESTIC_REPOSITORY`, readable only by the same user), never in the argument list (L20).
  This changes the argument list, which is why it is a decision.
- **A relative path in `paths`** is resolved against wherever `ws backup run` is started.
  Proposed: refused (L12).
- **`restore --target`.** Today it is resolved through links before the emptiness check, so
  a link to an empty directory elsewhere restores there, and missing parents are left to
  restic (which creates them, by its documentation; not observed here). Proposed (L13): a target whose final component is a symbolic link, junction or
  other reparse point is refused; links further up the path are allowed (home directories
  are often links) and the resolved target is said before restic starts; when the target is
  absent its parent must exist and `ws` creates the target itself (0700, exclusively), so
  restic writes into a directory `ws` made, private unless restic applies the snapshot
  root's own mode (to be observed in step 0, with the real restic not run: from restic's
  documentation). An existing empty directory is still checked and then used: the race is
  narrowed, not removed; `--overwrite never` keeps restic from replacing anything that
  appears meanwhile.
- **`verify`'s temporary directory** (L14). Python's `tempfile` makes read-only entries
  writable and retries when it cleans up, so a read-only restored tree is removed today.
  The native removal is `fs::remove_tree` (B3), never `Scratch`'s silent drop: no link
  followed, every failure said with its path, the status then restic's or, if restic
  succeeded, 1. Tested with a restored tree of read-only files and directories (and the
  Windows read-only attribute). What it cannot cover: a termination, hang-up or kill of
  `ws` alone leaves the restored files where they are, and restic running (`ws` never ends
  the tool). The directory keeps the recognisable prefix `ws-restore-check-`; a later
  `verify` names any such directory of the user's that it finds, and deletes none.
  Restoring a whole snapshot into a temporary directory that is in memory (a `tmpfs`
  `/tmp`) can exhaust it; `--include` limits the restore. The location stays the system's
  temporary directory unless L14 says otherwise.
- **An interrupt** (L18). The Python's `subprocess.run`, on Ctrl-C, gives the tool a
  quarter of a second and then kills it (`subprocess.py` 3.14: with nothing captured,
  `wait` gives it `_sigint_wait_secs` = 0.25, then `run` calls `process.kill()`). Restic interrupted that
  way can leave its repository lock behind. Proposed: the interrupt is the tool's alone,
  `ws` waits for it to finish and returns its status, and never ends it.
- **Statuses** (L19). A tool ended by a signal: the Python returned the negative status,
  which the shell sees as 256 less the signal's number (247 for a kill); natively the
  shell sees 128 plus the number (137), as every other native command reports it. `mise`
  missing: the Python returned 127 and said nothing; natively "could not start mise", 127.
- **A configuration that cannot be read** (L21): the same status (2) and refusal; the TOML
  parser's wording differs from Python's (the binary reads TOML 1.1, the Python 1.0).

**Credentials.** `ws` never reads, prints or records a password, a password file's
contents, `RESTIC_PASSWORD*` or a repository's value; refusals name sources, not values.
In tests the stand-ins record which variables were present, never their values; the
worlds set sentinel values and assert they appear in no output of `ws`'s own and in no
recorded argument list. No test touches a real repository: stand-ins for `mise` and
`restic` only. A real-restic test is not proposed; if one is wanted, it is a separate
proposal with a disposable local repository made for it (L15).

#### G. Native `services`

process-compose owns the services. `ws services [args…]` runs `mise exec process-compose --
process-compose <connection> <args or "up">` in the worktree around the current directory
(or the directory), on the terminal, with its exit status. `mise` is not pinned to the home
here, so the project's own mise environment applies; that is kept.

- `-h`/`--help` as the first word only: the fixed text, 0, nothing started or made.
- The key: the first 12 hex digits of SHA-256 of the resolved directory as text (on
  Windows, as Python's `realpath` writes it: `discover::plain_windows_path`). The
  directory `<state>/services` (0700). Linux: `--use-uds --unix-socket <dir>/<key>.sock`;
  Windows: `--port $PC_PORT_NUM` or `20000 + key mod 30000`; both: `--log-file
  <dir>/<key>.log`. These identities, paths and port numbers are kept exactly: existing
  sockets, logs and ports stay where they are.
- An interrupt and statuses as for `backup` (L18, L19): today process-compose is killed a
  quarter of a second after Ctrl-C, which can leave the services it manages running with
  nothing controlling them; natively it is left to shut them down.
- Limits (L16, L17): a Unix socket path holds 107 bytes; with the default state directory
  that leaves 55 bytes for the home directory's path. That process-compose then fails to
  listen is inferred from that limit, not observed. Proposed: refused before starting,
  with the path's length named. Windows: 848 of the 30,000 ports lie in the system's
  default dynamic range (from 49152), and two of 50 projects share a port about 4% of the
  time; `PC_PORT_NUM` is the way out. No change is proposed to the formula. `PC_PORT_NUM`
  is passed as given today; proposed: checked as a port number. A directory whose path is
  not UTF-8 stopped the Python with a traceback; proposed: refused.

#### H. Native `debug`

rr owns recording, replay and traces; Linux only.

- Parsed as the Python's argparse does (`check|record|replay`, the rest as given). On
  Windows: "rr requires Linux; run ws debug on a Linux host", 2 (after parsing, so `--help`
  works there). Without `rr` on PATH: its message, 127.
- `check`: the banner; a new private temporary directory; `rr record -o <dir>/trace
  /usr/bin/true` with `_RR_TRACE_DIR=<dir>`, then, only if that succeeded, `rr replay -a
  <dir>/trace` with the same; the directory removed (`fs::remove_tree`); the status of the
  last step. On a host without hardware performance counters rr is expected to fail at the
  record with its own message (inferred from rr's documentation; step 0 records how `ws`
  passes on a failing record, with a stand-in). No existing trace store is touched.
- `record` and `replay`: one leading `--` dropped, the rest passed exactly; `record` with
  nothing to record: the usage, 2. `rr` on the terminal, in the current directory, its
  status. An interrupt and statuses as for `backup` (L18, L19): today rr is killed a
  quarter of a second after Ctrl-C, which can leave a trace unfinished.

#### I. References and regressions (step 0a, step 0b)

As for 2.4b and 2.5: a PR of tests, fixtures and documentation only, the Python's
behaviour recorded in isolated worlds with stand-ins, presented for the owner's
acceptance; then the native code held to every record or to a decision marked against it
(`.not_required(why)`). Nothing accepted before is changed; the new records are frozen by
digest tests from the start.

- **Harness first.** The worlds are extended, never relaxed: `RESTIC_*`, `PC_PORT_NUM`,
  `_RR_TRACE_DIR` and pueue's variables are removed from what a world inherits; a world
  for `backup`, `services` or `debug` must hold stand-ins for `mise`, `restic`,
  `process-compose`, `rr`, `pueue` and the editor with nothing of the machine's on `PATH`,
  checked before anything starts (as `refuse_unless_isolated` does for `open` and
  `resume`, which stays as it is). `wsfake` records argument lists, the working directory
  and named variables (presence only for secrets); a tab or newline inside an argument is
  recorded escaped (it is ambiguous today).
- **Parsers.** For `resume`, `backup` and `debug`: generated command lines (each option and
  subcommand, abbreviations, `--`, words beginning with `-`, repeated options, missing
  values) with the Python's answer for each (namespace or exit, stdout, stderr), as
  `records_args.json` is; the help texts at 80 columns; `services`'s help detection; that
  help and usage errors start nothing and write nothing.
- **`backup`.** Configuration absent, malformed, each wrong type, each precedence case of
  file and variables; each action's argument list, working directory and named variables;
  `paths` relative, missing, with links; `restore` into an absent, empty and non-empty
  directory, a file, a link to each, a dangling link, a missing parent, a junction
  (Windows); `verify` succeeding, failing, interrupted, and with a read-only restored tree:
  what is left; the editor for `config`; sentinel credentials never in `ws`'s output or a
  recorded argument list.
- **`services`.** Help forms; no arguments; arguments passed as given (spaces, `--`,
  options); inside a worktree, a linked worktree and no repository; the key, socket, log
  and port for chosen paths (Windows: the formula, `PC_PORT_NUM` valid and not); the
  directory's mode; exit statuses; a socket path at and beyond the limit.
- **`debug`.** Each action; `--`; `record` without a program; Windows refusal; `rr`
  missing; `check` with record failing, replay failing, both succeeding: the arguments,
  `_RR_TRACE_DIR`, the directory removed.
- **`resume`** (only in worlds closed off from the machine). The rows from chosen
  discoveries, registries (absent, damaged, with entries for gone directories), notes
  (absent, UTF-8, not UTF-8, unreadable, a directory), records (the Python's, 0.1.17's,
  malformed, unreadable), sessions (`hc`, `zellij`, failing, absent), git (clean, dirty,
  failing, slow, absent), pueue (absent, present, slow); `--json` bytes; the lines; the
  picker (a row, cancel, no match, an answer not offered, a directory gone or replaced
  between the list and the pick, its identity unreadable); explicit projects (exact,
  partial, ambiguous, a path, zoxide); `--cd`, `--tab` and what is handed back; `--note`
  (the file's bytes and mode, the registry's bytes after, a damaged registry, a name
  taken); what `ws open` was asked or what it did.
- **Liveness.** E's tests, and the records of every pid case kept as they are.
- **Interoperability.** Records, notes and registries written by the new binary read by
  the released 0.1.17 and by the Python that remains; those written by the Python and
  0.1.17 read by the new binary.
- **Interrupts and statuses.** A held stand-in that takes longer than a quarter of a second
  to finish after an interrupt, for `backup run`, `verify`, `services` and `debug record`:
  the record shows the Python killing it; natively it finishes and its status is returned.
  A stand-in ended by a signal, and each tool missing: the statuses and messages.

#### J. Performance (after implementation, released binaries, isolated)

As in 2.5: `hyperfine -N --input null --output pipe`, scratch worlds, stand-ins named by
`--stand-ins`, the Python, the forwarding release and the new release compared, each
tool's own cost measured alone and subtracted.

- `resume --json` and `--list` with 10, 100 and 500 projects and 0, 200 and 2,000 run
  records; git a stand-in that answers at once, and separately a real `git status` in a
  scratch repository, to separate `ws` from git (today one `git status` per project, in
  sequence).
- `backup snapshots` with `mise` and `restic` stand-ins; `services` with `mise` and
  `process-compose` stand-ins; `debug record -- true` with an `rr` stand-in (Linux).
- What is reported is `ws`'s own time and its responsiveness; no optimisation is part of
  this stage (the serial `git status` is noted, not changed).

#### K. Documentation and checks that move with the commands

README's sections on resume, backups, services and debugging (and its note that `ws
resume` reads `projects.toml` as TOML 1.0, which ends with 2.6b); `CLAUDE.md`'s ws
invariants; `actions.toml` needs no change (it names `ws …`); completion (`complete.rs`'s
word lists, held by the phase 2 records); `cli.rs` `NATIVE`, `FORWARDED`, the usage text,
and the guard (B); `core.PORTED` at 2.6c; the gate's tests in `checkrepo.rs` that use
`services` as their forwarded example are re-pointed when it has none.

#### L. Decisions asked of the owner

| | Decision | Proposed |
|---|---|---|
| L1 | Releases | two: 0.1.18 (`services`, `debug`, `backup`), 0.1.19 (`resume`, identity); or one 0.1.18 |
| L2 | Step 0 | two PRs (0a before 2.6a, 0b before 2.6b); or one for all four |
| L3 | Record schema | the optional `supervisor` member of E, written by new binaries only; in the 93 accepted transcripts that show a record written, the member's form checked and the member left out of the comparison |
| L4 | A record from before with its pid alive | `unverified`, never `running`, in `runs list`, `show` and `search`; out of `resume`'s `running` list and `jobs=N`, in a new `unverified` key of its JSON; the 18 accepted cases (36 transcripts) this touches marked, not rewritten |
| L5 | Permission denied when asking | unknown (0.1.17 and the Python on Unix: running) |
| L6 | Host identity | the host name and the `system` member; no machine id recorded |
| L7 | The new member and search | left out of what `runs search` and `list <words>` match; shown whole by `list --json` (M2: `show` and `search` output unchanged) |
| L8 | `resume`: a picked directory replaced (another directory, same path) since the list, or its identity unreadable | refused, nothing opened |
| L9 | `resume`: a note not UTF-8, unreadable or a directory; a damaged registry; a session tool failing; unreadable records | the row shown without it, a line on stderr, never a traceback; `--note` with a damaged registry: the note is written, the registry is not, both said, exit 1 |
| L10 | `resume`: what counts as a failed run | an exit code that is a JSON integer other than 0 (today anything but `0`, `0.0`, `false` and null: `true`, `"0"`, `1.5`, `"abc"` included) |
| L11 | `backup`: repository set in both the file and the environment | refused, naming the two sources |
| L12 | `backup`: relative `paths` | refused |
| L13 | `backup restore`: link or reparse-point targets; an absent target | the final component refused; `ws` creates an absent target (parent must exist, 0700) |
| L14 | `backup verify`: cleanup, leftovers, location | as in F; the system's temporary directory |
| L15 | A real-restic integration test | none now |
| L16 | `services`: socket path beyond 107 bytes; `PC_PORT_NUM` not a port; a non-UTF-8 path | refused before process-compose starts; refused; refused |
| L17 | `services`: Windows port formula | unchanged; documented |
| L18 | Interrupts of restic, process-compose and rr | left to the tool, waited for, never killed (today: killed after 0.25 s) |
| L19 | Statuses: a tool ended by a signal; a tool missing | 128 plus the signal (today 256 less it); "could not start", 127 (today silent) |
| L20 | `backup`: the repository's value | given to restic in its environment, never in the argument list |
| L21 | `backup`: the wording of a configuration error | the native parser's, status 2 as now |
| L22 | 2.6d | its own release after 2.6c, before 2.7 |

#### M. The owner's decisions and amendments (2026-12-15)

The owner accepted stage 2.5c as complete at `b94f58a8`, reviewed #242 at `a7051538` and
approved the architecture with these decisions and amendments. Where they differ from A to
L, these hold.

**M1. Releases (L1, L2, L22): approved.** 2.6a (`services`, `debug`, `backup`; 0.1.18),
2.6b (`resume`, supervisor identity; 0.1.19), 2.6c (repository-only cleanup), 2.6d
(registry concurrency safety; 0.1.20), 2.7 (0.2.0), 2.8. Every executable release keeps its
own reference acceptance, implementation review, merge approval, release verification,
separate pin approval, deployment and owner-operated acceptance. The Python implementations
stay until 2.6c. Two reference PRs, one for each implementation release.

**M2. Supervisor identity (L3 to L7): approved, with these safeguards.**

- The optional `supervisor` member of E: Linux, the boot identity and the process's start
  ticks; Windows, its creation time. The `host` and `pid` members stay. Bench records are
  unchanged. A historical record is never rewritten.
- When the identity cannot be collected at `runs start`, none is made up. The diagnostic
  and a conservative classification for that case are defined and tested in 2.6b (to be
  proposed there: the record written without the member, the reason said, and the run read
  as one without identity, never better than unverified).
- A record that has the member, with any part of it malformed, missing or unreadable, is
  never read as verified running.
- The 93 transcript comparisons that check the new member's form and leave only it out,
  comparing the rest of the historical content: approved. The status changes in the 18
  historical cases and 36 transcripts: approved, marked as changed expectations, the
  fixtures not rewritten.
- L4: `unverified` for a live legacy pid without enough identity, out of the verified
  running lists and `jobs=N`; the `unverified` key in native `resume`'s JSON.
- L5: permission denied, or anything indeterminate, is unknown.
- L6: the per-host state model; no stable machine identifier.
- Corrected in E: boot identity and start ticks are not a uniqueness guarantee across pid
  namespaces, and Linux's start has finite resolution. Namespace, shared-state, host-name
  and clock limits are documented as they are; the identity is never called infallible.
- A Linux process whose thread-group leader is a zombie has not necessarily ended: stage
  2.5's thread-group lesson holds (`Threads:`), and the classification is tested.
- Linux identity and state are read consistently. On Windows one process handle, with the
  access it needs, serves the identity and the termination queries, and is closed on every
  path.
- No signal is ever sent to a recorded pid, signal zero included. The identity is not
  extended into process control.
- L7: the identity is left out of ordinary text matching. `runs list --json` stays faithful
  to the whole stored record; `runs show` and `runs search` keep their output contracts and
  gain no identity in what a person reads (the full record is available as JSON).
- The released 0.1.17's interoperability and the surviving Python's are verified.

**M3. Native `resume` (L8 to L10).**

- L8: approved. The selected `Project` goes through the shared validated open path; never
  back into a search word, a session name or an enclosing-root lookup. A selected directory
  that has changed, vanished or cannot be read is refused. Identifier reuse is accounted
  for: keeping a handle on the directory for the picker's life, or adding to the file-system
  identity where supported, is to be considered; no claim is made that comparing device and
  inode (or volume and file id) removes every replacement race. On Windows the local-drive
  boundary is checked before the directory's identity is probed, so no network access is
  introduced that the workspace boundary refuses. `ws open`'s guarantees stay, and its
  reference suite stays whole after `open_project` is extracted.
- L9: approved: an unreadable note, a damaged registry, a failed session query and an
  unreadable record each degrade the listing, are said on stderr, leave the bytes as they
  are, and invent no successful observation. A session state that is unknown is never taken
  for "no session". Writing a note, amended: a registry already known to be damaged or
  incompatible is refused before the note or the registry is touched; the resolved project
  and its identity are validated before writing; if the note is saved and the registry
  update then fails unexpectedly, the partial outcome is said and the status is nonzero;
  no automatic rollback, and the two files are not presented as one transaction. Every
  workspace execution protection stays.
- L10: approved: a failed run has a valid JSON integer exit code other than zero, within
  what a process status can be. No Boolean, text or fraction is coerced.

**M4. `backup` (L11 to L15, L20, L21).**

- L11: approved: refused when more than one effective repository source is configured,
  conflicting non-empty environment sources included. The sources (`RESTIC_REPOSITORY`,
  `RESTIC_REPOSITORY_FILE` and any other) and how restic treats an absent and an empty one
  are established from the pinned restic 0.20's documentation in step 0. Diagnostics name
  sources, never values.
- L12: approved: a relative path, after the supported `~` expansion, is refused.
- L13: approved: a final component that is a symbolic link, a dangling link, a junction or
  another reparse point is refused. A missing target needs an existing parent and is
  created exclusively, private on Unix; an existing one must be a plain, empty directory.
  Validated before and after resolution where it matters (trailing separators, Windows
  extended forms, intermediate links). `--overwrite never` and `--verify` stay. The
  target's identity is checked again immediately before restic starts; the remaining
  pathname race is documented (`--overwrite never` does not establish that the destination
  is the directory intended). A failed restore's target and partial contents are never
  removed automatically.
- L14: approved: `verify` stays in the system's temporary directory, in a directory created
  exclusively with established ownership. The removal refuses a replaced root; never
  follows a link, junction or other reparse point; changes no permission or attribute of
  anything outside the tree it owns, through hard links included; treats read-only entries
  conservatively; says every failure and every location kept; keeps restic's nonzero status,
  and when restic succeeded but the cleanup failed, returns nonzero; never deletes an
  earlier `verify` directory because of its prefix. Cleanup happens only after restic has
  definitely finished; what an abrupt end of `ws` itself leaves is documented. If these
  need substantial machinery, the specific blocker is presented instead of a general
  file-system sandbox.
- L15: no real-restic integration test now; controlled stand-ins.
- L20: approved: the effective repository goes to restic in its environment, never in the
  argument list. Environment variables are not described as inaccessible to other
  processes: this lowers exposure and does not guarantee secrecy. No persistent environment
  is changed; no repository value, password, password file's contents or credential-bearing
  argument is logged. Reference cases use explicitly fake sentinel credentials and
  sanitised observations, recording whether a credential would have appeared in an
  argument list, never a credential.
- L21: approved: the native TOML diagnostics, status 2. The template and the TOML
  semantics supported are kept; accepted differences between TOML 1.0 and 1.1 are
  documented.

**M5. `services` (L16, L17): every proposed validation approved.** The project hash, socket
names, log paths and Windows port formula stay exactly. The whole Unix socket path is
checked in bytes, with its terminator, before process-compose starts. A directory whose
identity cannot be represented is refused. `PC_PORT_NUM` must be an explicit valid port; its
treatment of empty values, whitespace, signs and leading zeros is defined. No port is
changed silently to resolve a collision; that deterministic ports do not guarantee
collision-free services is documented. The project's own mise environment and the exact
forwarded arguments stay. No real service lifecycle operation in tests.

**M6. Delegated tools (L18, L19).**

- L18: approved: graceful interruption is left to restic, process-compose and rr; the
  quarter-second kill is not reproduced. The terminal delivers the interrupt; the parent
  keeps a handler that lets it go on waiting, and never uses `SIG_IGN` in a way that changes
  what the child inherits. The parent also knows whether a cancellation happened, for the
  workflows of several steps: `debug check` never starts `rr replay` after `rr record` was
  cancelled, even if the interrupted record exited 0. The command's status and its
  diagnostic for a cancellation are defined truthfully, keeping the tool's own status where
  it means something; no later step starts after a cancellation. `backup verify` and `debug
  check` clean up only after the tool has definitely finished. Windows Job Object handling
  is reviewed explicitly: no kill-on-close that contradicts this policy; ordinary console
  interruption, the parent's termination, a failed wait and an abrupt shutdown are told
  apart. The records' supervisor is not reused for its signal handling: these tools have
  their own terminal semantics and own their lifecycles. No unconditional time-out or
  forced termination of a real delegated tool; a tool that does not answer an interrupt can
  keep the command open, and that is documented. Automated tests still have their own
  deadlines and containment, with test-owned stand-ins only.
- L19: approved: 128 plus the signal for a Unix signal; a Windows exit code kept whole; a
  diagnostic and 127 for a missing program. The missing-rr guidance and the Windows refusal
  stay.

**M7. Step 0.** The proposed isolation is approved, the inherited restic, process-compose,
rr and pueue settings that could reach real resources removed. Every external program's
resolution, the editor's included, is validated before anything starts. Scratch
directories are uniquely owned; stand-ins are controlled. Step 0a records the Python's
`services`, `debug` and `backup`: the proposed parser cases, exact argument boundaries,
which variables are present, the working directory, configuration templates, permissions,
target validation, interruption and cleanup. What was observed is kept apart from what is
inferred from documentation. Historical defects are recorded and not blessed as native
requirements. No historical unsafe operation is reproduced against a real repository,
service, trace store or unrelated location. Interruption references use bounded stand-ins;
no automated live-console interaction. Every accepted fixture stays unchanged.

**M8. Performance: the workloads approved.** For `resume`, 10, 100 and 500 projects with
growing record counts, without making the whole matrix needlessly expensive. External-tool
and git costs are reported separately; subtracting independently measured means is an
estimate, not a measurement of the native overhead. The serial git queries, the record
association and file-system access are not optimised during the migration without a shown
correctness or performance blocker. Measurements stay isolated, with stand-ins where they
apply.

**M9. What is authorised now.** These decisions recorded in #242; once its documentation
passes its checks, #242 may be merged, and then main verified: still declared and pinned at
0.1.17, the released 0.1.17 accepting it, no production release input changed, release
state `duplicate`. After that, **step 0a only**: test infrastructure, reference fixtures for
`services`, `debug` and `backup`, tests, documentation, and the relevant read-only host
observations, presented as its own PR for the owner's separate merge decision. Not
authorised: production Rust, step 0b, native `resume`, the supervisor identity's
implementation, registry locking, 2.7; any release, pin, deployment or host configuration
change.

#### N. Step 0a: the references (2026-12-15, presented in #243 for the owner's decision)

What the Python's `services`, `debug` and `backup` do, on record before any of them is
ported (evidence, "Stage 2.6a, step 0"): 122 cases, 110 transcripts on Linux and 86 on
Windows (`tests/tools_reference.rs`, `fixtures/phase2/tools_reference/`), and the outcomes
of the Python's own parsers of `backup` and `debug` for 11,080 command lines
(`fixtures/phase2/tools_args.json`). Tests, fixtures and documentation only: no
production Rust, no release input.

The harness (M7): worlds never inherit restic's, process-compose's, rr's or pueue's
settings; `backup`, `services` and `debug` are refused before anything starts unless every
program they could start, the editor named by `VISUAL` or `EDITOR` included, is the world's
or nothing (`refuse_unless_isolated`, extended; for `open` and `resume` only tightened);
worlds are made exclusively; `wsfake` escapes arguments, records a credential's presence and
never its value, makes the read-only tree (and hard links) a restore leaves inside its own
world only, and on Windows can ignore Ctrl-C; the generic helpers of `records_reference.rs`
moved unchanged to `support/transcript.rs`. Interrupts are recorded on Linux (the test's own
workload, a process group of the test's) and on Windows (a console of the test's own with no
window); terminations and hang-ups of `ws` alone on Linux; no person's console is driven.

Every record that departs from one of the owner's decisions says so in its header (`not a
native requirement`, with the decision: L11 to L14, L16, L18 to L21; L20 found from the
recorded arguments), and every behaviour the owner has yet to decide is marked `for the
owner to decide` (an empty `repository` in the file; a trailing separator, the `\\?\` form
and a link higher up a restore target; read-only entries in `verify`'s removal; the system's
error wording; what an abrupt end of `ws` leaves). What the plan says of restic,
process-compose and rr themselves is from their documentation and source, not observed, and
is said to be. On the owner's acceptance the unmarked records are the requirement for
2.6a's implementation; all are frozen by digest.

#### O. The owner's decisions on the references, and 2.6a's terms (2026-12-15)

The owner reviewed #243 at `279cbf1c` and accepted the step 0a strategy, the 122 cases,
196 transcripts, 11,080 parser lines, their provenance and every resolved review finding.
These decide the questions the references left open (11 cases: 10 Linux and 5 Windows
transcripts), and they are recorded against those cases: the headers' classification only;
no observed output is rewritten.

1. **An empty repository** in `backup.toml` is absent, not a source (as the Python and
   restic's empty variables have it). An empty value, in the file or the environment,
   establishes no source; exactly one non-empty effective source is required; several are
   refused; a value of only whitespace is neither trimmed nor taken as absent; a wrong type
   stays an error; diagnostics name sources, never values. The environment hand-over (L20)
   stays.
2. **Restore targets.** (A) A trailing separator is accepted: removed for validation where
   that keeps the path's identity and root, never a way round the refusal of a link as the
   final component (tested with directories and links). (B) An extended or device
   namespace form given by the person is refused, never translated into another
   destination; told apart from canonical forms ws itself meets in resolving a path. (C) A
   link or junction higher up the path is accepted when the resolved destination can be
   represented and its identity established; a relative `--target` stays accepted, from
   the working directory (the refusal of relative paths is of `backup.toml`'s `paths`);
   the final component is a plain directory or absent; the original and resolved
   destination are checked again just before restic starts. Kept: an existing directory
   empty; a missing one made exclusively, its parent existing, private on Unix;
   `--overwrite never`; `--verify`; nothing removed after a failed restore. The resolved
   destination is said, without credentials. The remaining pathname races are documented;
   this is not a sandbox.
3. **`verify`'s cleanup.** Permissions or attributes change only where needed to remove an
   entry of the invocation's own tree, and only where no external object can be affected.
   Unix: files unlinked without changing their permissions; an owned directory made
   traversable and writable only where needed; never a file's mode because it is
   read-only; no link followed. Windows: no junction or other reparse point followed; a
   read-only attribute cleared only where needed and only when its identity and link count
   show no external hard-linked object would change; otherwise the entry is kept and the
   failure said. Both: the root's identity established when made, cleanup refused if it was
   replaced, no unverified directory traversed, unexpected or unsafe entries kept, every
   kept path and failure said, a nonzero tool status kept, nonzero when restic succeeded
   but cleanup failed; never an older `verify` directory by its prefix; only after restic
   has definitely ended. No general sandbox: a blocker is presented instead. Native
   regressions show an external hard-linked file's contents, permissions and attributes
   unchanged.
4. **Wording.** The native operating-system and parser wording is accepted; the Python's
   `OSError` text, errno formatting and temporary names are not requirements. The refusal,
   its relevant information, its order and status 2 are. No secret in a message,
   including one from parsing a credential-bearing configuration. Approved help and usage
   texts stay exact.
5. **Interrupts and abrupt ends.** The delegation policy (L18) is confirmed. A waiting
   parent that observes Ctrl-C keeps the tool's nonzero status, and returns 130 if the tool
   returned 0 after the observed cancellation; `debug check` starts no replay after an
   observed cancellation, even if the record returned 0; an owned directory may be removed
   after a cancellation once the tool has definitely ended. `ws` ended alone: no forced end
   of a surviving tool, no cleanup while the tool may use the directory, partial restore or
   trace directories kept, their location said where it still can be, no recovery by a
   later run. Where a single-step Unix hand-over replaces `ws` with the tool by exec, a
   signal to that pid reaches the tool: documented. Where a parent remains, a signal to the
   parent alone and a terminal's signal to the foreground group stay distinct. Windows Job
   Object policy reviewed: no kill-on-close against this policy. SIGKILL, host shutdown and
   a vanished terminal are documented limits. No SIGHUP or SIGTERM process-tree supervisor
   for these commands. Automated interruption tests stay bounded, isolated and test-owned.
6. **`PC_PORT_NUM`.** Absent: the formula. Present: only ASCII decimal digits, a port from
   1 to 65535; empty, whitespace, signs, zero, other text and overflow refused; leading
   zeros accepted; the valid value passed exactly as given. Hash, socket names, log paths
   and the formula kept. The excluded Windows ranges are evidence that the formula does not
   promise a free port; `PC_PORT_NUM` is documented as the override; no port is changed,
   scanned for or reserved. The native Unix socket bound is tested directly, at exactly 107
   path bytes and beyond, with no live socket.
7. **The worktree incident.** The owner inspected #243's changed files and accepted the
   restored state, without authorising in retrospect either the deletion or the
   restoration. The permanent rule stands: an accidental destructive operation is followed
   by stopping, preserving evidence and reporting, before any corrective change. A fixture
   search is scoped to the intended directory, and read-only listing is kept apart from any
   deletion. Accepted records stay immutable.
8. **Acceptance and merge.** The decisions are recorded against the cases; #243 may be
   merged once its checks pass; then main verified (0.1.17 declared and pinned, the released
   0.1.17 accepting it, no release input changed, no earlier fixture changed, release state
   `duplicate`). No release, deployment or host change.
9. **2.6a's implementation (0.1.18), authorised after the merge is verified,** in this
   order: the shared parser and a narrowly scoped delegated-tool execution; `debug`;
   `services`; `backup` with target validation and the temporary tree's cleanup; the three
   routed natively. The production Python unchanged; established Rust reused; no new crate
   or parallel framework; every accepted guarantee kept; the parser extraction held to all
   accepted parser records; a native assertion for every approved departure.
10. **What it must show,** besides the plan and the references: exact argv, working
    directory and environment; no credential in `ws`'s diagnostics or recorded arguments;
    every approved repository-source combination; refusal before a tool starts where
    validation fails; restore-target identity and link checks; exclusive creation of a
    missing target; read-only and hard-linked restored files handled safely; a partial
    restore kept after failure; cleanup failures reported; interruption without a premature
    forced end; cancellation stopping `debug check`'s later steps; Linux and Windows
    statuses; service identities and ports kept; compatibility with 0.1.17's tree and the
    Python `resume`; help and usage starting no tool. Stand-ins and bounded test-owned
    workloads only; no real repository, service, recording, trace or session. An
    independent review on filesystem ownership, credentials, process lifecycle, path
    validation, parser compatibility and the delegated tools' safety; only the approved
    isolated measurements. The PR presented for the owner's separate merge decision; never
    merged, released, pinned or deployed automatically.
11. **Boundaries.** No Python command removed; no step 0b, native `resume`, supervisor
    identity, registry locking or 2.7. The release and acceptance boundaries of #242 stand.

#### P. Step 0b: the references (2026-12-16, presented for the owner's decision)

The owner accepted stage 2.6a (23 of 23 manual checks, the owner's own) and authorised step
0b: the references for native `resume` and the supervisor identity (sections D, E and I,
with M's decisions), for the eventual 0.1.19. Tests, fixtures and documentation only (the
evidence has the counts, digests and findings: "Stage 2.6b, step 0").

- **`resume`** (`tests/resume_reference.rs`): the Python's `resume` reached through this
  tree's binary (0.1.18's release inputs), which forwards it and is handed `ws open` back,
  in closed worlds; an observation seam where a case needs one (a person at a terminal, the
  liveness question watched default-deny, steps between the pick and its use). Departures
  from L4, L5, L8, L9, L10 and M3 are marked; the transitional double resolution (2.4c) is
  marked and is not a native requirement (M3: the selected project passes straight into the
  validated open; every opening pick is marked, and what `ws open` was handed is on record);
  eleven behaviours the decisions do not settle are marked for the owner, each with a
  proposal.
- **The parser** (`resume_args.json`): argparse's answer for 1,476 command lines.
- **The supervisor identity** (`tests/identity_reference.rs`): what the binary (this tree's
  build, and the released 0.1.17 and 0.1.18 by SHA-256) and the Python's reader do with
  records whose supervisor is live, ended, a zombie, a leader with a thread left, named with
  `) (`, another host's, with each malformed pid and `started`; and with constructed records
  carrying the approved `supervisor` member, well formed, of another boot, start or system,
  and malformed. Only the test's own processes are asked about (or, by the binary on Linux, a
  number above `PID_MAX_LIMIT`), checked before any reader starts; the Python's question is
  watched default-deny on both systems (`os.kill`, `tasklist`); actual and
  simulated observations are said apart. Every reader leaves every record byte for byte as it
  was; 0.1.17 reads the member as 0.1.18 does (keeps it, decides by the pid). Each departure
  from E and M2 is marked with the approved classification.
- **Proposed native expectations** (for 2.6b's implementation; nothing accepted is
  rewritten): each unmarked `resume` record held as it is, except one approved added key
  (`unverified`, L4) in each `--json` row; each marked record replaced by an assertion of the
  decided behaviour; the transitional record held only in what is opened, not in the word.
  The 18 cases (36 transcripts) of E: only the computed word changes, every other byte held;
  the 93: only the `supervisor` member, its form checked exactly, left out. Both re-derived
  from the accepted corpus by a stated rule and pinned
  (`the_accepted_corpus_is_as_plan_e_counts_it`): both counts are E's, and no other accepted
  suite is affected.
- **Asked of the owner** (evidence, "For the owner to decide"): six questions of the
  identity, among them a conflict inside E (its text gives the 18 cases `unverified`, its
  reading table gives a live pid whose process started after the record `unknown`, which is
  what those fixtures hold), and eleven of `resume`.

#### Q. The owner's decisions on step 0b, and 2.6b's terms (2026-12-16)

The owner reviewed #247 at `1ef53cdf` (with the evidence, the decision marks, `records/live.rs`,
the workspace registry and the dependencies) and accepted the references (evidence, "The
owner's decisions on the references"). The decisions, which supersede P's proposals where they
differ:

1. **Supervisor identity.**
   - (A) A malformed or absent legacy pid is `unknown`, not `interrupted`: it does not show that
     the supervisor ended. Validation stays strict (a positive JSON integer the system can hold;
     nothing coerced) and no question is asked for it. The 14 accepted `pid-*` cases change
     expectation, their fixtures not rewritten. A valid number shown not to exist stays
     `interrupted`, told apart from malformed metadata.
   - (B) A legacy record with a live pid and a `started` absent, malformed or unparseable is
     `unknown`. Times are parsed with chrono (the existing dependency); none is guessed from an
     id, the file system or anything else. A valid identity needs no legacy comparison.
   - (C) The `supervisor` object is validated strictly: a member unexpected, duplicated,
     missing, malformed or unsupported makes the identity `unknown`, never a fall back to
     pid-only `running` or `unverified`. Unknown top-level members are kept as the record
     policy has it.
   - (D) A number beyond what can be carried (`1e400`): the general record parser is not
     changed. The unreadable-record handling stays (bytes kept, a short diagnostic, passed
     over in listings, an explicit request refused, never another record run in its place); no
     new numeric representation. A representable number of the wrong type or range inside
     `supervisor` is `unknown`.
   - (E) E's reading table prevails over its earlier description of the 18 cases. A legacy
     pid seen alive is `unverified` when `started` is valid and the process's creation is
     compatible with it (two seconds' slack); `unknown` when it started later than that, or
     when time information is missing or indeterminate. A later start is not called proof of
     reuse on Linux (the wall clock can move). The 18 cases (36 transcripts) and this step's
     `running-jobs` become `unknown`. In `resume`: `running` and `jobs=N` hold verified live
     supervisors only; `unverified` only genuinely unverified legacy records; unknown records
     are in neither (their uncertainty said where it matters), and no further JSON field is
     added. Separate native tests cover genuine `unverified` cases with compatible times; no
     accepted fixture's time is changed to get a classification.
   - (F) A zombie with no live thread left is `interrupted`, its number allocated or not; a
     zombie leader with live threads is classified by the identity and legacy-time policy; an
     inaccessible or inconsistent thread-group observation is `unknown`. The leader's state
     alone does not show the process ended; identity is read and checked again consistently
     where several observations are needed.
2. **Identity, implementation safeguards.** The approved representation (Linux `{"system":
   "linux", "boot", "start"}`, Windows `{"system": "windows", "start"}`) is of `ws`'s own
   recording supervisor, not its workload. If collecting it fails unexpectedly on a supported
   host, the run is still recorded, a diagnostic is said and `"supervisor": null` is written as
   the explicit "unavailable" marker, read `unknown` while the record says running (the member
   is not left out: that would read the new record as a legacy one). That is the only other
   form; no schema version. Successful collection writes exactly the approved object; nothing
   is made up. Finished records keep their statuses; bench records are unchanged; no recorded
   pid is signalled, signal zero included. Linux reads `/proc` only; Windows keeps one
   non-inherited handle across the creation-time and termination queries, closed on every path,
   and tells a process that returned 259 from a live one. Permission denied and indeterminate
   stay conservative. The limits (pid namespaces, host names, boot identity, clock changes,
   time resolution, unsupported shared state) are documented. No process control; the accepted
   supervisor is not redesigned.
3. **`resume` activity times.** Times are parsed with chrono (RFC 3339 with offsets; the
   historical and native forms) and compared by instant, the original text shown and nothing
   rewritten. A project's time is the latest valid related run `started` or valid registry
   `opened`; malformed or missing ones outrank no valid one, a malformed nonempty one is said
   once; projects with no valid time follow the dated ones; equal instants keep discovery's
   order. The failed-run choice keeps the record-id order. Tests: equal instants in different
   offsets, fractional seconds, invalid text, missing times, an id order against its valid
   time, stable ties. No new dependency.
4. **Registry association.** An entry counts only for the directory it identifies (the existing
   path-identity and workspace-ownership rules): a matching session name alone establishes
   nothing, gives no time and no permission to attach. The refusal of a name another
   directory holds stays; nothing is repaired or rewritten while listing; bytes kept.
5. **Git.** A successful status: empty stdout clean, else dirty. A failed, timed-out, missing or
   otherwise indeterminate one: unknown, whatever stdout held. JSON keeps `dirty`: `false`,
   `true`, or `null` for unknown (no new field); the lines keep `*` and show `?` for unknown;
   the failure said on stderr once, no traceback; no made-up status for a project that is no
   git repository. The 3-second bound and the captured execution stay; no parallel git, no
   performance work.
6. **Notes.** (A) Read with universal newlines (`\r\n` and `\r` as `\n`), bytes never changed,
   Unicode kept. (B) A note that is a link, junction or other reparse point is not followed:
   refused for reading (said; the project listed without it); a write refuses an existing linked
   note; the notes directory and the path's components are checked so a linked notes directory
   cannot send a write elsewhere; nothing linked is changed or removed; private modes and the
   atomic write stay. (C) An empty note is kept as an empty file. (D) A note for the home is
   kept; the home is not added to discovery. (E) A note argument that cannot be represented:
   status 2 before the notes directory, the note or the registry is touched; no lossy
   conversion. (F) M3's ordering stays: the project, the note's destination and the registry
   validated before either file changes; a damaged or incompatible registry refused without
   writing the note; identity collisions refused; a partial outcome said if the note was saved
   and the registry update then failed; no rollback. Registry locking stays 2.6d's.
7. **Configuration and queued jobs.** A `projects.toml` that cannot be read is said once an
   invocation (the existing preferences reader). pueue keeps its 5-second bound; a time-out, a
   failure to run or a nonzero status is reported as it is (output kept where it helps), the
   listing still shown; read-only and bounded, no queued workload ended or controlled.
8. **Workspace execution.** The picked `Project` passes into the shared validated open,
   never back into a word, path, session-name or enclosing-root lookup: `open_project`
   extracted and reused with every `ws open` guarantee. A non-inherited handle on the directory
   is kept over the picker's life where practical; before running, the directory is checked
   again (on Windows the local-drive boundary first). Refused: a vanished or replaced
   directory, one whose identity cannot be established, an inaccessible or unsearchable one,
   a malformed, multiple or unoffered answer, a session whose ownership cannot be established.
   The closed-directory case is refused before any terminal or session is made; tests show
   the order, not only the status. Pathname races are documented, not called a sandbox.
   Explicit projects and `--cd`, `--tab`, `WS_OUT` keep their behaviour.
9. **References and comparisons.** Every accepted fixture byte and digest stays. Approved
   narrow adjustments: the 18 cases (36 transcripts) `unknown`; the malformed-pid cases; the
   `supervisor` member in the 93 record-writing transcripts, validated (while the test still
   owns and can safely observe the supervisor; never by asking about a reaped or possibly
   reused pid; through a seam or captured during its life) and then alone excluded; the
   `unverified` key; the nullable `dirty`; chronological activity order; note-link refusal; the
   other approved departures. Every departure has a meaningful native assertion; no accepted
   fixture regenerated.
10. **Stage 2.5's `tasklist` correction** accepted: the answers stay historical observations;
    the earlier evidence carries the correction; no transcript rewritten. On Windows PATH
    isolation alone is never relied on where the system's search order can bypass it.
11. **Merge of #247** approved once its checks pass, then `main` verified (0.1.18 declared and
    pinned, the released 0.1.18 accepting it, no release input changed, every earlier fixture
    unchanged, release state `duplicate`). No release or deployment.
12. **2.6b's implementation (0.1.19), authorised after that verification**, in reviewable steps
    (reordered where dependencies need it): the shared validated `open_project`, held to the
    workspace references; native `resume` parsing, discovery, activity association, list and
    JSON; notes and registry-safe persistence; the picker and direct execution of the selected
    project; supervisor identity collection and conservative liveness; verified and unverified
    information in `resume`, `runs list`, `show` and `search`; native routing, `resume` out of
    `FORWARDED`. Existing infrastructure and dependencies only; no new framework or crate; the
    production Python unchanged.
13. **What it must show:** the accepted parser and execution references; a native assertion for
    every departure; the selected project run without double resolution; refusal before side
    effects; note and registry failure ordering; real Linux and Windows identity observations of
    test-owned processes only (legacy, malformed, inaccessible, terminated, zombie, live-thread
    cases); no recorded pid signalled; strict `supervisor` validation; new records readable by
    the released 0.1.17 and 0.1.18 and the surviving Python; historical record bytes and bench
    records unchanged; every existing regression suite; `FORWARDED` empty, its machinery kept
    until 2.7. An independent review (workspace identity, file-system ownership, note
    persistence, process identity, liveness, record interoperability, regressions); the
    approved isolated `resume` measurements with growing project and record counts, git and
    session costs apart where practical, no speculative optimisation. The PR presented for the
    owner's separate merge decision; never merged, released, pinned or deployed automatically.
14. **Boundaries.** 2.6c, registry locking, 2.7 and 2.8 not begun; every remaining Python kept
    until its cleanup; no real session, automated key press, real backup, service operation or
    production record-store change; every permanent safety and evidence rule applies to every
    agent and reviewer.

### 2.6d: registry concurrency safety, the plan (accepted by the owner on 2026-12-18 with the decisions and amendments in L, and merged as #252 (`e16375a4`); the implementation, 0.1.20, is #253, accepted by the owner with two corrections and merged as `f427c9b1` on their approval, released as `ws-v0.1.20` and pinned by #254 (`5417459b`) on their approval; deployment and the manual acceptance prepared and awaiting the owner's approval)

The owner accepted stage 2.6c on 2026-12-17, approved #251's merge (merged as `1c2c8fc7` and
verified: evidence, "Stage 2.6c merged and verified") and authorised the planning and
reference phase of registry concurrency safety, targeting 0.1.20, with no production
implementation. This section is that plan. What it says of the code is from reading it at
`1c2c8fc7`, whose release inputs are those of `ws-v0.1.19`. What 0.1.19 does under
concurrency is in the evidence ("Stage 2.6d: the 0.1.19 concurrency reference"), with what
was measured kept apart from what is proposed as a future assertion. The decisions that are
the owner's are in J.

#### A. The defect in 0.1.19

**One writer function, two routes.** Every write of `workspaces.json` is
`registry::record_also_at` (`registry.rs:307`): read the file whole (or refuse it), ask the
caller's `check`, `remember` the entry, prepare the bytes, write and flush a temporary file,
look at the file once more (its fingerprint), rename. A look that finds the file changed
starts again from a fresh read, three times at most (`ATTEMPTS`). It is reached by:

- `ws open`, and every opening `ws resume` makes of a picked row (both through
  `open::open_project`, `open.rs:706`): the executor's `record` (`execute.rs:115`), the
  first change of every plan, through `Host::record` to `registry::record` on the
  **configured** path (`registry::file()`: `paths::state_dir()` joined with
  `workspaces.json`).
- `ws resume --note` (`notes::save`, `notes.rs:399`): the registry is checked before
  anything is written, then `persist` (`notes.rs:364`) makes the notes directory, writes
  the note and then the registry entry, all in the **established** state directory (where
  the configured one resolves, the owner's decision on #248).

Readers (`open::gather`'s `registry::load`, `resume`'s rows, the note's pre-check) never
write, and an atomic rename means they always read a whole file.

**What goes wrong.** The look before the rename is not a lock (`registry.rs:24`, said since
2.4b). Two writers that both look before either renames both rename, and the last wins:
the other's change is gone, although its process said it was recorded and went on. The
reference (`tests/registry_race_reference.rs`) reproduces each form deterministically, with a
writer held between its look and its rename while the released 0.1.19 runs to completion:

1. **A lost entry.** For `--cd` and `--tab` that is a "last opened" time or a whole entry.
   For an open that made a session it is worse than 2.4b's estimate: the next `ws open` of
   that project finds a live session that nothing records as its own and refuses it
   (`plan::not_ours`, `plan.rs:653`) until the person re-records or ends it.
2. **A name given to another directory.** The rule that a name recorded for another
   directory is never taken over holds within one transaction and not across a race: a
   claim for the same name by another directory, written in the window, replaces this one.
3. **A note under another directory's name.** `--note` validates the name, writes
   `notes/<name>.txt`, and records the name; a competing claim written in the window leaves
   the note standing under a name the registry gives to another directory.
4. **A lost update of an existing entry**, and a lost creation (two writers that find no
   registry both create one).

Forms 1 and 4 need only two writers at once. Forms 2 and 3 need two directories with one
session name: a name is the first 24 characters of the cleaned label and 24 bits of a hash of
the resolved path (`identity.rs:69`), so that takes a collision between two projects of the
same label, or an entry something other than `ws` wrote. They are rare; under the lock they
cost nothing to prevent.

How often, measured in 2.4b on Linux with writers started in the same instant: 11 of 40 and
27 of 60 entries lost (2 and 4 at once; earlier runs 14 of 40 and 33 of 60). Measured again
on 0.1.19 for this plan, with `ws open --cd` itself as the writer: 1 to 8 of 20 (2 at once)
and 9 to 22 of about 40 (4 at once), the higher counts with the tests' default parallel
threads and this tree's debug build (the evidence gives each run's conditions; the counts are
illustrations, not a rate). Nothing else is wrong: the file is always whole, a damaged or
unknown registry is never rewritten, and nothing is in the file that no writer wrote. One
more thing was found: a writer replacing the file continuously starves 0.1.19's, whose three
looks then mostly fail: of the opens started meanwhile, 51 to 61 of 56 to 68 gave up in
single-thread runs and 25 of 38 in a parallel one, safely (status 1, nothing changed). Under
the lock a writer that locks waits instead (but see D on fairness).

#### B. The recommended mechanism

**An exclusive lock, taken with the standard library's `File::try_lock`, on a dedicated
lock file that is never removed (`workspaces.lock`, in the established state directory),
held by every writer for its whole read-modify-write and released by the system when the
file is closed or the process ends; waited for within a bound, and never written without.**

Why this one:

- **Already in use, no new dependency.** The baseline store takes `baseline.lock` this way
  (`store.rs:505`), and `File::try_lock` is in the pinned std (1.100.1). The standard library
  documents it as `flock(LOCK_EX | LOCK_NB)` on Unix and `LockFileEx` with
  `LOCKFILE_EXCLUSIVE_LOCK | LOCKFILE_FAIL_IMMEDIATELY` on Windows. A probe in scratch on WSL
  (ext4, std only, its own directory; evidence) showed the lock in `/proc/locks` as `FLOCK
  ADVISORY WRITE`.
- **Released by the system, so nothing is ever stale.** Unix: when the last descriptor of the
  open file closes, at exit or death (the probe: a holder ended through its handle by
  `SIGKILL` let go at once). Windows: when the handle closes or the process ends, though
  "the time it takes for the operating system to unlock these locks depends upon available
  system resources" (Microsoft's `LockFileEx` page), which the bounded wait absorbs.
- **Not inherited.** std opens files close-on-exec and handles non-inheritable. The probe: a
  child started while the lock was held did not have the file open, and the lock passed on
  as soon as the parent let go while the child still ran. On Windows a child that did
  inherit a handle "is not granted access to the locked region" (same page).
- **A second take in the same process does not pass.** "No other file handle to this file,
  in this or any other process, may acquire another lock" (std's `try_lock`); the probe and
  Microsoft's page say the same. So a nested take on a second handle would time out, never
  succeed unseen. Taking the same handle twice is unspecified in std ("including the
  possibility that it will deadlock"), so the guard never takes its own handle again. On a
  Linux NFS mount `flock` is emulated "as fcntl(2) byte-range locks on the entire file"
  (flock(2)); how a second take, or another descriptor's close, behaves there within one
  process is not documented and not verified (H, J10). As a precaution on every Unix, the
  lock file is opened once per take and never again while it is held.

Rejected: locking `workspaces.json` itself (the owner excluded it: every write replaces it,
so a lock would be on the file that was there); locking the state directory (no `LockFileEx`
on a directory); a lock made by `mkdir` or `O_EXCL` (it outlives a crashed holder and needs
stale-lock removal, which the owner excluded); a lock in `XDG_RUNTIME_DIR` or the temporary
directory (not tied to the registry's directory, so aliases of the state directory could
miss each other); `fcntl` byte-range locks (released when any descriptor of the file in the
process closes; std does not offer them); a crate such as `fs2` or `fd-lock` (nothing the
standard library lacks here).

Reused as it is: `registry`'s reading, refusals, `remember`, bytes, and `fs::atomic_write_if`;
`notes::established_state` and `still_established` (moved where both routes reach them);
`core::owned::Identity` (`owned.rs:67`: device and inode, or the volume and 128-bit file id
through a handle) for the identity checks. New: one small module for the lock, about 150
lines with its tests: `take(<configured state directory>)` gives a guard, and the registry is
written only by a method of the guard, which derives the registry's path from the directory
it locked (so a guard for one directory cannot write another's). `record_at` and
`record_also_at` stay, as wrappers that take the guard in the file's directory and write
through it (refusing a file not named `workspaces.json`, which the guard's path would
otherwise silently replace), so their callers (`wsstore`, the tests) keep compiling; `--note` takes the guard
itself, to hold it across the note (E). Within the registry module a write without the lock
does not compile; `fs::atomic_write_if` stays a public function, as it is for other files.

#### C. The lock file: location, lifetime, ownership

- **Where.** `<established state directory>/workspaces.lock`: the directory the configured
  state directory resolves to, links and junctions followed (#248's rule, as `--note` uses
  today). It is beside the registry it guards, on the same file system.
- **Made** when first needed (open or create, never truncate; 0600 on Unix, the directory's
  access rules on Windows, as `fs.rs` says of every file). **Never** written (empty: on
  Windows an exclusive range also denies reading and writing its bytes), renamed, replaced
  or removed, not as stale, not on failure, not by a rollback. A lock file there while no
  `ws` runs is normal and means nothing.
- **Opened** for reading and writing (std leaves `try_lock` unspecified on a handle not open
  for writing; `LockFileEx` needs read or write access), without following a link at its
  last component (Unix `O_NOFOLLOW | O_NONBLOCK | O_NOCTTY`, close-on-exec from std; Windows
  `FILE_FLAG_OPEN_REPARSE_POINT`) and, on Windows, shared for reading and writing but not
  deletion, so nothing can delete or rename it while it is held. Through that handle it must
  be a plain file (not a link, junction or other reparse point, directory, pipe or device),
  or it is refused and left as it is. On Unix it is opened once per take and never again
  while held (a precaution: B, H).
- **Owned** by one transaction of one process. The guard is a value of the function that
  takes it, released (unlocked, then closed) on every return; it is never stored, returned
  past the transaction or held while a program is started. A process takes it at most once
  at a time: a debug-build assertion catches a nested take in tests.
- **Older binaries** (0.1.19 and before) ignore it; it is harmless to them and to a rollback.
  The fingerprint look stays (D) for any writer that does not lock.
- **Compatibility is sequential interoperability** (the owner's amendment, L): 0.1.19 and
  0.1.20 each read and write what the other wrote, one after the other, in either order (the
  registry's format and bytes do not change; 0.1.19 ignores the lock file). Writers of mixed
  versions at the same time are outside the lock's guarantee: a 0.1.19 writer takes no lock,
  so its races with a 0.1.20 writer are 0.1.19's, narrowed by the look and not ended.
  **Deployment precondition:** no older `ws` writer is in flight when 0.1.20 becomes the
  pointer (no 0.1.19 `ws open` or `ws resume --note` still running; a person's open shells
  are no obstacle, since every `ws` they start afterwards is the pointer's); and no rollback
  to 0.1.19 while a 0.1.20 writer runs.

#### D. Taking it: the bound, the checks, the errors

`try_lock` is tried every 25 ms until a deadline of 10 s (J1). Once held, two checks, and
the lock is let go if either fails:

1. the lock file's path still names the file locked (Unix: `lstat` and `fstat` agree on
   device and inode; Windows: the path opened again without following, and its identity is
   the handle's; Windows opens a second handle for this, which does not affect the first's
   lock there). If not (it was removed or replaced meanwhile), it is opened and taken again,
   within the same deadline. That opening makes a lock file only where something else removed
   the last one; `ws` never removes, recreates or breaks one itself, and a lock file that is
   there is never treated as stale;
2. the configured state directory still leads to the same directory: its **file-system
   identity** (`core::owned::Identity`: device and inode, or the volume and file id through a
   handle), taken when it was established, compared with the identity of what the configured
   path leads to now (Unix: the followed `stat`; Windows: `owned::followed_directory`), not
   only the equality of two canonical path strings (the owner's amendment, L). The same
   comparison replaces the string comparison of `--note`'s `still_established` today. If it
   differs, the transaction is refused: a state directory re-pointed or replaced during a
   write is not followed to its new place. The residual path-based races of F remain.

| Situation | What `ws` does | It says |
|---|---|---|
| Another `ws` holds it past the deadline | refuses; nothing written, made, started or handed back | that another `ws` has been updating the registry for 10 s (the lock file named); that nothing was changed; to try again; that a stopped `ws` (Ctrl-Z) holds it until resumed or ended |
| The file system cannot lock at all (a permanent error: Unix `EOPNOTSUPP`, `ENOSYS`, `EINVAL`, std's `Unsupported`; Windows "not supported" (50) or "invalid function" (1)) | refuses at once: waiting cannot help (fail closed, J3: no override, no unlocked write) | the error, that the file system cannot lock, and that the registry is not updated without its lock |
| A transient error taking it (Unix `ENOLCK`, `EINTR`; anything else not known to be permanent) | retries to the deadline, then refuses | the last error (not "another `ws` holds it"), and that the registry is not updated without its lock |
| A file system that only appears to lock (a Linux NFS mount with `nolock`, or with `local_lock=flock` or `all`: `flock` succeeds and excludes only on that host) | cannot be told from a lock that works, so is not detected | nothing; H and J10 say what this means |
| A link, junction, directory or anything but a plain file at the lock's path | refuses at once; it is left as it is | what it is, and to move it away (on Windows, a directory or junction there fails to open with "access denied", so what is there is looked at after a failed open, as `notes.rs:133` does) |
| The lock file cannot be made or opened (permissions, a read-only file system) | refuses at once; but on Windows "access denied" (5) and "sharing violation" (32) are retried within the deadline, since endpoint protection can hold a just-closed file for a moment (as `fs.rs`'s `rename_over` retries). Before retrying a 5, the path is looked at: a directory or junction there is refused at once (the row above), not after the bound | the error |
| The lock file removed or replaced under it (check 1) | takes the new one within the deadline, else refuses | what changed |
| The state directory re-pointed or replaced (check 2: another identity) | refuses; nothing written | the configured path, and that it no longer leads to the directory established |

Contention (std's `TryLockError::WouldBlock`, which on Windows is the system's "lock
violation", 33) is waited for; a permanent error is refused at once; a transient one is retried within the bound.
Never: proceeding without the lock, waiting without bound, breaking or removing a lock,
or losing an update silently. Under the lock the three-try look stays as it is: with every
writer locking, the look can only find a change made by something that does not lock (an
older `ws`, an editor, a restore), and then the transaction is redone under the same lock.
Paths in messages are as configured (as the notes' are).

**Fairness.** Polling is not a queue: a waiter that tries every 25 ms gets the lock only in
the gaps of a writer that takes it again at once, so one writer in a tight loop can keep
another waiting to its bound. `ws` never loops on the lock (one transaction an invocation), so
between `ws` processes this needs a person or script starting them back to back for 10 s;
the bound then refuses, said, with nothing changed. Tests that run a busy writer pause it
between takes (I, T7).

#### E. The critical section

Inside the lock, in this order and nothing else: take it (with D's checks) → look again at
the project directory (still a directory; for a picked row, the held identity that
`open_project`'s `still` checks) → read the registry whole (refused as today if it is not)
→ the caller's conditions (`Entry::free_in`: the name not another directory's, an owned
entry still there; for a note, `free`) → `remember` → the bytes → the temporary file written
and flushed → the last look (the file's fingerprint unchanged, the lock file still the
path's, the state directory still established) → rename → let go.

Outside, before it: everything that asks a program or a person, or reads widely: discovery
(zoxide), the picker (fzf), preferences, mise's task list, `gather`'s read of the registry
(it informs the plan; the decision that counts is made again inside), `validate`, the
live-session query (`hc ls`, zellij's list), and the picked row's first identity check.
Outside, after it: handing back a `cd`, a tab, `hc run`, a line typed, an attach
(`hand_over`, which on Unix replaces the process), zellij, anything printed.

This changes the executor's order. Today `open_project` asks the caller's `still` (a picked
row's held identity, `open.rs:722`) before `carry_out`, and the executor asks
`still_a_directory` before the live-session query and `record`. In 0.1.20 both are kept where
they are, as early refusals, and asked a second time from inside the lock: `still` is passed
through `carry_out` to `Effects::record`, which asks it and `still_a_directory` after taking
the lock and before reading the registry. `tests/open_plan.rs`'s recorded order of effects
changes accordingly, and its new order is what the tests hold.

**Notes.** `--note` takes the lock after the project is found and named (discovery is
outside) and holds it through the registry's validation (`also`, a name another directory
holds), the destination's checks and all of `persist`: the notes directory, the note, the
registry. One critical section, so a competing claim is seen before the note is written and
a note can no longer be left under another directory's name.

**Note persistence and registry persistence stay two separate operations** (the owner's
amendment, L), each atomic on its own (a temporary file and a rename), never one together.
The lock protects a successful transaction from competing claims by cooperating writers: a
note and its entry, both written, agree with each other and with every other 0.1.20 writer.
It does not join the two writes. A registry write that fails after the note was written (a
writer that does not lock, three times; a full disk; the state directory replaced) leaves a
note with no entry: that is said, with status 1, the note kept and nothing rolled back,
exactly as today. No two-file atomicity is claimed, before or after a crash (G).

What the lock does not cover: whether a session is live (asked of herdr-core or zellij
before, outside); the window between that answer and the registry, which the executor
narrows today by asking again and which stays as it is. No general transaction framework:
two callers, one guard, one writer function.

#### F. Aliases and the state directory

The lock belongs to the file, not to a path: every path that reaches the same lock file
shares it. The probe showed this through a linked directory, a hard link and a relative path
with `..` and `.`; on Windows, case and short (8.3) names and `/` for `\` name the same file
on NTFS (outside a directory made case-sensitive, where another case is another directory,
not an alias), and a junction is followed like a link. So aliases make separate lock domains only if
two writers reach different lock files while writing the same registry. The plan prevents
that by deriving both paths from one established directory, never one without the other, and
by D's checks.

| Concern | Handling |
|---|---|
| Relative `WS_STATE_DIR` | resolved against the working directory, as today, and established to an absolute path. Two relative values from different directories are different state directories, not aliases |
| A linked state directory or ancestor, a junction | followed (#248); the lock and the registry in where it resolves |
| Case, short names, separators (Windows) | the same file, so the same lock (in a case-sensitive directory another case is another directory); the comparison in D is by identity, never by spelling |
| The state directory replaced or re-pointed | seen by D's check 2, by file-system identity (not path strings), at the take and at the last look; between that look and the rename, not seen (as `notes.rs:30` documents) |
| `workspaces.json` itself a link | as today: read through, replaced by a file (`registry.rs:241`, a test holds it). The lock never follows a link |
| A link or reparse point at `workspaces.lock` | refused, left as it is |
| A missing state directory | made, as today's writes make it |
| An inaccessible one | refused, said |

`ws open` then writes the registry in the established directory, as `--note` does (J4): the
same file, unless a link changes during the open.

**Residual races, said and not closed:** the window between the last look and the rename
(path-based renames, no directory handles); on Unix a lock file unlinked after a holder's
last look (a holder before it refuses at that look); writers that do not take the lock
(0.1.19 and older, other programs). This is no protection against arbitrary or malicious
writers, or against the person rearranging their own state directory during an open.

#### G. Crash and interruption

Two different things (the owner's amendment, L). **The process ending** (killed, crashed,
interrupted) while the system keeps running: what the rename guarantees, as today.

| When | The registry | The lock |
|---|---|---|
| Killed or ended while waiting | unchanged | never held |
| Killed while holding, before the rename | unchanged; this process's `.ws-tmp-<pid>` may stay, as today | released by the system |
| Killed after the rename, before letting go | the new one, whole | released by the system |
| Killed between the note's rename and the registry's (`--note`) | the old one: a note with no entry, as an unsuccessful registry write leaves (E) | released by the system |
| Ctrl-C during the transaction | as killed (no handler is installed then; `process.rs`'s is for a child's wait, which is later) | as killed |
| Stopped (Ctrl-Z, `SIGSTOP`) while holding | unchanged until resumed | held: others wait to the bound and say so. No heuristic breaks it |

**Power loss or a system crash** is another matter, and this stage adds nothing to what
`fs.rs` provides (its header): each file's new content is flushed before its rename, but the
rename itself is not (the directory is not synced, which Windows does not offer), so after a
power cut the registry, and the note, may each be the old or the new one, independently of
each other and of the order they were written in, as the file system leaves them; whether a
file is ever "a mixture" rests on the file system honouring a flushed file and an atomic
rename. Nothing promises that the newest write survives. The lock file has no state to recover:
only its existence matters, and it is empty.

#### H. Platform and file-system limits

- **Linux, local file systems:** `flock`, as probed on ext4. tmpfs, xfs and btrfs behave
  alike for `flock`; the 0.1.20 tests run on the CI runner's.
- **Windows, NTFS and ReFS:** `LockFileEx`, from its documentation; first measured by the
  0.1.20 tests on the Windows runner. (The reference's assertions run there in CI; its reader counts, printed only, are not shown in a passing test's log, so Windows has none measured yet.)
- **WSL and Windows** keep separate state directories (the distro's
  `~/.local/state/workstation`, `%LOCALAPPDATA%\workstation`), so they never share a lock
  domain. A `WS_STATE_DIR` pointed into `/mnt/c` from WSL is not supported for locking
  between the two systems (drvfs), untested, and said in the README.
- **Network home directories** (NFS, SMB): not tested and not to be (the owner excluded
  network file-system experiments). What is documented: a Linux NFS client emulates `flock`
  "as fcntl(2) byte-range locks on the entire file", so the two kinds of lock interact over
  NFS and an exclusive lock needs the file open for writing (flock(2); C opens it so). With
  `nolock`, or `local_lock=flock` or `all`, locks "provide exclusion only against other
  applications running on the same client" (nfs(5)), and `ws` cannot tell (D's table):
  writers on two hosts sharing the directory would not exclude each other. What is not
  documented, and not verified here: how a second take or another descriptor's close
  behaves within one process on NFS (C's one open per take is a precaution against it). The
  behaviour on a host whose state directory is on such a mount is the owner's to confirm
  (J10). The owner decided (L): local file systems are the supported target for this stage;
  each host's actual resolved state directory is verified before deployment, never assumed
  local, and no network file-system experiment is made.
- **Advisory:** only `ws` 0.1.20 and later is excluded by it.

#### I. Verification proposed for 0.1.20

Test seams, debug builds only (`debug_assertions`, as `WS_DEBUG_TTY` and
`WS_DEBUG_FORWARD`; a released binary ignores them): `WS_DEBUG_REGISTRY_HOLD=<dir>`, inside
the critical section after the registry is read, makes `<dir>/held-<pid>` and waits (at most
30 s) for `<dir>/go`; `WS_DEBUG_REGISTRY_LOCK_MS=<n>` shortens the bound. A test-owned
holder: `wsstore registry-hold <state>` takes the production lock, says `held`, and keeps it
until its input closes, or until it is ended through its own `Child` handle. No recorded pid
is signalled, no live session or real registry is used, nothing runs on a network file
system, and every `ws` start goes through `World::refuse_unless_isolated`.

**What the lock file changes in the existing tests (J11).** `state/workspaces.lock` would
appear in what every world observes (`World::seen_of`, `worlds.rs:847`, lists every file
under the root but `fake/` and `bin/`), so every frozen `open` and `resume` record would
differ by a `written: state/workspaces.lock` (`open_reference.rs:1881`), and a refusal made
inside the lock (the `--note` route) would no longer be "nothing written". The records are
frozen behind digests and cannot be written again (their Python is gone), so the comparison
changes, not the records. As the owner amended J11 (L): `World::seen_of` stays complete and
unfiltered, and every other test sees the lock file as it is. The exclusion is made only at
the boundary where a run is compared with a frozen record: in `open_reference`'s comparison
(over `Settled::state`, `open_reference.rs:1794`) and in `resume_reference`'s (over the state
it observes, `resume_reference.rs:1880`). There exactly `state/workspaces.lock` is left out,
and only when it is an empty ordinary file (`Content::File` with no bytes): never a
directory, a link, a reparse point, a file with content, or any other path, each of which
still differs from the record. A test holds that this is the one exclusion and that each of
those other forms at that path is still seen. Every frozen record and digest stays as it is.

The lock file is tested on its own instead (T14): made by a transaction that writes (an
open that records; `--note`), with the expected type (an ordinary file, never a link), content
(none) and, on Unix, mode (0600); and **not** made, or taken, by read-only commands (`ws open
--list`, `--names`, a preview, `--prefs` without a change; `ws resume --list` and `--json`;
`ws runs`, `ws health`), a cancelled picker, or an early refusal (a usage error; a refusal at
`validate`, such as a registry that cannot be read or a name another directory holds; a
project not found; for `--note`, everything refused before the lock). The assertions that
change with it, and nothing else:

- `tests/registry.rs` (lines 151, 181, 413, 483): `left_in(...) == ["workspaces.json"]`
  becomes the registry and its lock file; and lines 524-527, the listing with another
  writer's temporary file, gains it too;
- `tests/registry_race_reference.rs`: the state listings (lines 1192, 1229) gain the lock file,
  and the comparison of the seam's directory with `record_at`'s (lines 596-600) leaves it out
  (the seam takes no lock; `record_at` will); and `a_reader_while_the_file_is_replaced`'s
  writer thread pauses between takes (T7). Its seamed conclusions stay true, of a writer
  that does not lock;
- `tests/open_plan.rs`: the order of effects (E);
- the calls of `record_at` and `record_also_at` compile as they are (B).

| # | Held | How |
|---|---|---|
| T1 | No lost update | 2, 4 and 8 debug `ws open --cd` processes started together, 25 rounds each, distinct projects: every process that says it recorded is in the file. `rust_writers_at_the_same_moment` asserts zero lost instead of printing the count. Linux and Windows CI |
| T2 | A competing claim is decided, never lost | A holds (the seam) with a claim for name S; B, for another directory under S, is started and is seen waiting; A goes on; B is refused ("already recorded for another directory") and the file has A's claim. And the other order |
| T3 | Complete, valid contents | after every round of T1 and T2: the file reads whole by the registry's reader and by `serde_json`, holding exactly what was said recorded and the seed |
| T4 | Malformed data never modified | writers at once against each refused form (2.4b's 12): each refuses, the bytes are as they were, no temporary file. `ws open` refuses at `validate`, before the lock, and makes nothing; `--note` takes the lock before it validates, so the lock file is all it may make |
| T5 | The bound | a holder that does not let go: `ws open` refuses within the bound plus slack, with the message, and changes nothing |
| T6 | Released after success, failure and an ended holder | a holder that finishes; failures inside the critical section (an open held by the seam while the test makes the registry malformed, so the look sees the change and the re-read under the lock refuses; `--note` against a refused registry; on Unix a state directory the temporary file cannot be written in, its lock file made beforehand, since opening an existing one needs no write permission on the directory); and a holder ended through its handle while holding: each time the next take succeeds within the bound (Windows: with the system's delay). (A registry refused at `gather` refuses before the lock and tests nothing here) |
| T7 | Atomic replacement still holds | a reader in a loop while writers replace the file: never a torn or refused read (Unix asserted; on Windows measured first by this test, asserted if none is seen, else bounded and said). The reference's busy writer, now locking, pausing outside the lock between takes and its whole run well inside the bound (D, fairness): every `ws open` started meanwhile waits and records, none gives up (0.1.19: most gave up). A writer that does not lock (the reference's seam) is still caught by the look when it writes before it, and still loses an update when it writes after: held as the stated limit |
| T8 | One lock across aliases | a holder through one spelling, a writer through another, waits: a linked state directory, a linked ancestor, a relative and an unnormalised path; on Windows a junction, a case variant and a short name where the volume has them |
| T9 | No deadlock, no nested take | the executor's recorded effects show the lock's span inside `record` and never around `live`, `capture`, `run`, `hand_back_cd` or `hand_over`; a nested take fails the debug assertion |
| T10 | Not inherited | a holder that starts a child while holding (seam) and then ends: the next take succeeds while the child lives (Unix: the child has no descriptor for it) |
| T11 | Notes and workspaces | `--note` and `ws open` for one name from two directories at once, in both orders: exactly one is recorded; a refused note writes no note; an accepted note's name is its own directory's. Every #248 linked-state test and every partial-outcome message unchanged |
| T12 | The lock file is never followed or removed | a link, a directory or a pipe at its path: refused, left as it is, nothing written; on Unix the lock file unlinked while held (seam): the holder's last look refuses; on Windows a deletion while held fails |
| T13 | Messages | each row of D's table, by its words |
| T14 | The lock file itself | made only by a writing transaction; an empty ordinary file (0600 on Unix), never written, truncated, replaced or removed by `ws` (its identity the same before and after many transactions); absent after every read-only command, cancelled picker and early refusal listed above; the reference comparison's exclusion is exactly that path in exactly that form |
| T15 | Sequential interoperability with 0.1.19 | the released 0.1.19 (by SHA-256) and the 0.1.20 build, one after the other on one state directory, in both orders: each reads whole and extends what the other wrote; 0.1.19 is undisturbed by the lock file. Not a test of mixed versions at once, which the lock does not cover (C) |

Acceptance for 0.1.20: all of the above on Linux and on the Windows runner, three CI runs
without a failure; every existing suite passing, changed only as listed above, with every
reference record and digest as it is (compared under J11's one exclusion; the registry's bytes
and schema do not change); the reference file's seamed conclusions still true (a writer that
does not lock is the stated limit), its listings adjusted as above; sequential
interoperability with 0.1.19 (T15; never described as safety with mixed versions at once);
uncontended `ws open --cd` and `ws resume --note` measured against the released 0.1.19 (a
release build of the PR's head, isolated, `ws-bench --stand-ins`), the method and variability
reported with the numbers (one more open and `flock`, under a millisecond expected); an
independent read-only review, its must-fixes resolved and the disposition of each should-fix
recorded; the usual boundaries (version bump to 0.1.20, release, pin, deployment and
acceptance each on the owner's word). Deployment preconditions: no older writer in flight (C),
and each host's resolved state directory confirmed to be on a local file system (J10). Documentation that moves with it:
`registry.rs`'s and `notes.rs`'s headers, CLAUDE.md's registry sentence, and in the README a
new item in `ws open`'s list of refusals (the lock's bound and message) with the network-home
and `/mnt/c` limits.

#### J. Decisions asked of the owner

| # | Question | Recommended |
|---|---|---|
| J1 | The bound and the poll | 10 s, every 25 ms (the baseline store waits 30 s, but a person waits at a prompt here; a transaction takes milliseconds) |
| J2 | The lock's name and place | `workspaces.lock`, beside the registry in the established state directory |
| J3 | A file system that will not lock | refuse, with the error; no override. (An explicit `WS_NO_REGISTRY_LOCK=1`, not silent, is possible if a host needs it.) **Decided (L): fail closed, no bypass of any kind** |
| J4 | `ws open`'s registry path | the established state directory, as `--note` since #248 |
| J5 | The note's scope | the validation, the note and the registry in one critical section (E) |
| J6 | Windows sharing | the lock file not deletable while held |
| J7 | Test seams | the two debug-only variables of I and `wsstore registry-hold` |
| J8 | The baseline store's lock | left as it is (its comment about the Python's lock is stale and is corrected when that code next changes) |
| J9 | Release | 0.1.20, with the release, pin, deployment and acceptance boundaries of earlier stages |
| J10 | Network homes | whether any host's state directory is on a network mount; if one is, its locking is confirmed by the owner on that host before 0.1.20 is deployed there |
| J11 | The frozen references and the lock file | their comparison leaves out exactly `state/workspaces.lock`, only while it is an empty plain file, held by a test to be the only exclusion (I). The records and digests stay as they are; they cannot be written again |

#### K. Not in 2.6d

Readers taking the lock (they read whole files already); a lock for other state (runs,
baselines); the registry's format; removing `.ws-tmp-*` files left by killed writers;
session-liveness races; 2.7 and 2.8; the forwarding machinery.

#### L. The owner's decisions and amendments (2026-12-18)

The owner accepted this design and the reference evidence (#252 at `ad91f54f`), subject to
the amendments below, which are written into A to K above where they apply.

- **J1** approved: the 10 s deadline and 25 ms polling. **J2** approved: the permanent, empty
  `workspaces.lock` beside `workspaces.json`. **J3** approved: fail closed; no environment
  variable or other bypass that permits an unlocked write; permanent errors told apart from
  transient contention (D). **J4 to J8** approved as recommended. **J9** approved: 0.1.20,
  with separate implementation, merge, release, pin, deployment and acceptance gates.
- **J10:** local file systems are the supported deployment target for this stage. Each
  applicable host's actual resolved state directory is verified before deployment; none is
  assumed local, and no network file-system experiment is made (H).
- **J11** approved, amended: `World::seen_of` keeps complete, unfiltered observations; the
  exclusion is applied only at the frozen-reference comparison boundary, to exactly
  `state/workspaces.lock` and only when it is an empty ordinary file (no directory, link,
  reparse point, non-empty file or other path); the lock file's creation, absence, type,
  content and permissions are tested on their own, and read-only commands, cancelled pickers
  and early refusals must not take or make it; every frozen record and digest is kept (I, T14).
- **Amendments:** note persistence and registry persistence documented as two separate
  operations, a failed registry write after a saved note leaving an unrecorded note, the
  partial-outcome behaviour kept and no two-file atomicity claimed (E); compatibility with
  0.1.19 defined as sequential interoperability, mixed-version writers at the same time
  outside the guarantee, and a deployment precondition on older writers in flight (C, T15);
  the state directory's actual file-system identity established and checked, through
  `core::owned::Identity` and the existing native code, not only canonical path strings, the
  residual path-based races kept as documented (D, F); crash guarantees separating the
  process ending from power loss, with no durability claimed beyond what the file system
  provides (G).
- **Next:** after these amendments, applicable CI on the final head and the diff confirmed to
  be planning, evidence and test only, #252 is merged and `main` verified, with no release or
  production change. Then the 0.1.20 implementation, in a separate PR: std file locking, no
  dependency added; one native registry writer with an explicitly owned guard held across the
  whole read-modify-write, note validation and persistence included; atomic replacement,
  strict validation, ownership checks and the fingerprint retry kept; nothing interactive, no
  external program and no hand-back under the lock; the lock file never deleted, truncated,
  replaced or broken; no locking or lock file in read-only paths; the registry's format,
  bytes, historical records and supported behaviour preserved; the debug seams kept out of
  released binaries. T1 to T15 on Linux and Windows; the 0.1.19 reference kept as
  historical evidence, its writers that do not lock told apart from 0.1.20's guarantees;
  sequential interoperability with 0.1.19 tested and never called mixed-version safety;
  uncontended performance measured against 0.1.19 with method and variability; three clean
  applicable CI runs; an independent read-only review, must-fixes resolved and should-fixes'
  dispositions recorded. The PR presented for the owner's review and merge decision: not
  merged, 0.1.20 not published, the pin not changed, nothing deployed, 2.7 and 2.8 not begun;
  production stays on 0.1.19.

### 2.7 The binary that forwards nothing (release)

Status: implemented on `ws/stage-2.7-impl` as 0.2.0, for the owner's review; not merged, released, pinned or deployed (evidence, "Stage 2.7: the binary that forwards nothing (0.2.0), implementation").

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

Status of 2.8a: merged (#261, with the tests-only fixes #262 and #264), on all three hosts, and accepted by the owner at `2026-12-22T08:50:24.021Z` (evidence, "Stage 2.8a accepted by the owner; the compatibility period"). 2.8b is eligible no earlier than `2027-01-05T08:50:24.021Z`, and only on the owner's explicit authorisation.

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
that binary; the workspace registry's transactions are serialised by a shared lock and
concurrent writers are verified to lose nothing (the follow-up recorded under 2.6); and
the assessment for phase 2 is accepted.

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
inventory (phase 3; since 2026-12-22 its generator is repaired there and moves in phase 6). Bootstrap and update (phase 4). Performance work beyond the port: the
measurements say the remaining time is in starting mise and, on Windows, in starting
processes, and neither is addressed here. No change to the shell wrappers, the hooks, the
gate's contracts or the release process.
