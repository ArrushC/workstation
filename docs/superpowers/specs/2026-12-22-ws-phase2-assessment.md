# ws in Rust, phase 2: final assessment

Phase 2 moved the rest of the `ws` command line from Python to the Rust program in `crates/ws`,
in stages 2.0 to 2.8a, from 2026-12-07 to 2026-12-22 (design: `2026-12-04-ws-rust-design.md`; plan:
`../plans/2026-12-07-ws-phase2-cli.md`; what was done and measured at each stage:
`2026-12-07-ws-phase2-evidence.md`, called "the evidence" below; the precedent for this document:
`2026-12-06-ws-phase1-assessment.md`). The tree assessed is `main` at `3168d06f`, the binary is
0.2.0. Figures are measured unless a sentence says otherwise.

Stage 2.8b, the deletion of the last compatibility notice, is deferred on purpose. It is not
part of what is judged here, and nothing in this document starts it.

## Summary

- **Every `ws` command runs in the binary.** All 19 commands, the palette, its previews and the
  usage text are native, and nothing in the binary starts a Python. The Python that
  remained at the start of the phase (2,352 lines) is down to one 164-line file, the notice for shells
  opened before stage 9.1.
- **The completion criteria of the plan are met**, but for the last one, which is the acceptance of
  this assessment.
- **It is much faster where `ws` itself was the cost, and no faster where it was not.** With other
  programs answering at once, the native commands took a third of the Python's time or less on WSL, and
  the lightest about a hundredth. With the real mise, git and Windows' process starts in the picture the gain
  shrinks: commands that ask mise something run 1.2 to 1.9 times as fast as the Python alone (up to
  3 times as fast as what a person used to run), and `resume` with no run records gains nothing on
  RHEL or Windows.
- **It cost far more code than phase 1's ratio suggested**: about 21,300 lines of Rust outside tests for
  about 2,200 lines of Python, more than nine to one (phase 1: about three and a half). Much
  of it is behaviour the Python did not have; all of it has to be maintained.
- **Behaviour changed on purpose in many places**, nearly always from "guess and go on" to
  "refuse and say why". The changes are listed below; each was put to the owner.
- **Ten releases, all deployed on the three hosts**, with no lost state found. Four deployments needed a
  second start or a decision. The incidents, several of them mistakes of the agent doing the work,
  are listed below with what was changed because of them.
- **Recommendation: accept phase 2 as complete**, with stage 2.8b deferred and the open
  limitations below recorded as known.

## What was required, and what was done

### The plan's completion criteria (plan, section 11)

| Criterion | Verdict | Basis |
|---|---|---|
| `cli::FORWARDED` is empty in the pinned binary | Met, and exceeded: the list, `forward.rs`, the interpreter lookup and `WS_PYTHON` no longer exist (0.2.0) | Source search on `3168d06f`; evidence, "Stage 2.7" |
| `scripts/ws` holds no Python but, until 2.8b, the notice | Met | `scripts/ws` holds `actions.toml` and `ws.py`, the notice |
| No `ws` command starts a Python | Met, for what `ws` itself starts | `tests/no_python.rs`: 31 cases over every command and route with no interpreter reachable, plus tripwires. Its limits are stated under "Limitations". A mise task a command runs may use Python: `ws health` runs `tasks/health`, which starts `wpy` and `python3` (phase 5) |
| The three hosts run that binary | Met | Active = installed = released by SHA-256 on each at deployment (2026-12-21); looked at again on all three after #264 (2026-12-22), and on WSL for this document |
| The registry's transactions are serialised by a shared lock, and concurrent writers are verified to lose nothing | Met, within the documented boundaries | Stage 2.6d, 0.1.20: 2, 4 and 8 writers at once, 25 rounds each, none lost of 350 writes; shown on WSL, Windows and in CI, not on RHEL; the section on the registry below |
| The assessment for phase 2 is accepted | Open | This document |

### The original design's row for phase 2

The design asked for "palette, help, completion, open, resume, runs, bench, backup, services,
debug" and the removal of "`scripts/ws/`, the forwarding, the 3.6 rules".

| Part | Verdict |
|---|---|
| The commands | All done, and `actions`, `health` (the picker over the report) and the usage text with them |
| Remove the forwarding | Done at 0.2.0 |
| Remove `scripts/ws/` | Partly, by decision: `actions.toml` stays there (owner's decision 3, 2026-12-07); `ws.py` stays until 2.8b |
| Remove the Python 3.6 rules | At 2.8b: the notice is still held to 3.6, because EL8's `python3` may be what runs it |

### The plan's standing requirements

| Requirement | Verdict |
|---|---|
| Existing semantics, options, abbreviations and exit statuses kept; help text written by hand (decision 2) | Met. `open`'s parser is held to the Python's answer for 20,477 command lines, `runs` and `bench` to 17,541, `backup` and `debug` to 11,080, `resume` to 1,476 (`services` has no parser). Differences are the decided ones |
| State formats unchanged, no migration (section 10) | Met. One field was added to run records (`supervisor`, 0.1.19) and one empty file beside the registry (`workspaces.lock`, 0.1.20); older binaries read both states |
| Each stage: differences listed, tests, measurements, independent review, host checks, kept apart (section 11) | Met, with the gaps listed under "Acceptance evidence" |
| Nothing merged, pinned, deployed or deleted without the owner's word | Met for merges, pins and deletions. One update on RHEL (2026-12-12) went beyond a conditional authorisation; the owner accepted the state, not the deviation |
| Measured for the commands each stage moved; no optimisation beyond the port (section 9) | Mostly met. Gaps: `ws health` was never measured on Windows, and the lock (2.6d) only on WSL, before its release. Stages 2.7 and 2.8a moved no command and were not measured. One accepted change beyond the port: the pause while waiting for a child was shortened in 2.6b, because the first native `resume` was slower than the Python |
| The notice stays at least two weeks after every host has it (decision 4) | Running: from 2026-12-22T08:50:24.021Z; 2.8b no earlier than 2027-01-05T08:50:24.021Z and only on the owner's explicit approval |

## Inventory

### Commands, and where each went

| Command | Native from | Where in `crates/ws/src` | Python deleted at |
|---|---|---|---|
| `edit`, `diff`, `status`, `record`, `update`, `baseline`, `apply`, `reconcile` | phase 1 (0.1.0 to 0.1.10) | `commands.rs`, `dotfiles/` | stage 9.2 |
| `complete` | 0.1.12 (2.1) | `complete.rs`, `workspace/discover.rs` | 2.1 cleanup |
| `help`, `actions` | 0.1.13 (2.2) | `palette/catalog.rs` | 2.2 cleanup |
| the palette, `_preview`, `health`, usage | 0.1.14 (2.3) | `palette/`, `ui.rs` | 2.3 cleanup |
| `open --list`, `--names`, `--preview` | 0.1.15 (2.4a) | `workspace/open.rs`, `select.rs` | 2.4c |
| `open`, whole | 0.1.16 (2.4b) | `workspace/` (`plan`, `sessions`, `layout`, `registry`, `args`) | 2.4c |
| `runs`, `bench` | 0.1.17 (2.5) | `records/` | 2.5c |
| `backup`, `services`, `debug` | 0.1.18 (2.6a) | `workflows/`, `core/delegate.rs`, `core/owned.rs` | 2.6c |
| `resume`; the supervisor's identity in run records | 0.1.19 (2.6b) | `workspace/resume/`, `records/live.rs` | 2.6c |
| the registry's lock | 0.1.20 (2.6d) | `workspace/lock.rs` | (new) |
| nothing forwarded | 0.2.0 (2.7) | `forward.rs` deleted | 2.8a (the bridge) |

### Compatibility mechanisms that remain

| Mechanism | Why it is there | Ends |
|---|---|---|
| `scripts/ws/ws.py`, the notice: one line on stderr, then the pointer with the same words | A shell opened before stage 9.1 still starts it | 2.8b, with `tests/ws/old_wrappers/` and the notice's tests |
| `WS_SELF`, `WS_NATIVE`, `WS_DISPATCH_DEPTH`: removed from the binary's environment at its start; the notice counts with the last and refuses a start with the first | An old binary or shell may still set them | No date. The notice's part goes at 2.8b; the binary's few lines can go in any release after that |
| `WS_FORWARD_SCRIPT`: now only where the catalogue is | The name is from the forwarding. The plan meant it to be renamed at 2.8; 2.8a changed no release input, so it was not | A later release |
| Run records from before 0.1.19 (no identity) read as `unverified` or `unknown`, never `running` | They cannot be tied to a process | They age out by themselves; no code date |
| The gate (`ws check-repo`) and the pin guard: 127 with no pointer, 1 with an older binary | A tree and a binary have to fit | Permanent |
| Byte-compatible state: registry, notes, records, baseline index | Older binaries must be able to read it after a rollback | Permanent |
| The gate still knows the old pre-apply hook, which ran the Python (`PRE_FORMS` in `checkrepo.rs`, `hooks/dotfiles-snapshot.today`) | So that a tree from before stage 8 could be judged. No tree on `main` has had that hook since | No date; it can go in any release |
| The recorded behaviour of the Python (most of the 1,587 fixture files) | The reference the Rust is held to; the Python that wrote it is gone | Kept. The records of `open`, `runs`, `bench`, `backup`, `services`, `debug`, `resume` and identity are held by digest and nothing can write them again. The 330 earlier snapshots (completion, help, actions, the palette, previews, health, usage) are only compared: `WS_BLESS_RECORDED=1` would rewrite them from the Rust, as a reviewed change |
| `ws-bench.{sh,ps1} --python-ws` | Lets an old Python be compared | Development tool only |

## Code removed and added

Counted by `wc -l` and `git diff --numstat --no-renames` between `0f9cba45` (the last commit before
phase 2) and `3168d06f`. The range contains two unrelated configuration changes (#256, #257) and
four automatic `disk-budget.toml` commits; they are too small to show.

| | Lines before | Lines after | Added | Removed |
|---|---|---|---|---|
| **Rust, production** (`crates/ws/src`, all) | 13,488 | 39,438 | 26,265 | 315 |
| of which outside the in-file test modules | 9,840 | 31,148 | | |
| of which in-file test modules | 3,648 | 8,290 | | |
| **Python, production** (`scripts/ws`) | 2,352 | 164 | 154 | 2,342 |
| **Shell, PowerShell and Nushell, production** (tasks, hooks, bootstrap, profiles) | 12,517 | 12,620 | 120 | 17 |
| Release tooling, Rust (`crates/wsdev`) | 1,109 | 1,109 | 0 | 0 |
| Checks and bench scripts | 11,499 | 14,031 | 2,591 | 59 |
| CI workflows | 1,126 | 1,284 | 176 | 18 |
| **Tests**: Rust integration tests | 10,170 | 53,504 | 43,817 | 483 |
| Tests: recorded fixtures (1 file before, 1,587 after) | 833 | 125,763 | 124,930 | 0 |
| Tests: Python suite (moved to `tests/ws`) | 2,034 | 3,159 | 3,159 | 2,034 |
| Tests: Python generators and workloads for the Rust tests | 0 | 714 | 714 | 0 |
| Tests: other | 145 | 269 | 269 | 145 |
| **Documentation** | 8,387 | 36,443 | 28,096 | 40 |

The whole of phase 2, counted the same way: 1,784 files, 230,348 lines added, 5,471 removed, 176 commits
other than merges.

Where the production Rust is, outside tests, and what it replaced (Rust figures counted by module,
to the nearest hundred; the Python's by file):

| Area | Rust | The Python it replaced |
|---|---|---|
| `workspace/` (`open`, `resume`, discovery, sessions, layouts, registry and its lock) | 8,400 | 758 (`workspace.py`, `resume.py`) |
| `records/` (`runs`, `bench`, the supervisor, liveness) | 4,800 | 309 |
| `palette/` (catalogue, picker, previews, dispatch, docs, health) | 3,200 | 545 |
| `core/` growth (processes, owned directories, files) | 2,900 | 260 |
| `workflows/` (`backup`, `services`, `debug`) | 1,700 | 163 |
| `ui.rs`, `complete.rs`, `cli.rs` growth, less `forward.rs` and 100 lines of the gate | 350 | 317 |

Read plainly: this is a large increase. The plan warned that it could be larger than phase 1's
ratio and promised no figure. Four things account for it, as far as reading the code can tell:

1. **Refusals the Python did not have.** Every external answer is read strictly, and every refusal has
   its own words and its own test.
2. **Holding to the Python exactly.** `argparse`'s procedure, `shlex`, `textwrap`, case folding,
   `str()` of odd values and text-mode line ends are all reproduced. 675 of the lines are generated
   Unicode tables.
3. **Process handling on two systems.** A supervisor with a grace period and a job object, process
   identity from `/proc` and from Windows handles, a lock, directories owned by identity.
4. **Comments.** About one line in eight of `src` is a comment.

The second is the part to question most: it bought a safe migration, but some of it reproduces
accidents of the Python that nobody asked for. Phase 3 should copy less.

Executable size and dependencies:

| | 0.1.11 (before) | 0.2.0 |
|---|---|---|
| Linux binary | 1,704,792 bytes | 2,970,568 bytes |
| Linux download | 817,509 bytes | 1,388,211 bytes |
| Windows binary | 1,790,976 bytes | 3,316,224 bytes |
| Windows download | 793,835 bytes | 1,415,138 bytes |
| Direct dependencies | `anyhow`, `chrono`, `serde_json`, `sha2`, `toml` | the same, and `libc` on Unix |
| Packages in `Cargo.lock` | 85 | 85 |

## Performance

### What was measured, and how

There are two sets of figures, and they answer different questions.

- **At each stage, on the three hosts** (the evidence's "Performance" and "Measurements" sections).
  The released binaries of that stage against the forwarding release before it and against the
  Python started directly. The conditions differ from stage to stage: some worlds had the real mise,
  some a stand-in.
- **For this document, on WSL only, 2026-12-22.** No earlier run compared all commands under one set
  of conditions, and 0.2.0 had never been timed. So the original Python (the tree at `0f9cba45`), the
  released 0.1.11 (the last that forwarded all of these commands) and the released 0.2.0 were run in one
  isolated world: 30 projects, 200 run records, 60 tasks, 110 managed files, and stand-ins for mise,
  git, zoxide, restic, process-compose and rr that answer at once. The binaries were checked by
  SHA-256 first. Every command's exit status and output were compared before it was timed: equal for
  all 20, but for the new record's id that `runs start` prints, and with the approved extra key of
  `resume --json` set aside.

Both use hyperfine without a shell, 5 warm-ups (3 in three stages), 40 runs unless said otherwise, input closed, output to
a pipe. Milliseconds, mean ± standard deviation. The stage campaigns ran 10 to 40 runs.

"Forwarding" needs care. A person's 0.1.11 first asked mise where Python is. That question is
**not** in the forwarding column of the new campaign, nor in the stage figures from 2.4a on, where the
interpreter was supplied. By itself it cost 54 to 83 ms on WSL, 118 to 122 on RHEL and 84 to 150 on
Windows. A person's old wait was at least the forwarding column plus that. On the Linux hosts it was
somewhat more: the ordinary lookup named another Python (3.13.11, which pwndbg brings, not the pinned
3.14.8), and what that difference cost was not measured apart.

### All commands under one set of conditions (WSL, 2026-12-22)

The whole campaign was run twice, each time in a new world; both results are given.

| Command | Original Python | 0.1.11 forwarding (interpreter supplied) | 0.2.0 native | Python / native |
|---|---|---|---|---|
| `complete re` | 24.3 ± 1.8; 27.4 ± 3.2 | 26.4 ± 1.6; 28.4 ± 2.3 | 0.24 ± 0.04; 0.31 ± 0.11 | 89–100× |
| `complete reconcile --` | 25.9 ± 1.7; 27.8 ± 2.4 | 26.2 ± 1.3; 30.8 ± 2.8 | 0.25 ± 0.10; 0.30 ± 0.11 | 92–105× |
| `complete open p` | 50.0 ± 10.4; 46.2 ± 3.7 | 44.4 ± 2.6; 48.8 ± 6.9 | 6.41 ± 0.17; 6.47 ± 0.27 | 7.1–7.8× |
| `complete edit ~/.config/app1` | 29.1 ± 1.1; 29.2 ± 1.5 | 30.2 ± 2.2; 31.1 ± 2.9 | 6.13 ± 0.19; 6.15 ± 0.28 | 4.8× |
| `--help` | 16.0 ± 0.8; 16.7 ± 1.1 | 17.0 ± 1.3; 16.9 ± 0.8 | 0.30 ± 0.09; 0.33 ± 0.09 | 50–54× |
| `help` | 54.4 ± 5.4; 53.6 ± 3.7 | 49.3 ± 1.8; 55.4 ± 6.8 | 2.59 ± 0.21; 4.97 ± 1.28 | 11–21× |
| `actions --json` | 63.8 ± 2.0; 75.4 ± 8.9 | 68.4 ± 6.0; 70.4 ± 5.2 | 6.39 ± 0.69; 7.33 ± 0.86 | 10× |
| the palette's listing | 71.4 ± 7.4; 66.9 ± 2.5 | 64.5 ± 2.2; 77.9 ± 16.8 | 6.75 ± 0.68; 7.06 ± 0.75 | 9.5–11× |
| `open --list` | 52.1 ± 2.3; 50.5 ± 2.1 | 53.5 ± 3.8; 52.7 ± 4.0 | 6.92 ± 0.22; 6.93 ± 0.33 | 7.3–7.5× |
| `open --names` | 51.4 ± 2.4; 48.3 ± 2.0 | 52.5 ± 4.6; 48.2 ± 1.5 | 6.81 ± 0.26; 6.88 ± 0.35 | 7.0–7.6× |
| `open --cd p7` | 52.1 ± 2.4; 54.2 ± 4.7 | 52.0 ± 1.5; 57.7 ± 5.7 | 12.8 ± 1.6; 13.2 ± 1.0 | 4.1× |
| `runs list`, 200 records | 47.3 ± 1.6; 48.7 ± 2.9 | 48.3 ± 2.5; 50.1 ± 4.2 | 3.37 ± 0.41; 3.78 ± 0.64 | 13–14× |
| `runs show <id>` | 47.4 ± 4.1; 60.4 ± 10.0 | 46.6 ± 1.6; 47.3 ± 2.5 | 2.66 ± 0.25; 2.63 ± 0.24 | 18–23× |
| `runs start -- true` | 51.4 ± 3.4; 49.1 ± 2.5 | 55.1 ± 2.9; 50.0 ± 2.2 | 11.6 ± 1.0; 11.8 ± 2.2 | 4.2–4.4× |
| `bench list`, no records | 40.6 ± 2.2; 46.0 ± 3.9 | 41.9 ± 2.3; 41.1 ± 1.3 | 0.32 ± 0.05; 0.29 ± 0.07 | 129–160× |
| `backup snapshots` | 47.0 ± 3.6; 53.1 ± 3.7 | 46.2 ± 2.8; 47.6 ± 4.9 | 3.44 ± 0.59; 3.96 ± 0.68 | 13–14× |
| `services list` | 43.1 ± 1.6; 47.0 ± 8.3 | 43.9 ± 3.3; 53.8 ± 8.4 | 1.94 ± 0.21; 2.17 ± 0.40 | 22× |
| `debug record -- true` | 45.6 ± 1.3; 50.6 ± 4.9 | 46.1 ± 2.0; 49.6 ± 3.1 | 1.13 ± 0.12; 1.25 ± 0.31 | 40× |
| `resume --json`, 30 projects | 196 ± 11; 201 ± 12 | 200 ± 19; 211 ± 14 | 49.4 ± 2.8; 53.4 ± 6.8 | 3.8–4.0× |
| `resume --list`, 30 projects | 193 ± 14; 220 ± 26 | 211 ± 28; 204 ± 12 | 62.4 ± 10.6; 51.3 ± 3.9 | 3.1–4.3× |

Parts, the same way: the interpreter starting 10.2 and 9.1; the 0.2.0 binary starting 0.30 and 0.27; the 0.1.11 binary
0.27 and 0.30; the stand-in mise 1.4 and 1.5; the stand-in git 1.8 and 1.1; native `baseline status` 0.34 and 0.32.

What this table is and is not: it isolates `ws`'s own cost, because the other programs cost next to
nothing here. It is **not** what a person waits for where the real mise or git is asked; the next
table is nearer to that. `resume` starts git once for each project in all three.

### The three hosts, at each stage's release

Python directly / the forwarding release / native. Taken from the evidence, unchanged. The native
column is the release that first had the command, not 0.2.0.

| Command | WSL | RHEL 8.10 | Windows 11 | Conditions |
|---|---|---|---|---|
| `complete`, a command word | 35.8 / 93.4 / 0.3 | 90.8 / 212.9 / 0.8 | 61.9 / 175.3 / 17.7 | real mise; forwarding includes the lookup |
| `complete open` | 59.8 / 115.5 / 0.9 | 130.7 / 272.3 / 10.9 | 131.4 / 247.0 / 61.6 | the same; no zoxide on WSL |
| `complete edit` (targets) | 92.9 / 158.6 / 61.2 | 209.2 / 339.5 / 109.8 | 315.8 / 448.1 / 272.4 | the same; mise's status is asked |
| `help` | 81.0 / 159.6 / 3.9 | 150.9 / 263.2 / 10.4 | 145.9 / 320.8 / 45.4 | the same |
| `actions` | 221.9 / 301.8 / 131.5 | 501.6 / 617.0 / 328.7 | 390.0 / 570.9 / 277.0 | the same; mise lists tasks |
| the palette's listing | 168.2 / 239.3 / 101.6 | 480.6 / 591.3 / 317.4 | 371.1 / 556.8 / 313.9 | the same; Windows in a scratch home |
| one preview | 60.4 / 122.2 / 1.0 | 126.2 / 261.0 / 3.0 | 90.2 / 259.9 / 18.2 | the same |
| `--help` | 53.7 / 96.8 / 0.8 | 62.9 / 203.6 / 0.8 | 45.9 / 216.4 / 16.8 | the same |
| `health`, over a fixed report | 55.3 / 126.7 / 5.7 | 117.6 / 275.1 / 19.8 | not measured | the same; the report's own time left out |
| `open --list` | 50.2 / 52.9 / 12.8 | 125.1 / 124.5 / 22.0 | 101.0 / 124.9 / 27.1 | stand-ins; interpreter supplied. With the lookup, forwarding took 123.1 (WSL) and 284.7 (RHEL) |
| `open --cd` | 65.4 / 70.6 / 21.4 | 133.2 / 118.2 / 31.5 | 277.3 / 318.6 / 174.6 | stand-ins; interpreter supplied |
| `open`, until its picker has the rows | 82.4 / 83.6 / 30.3 | 165.5 / 163.3 / 55.8 | not measured | the same; a terminal alone is 26.3 and 33.2 of it |
| `runs list`, 200 records | 53.7 / 48.9 / 4.8 | 102.4 / 102.3 / 16.7 | 129.1 / 155.7 / 43.8 | interpreter supplied |
| `runs show`, a 10 MiB log | 57.3 / 57.4 / 6.6 | 109.9 / 115.7 / 13.9 | 181.6 / 153.9 / 32.8 | the same |
| `runs start`, real git | 52.2 / 53.4 / 30.7 | 121.9 / 121.4 / 28.5 | 485.6 / 454.5 / 303.9 | the same |
| `bench list`, 50 records | 47.0 / 44.7 / 1.9 | 95.2 / 91.2 / 6.1 | 129.9 / 142.8 / 33.7 | the same |
| `backup snapshots` | 59.7 / 60.1 / 4.4 | 108.0 / 102.5 / 14.4 | 233.9 / 266.6 / **244.6** | stand-in mise and restic |
| `services` | 63.4 / 53.0 / 3.1 | 108.6 / 104.0 / 8.5 | 233.6 / 300.4 / 147.5 | stand-ins |
| `debug record` | 59.0 / 69.6 / 3.4 | 112.3 / 115.8 / 4.7 | (Linux only) | stand-ins |
| `resume --json`, 100 projects, no records | 202.7 / 194.0 / 153.6 | 547.0 / 582.8 / **585.6** | 4,491 / 4,587 / **4,822** | stand-in git |
| the same, 200 records | 528.5 / 623.6 / 146.1 | 1,479 / 1,697 / 672 | 5,366 / 5,483 / 4,717 | stand-in git |
| the same, 2,000 records | 3,272 / 3,187 / 235 | 6,452 / 6,537 / 858 | 17,300 / 12,200 / 5,500 (medians) | stand-in git |
| `status --json` (phase 1) | 106.9 / 167.0 / 66.7 | 226.0 / 358.6 / 120.4 | 374.4 / not measured / 311.1 | real mise; the middle figure is the old shell function |

Bold: no faster than the Python. The spread is in the evidence, typically 5 to 15 per cent. Some
Windows runs were far out, and the cells deal with it in three ways:

- `resume` with 2,000 records had one run of 169 s, so that row gives medians.
- `resume` with 200 records had one native run of 8.5 s, which is still in the mean of 4,717. The
  median is 4.3 s.
- `services` had one Python run of 61 s in the first campaign, so `backup` and `services` are the
  second campaign's, which had none.

Compare within a host only: the homes differ.

### Since each command went native

Of the fourteen commands compared, none is measurably slower in 0.2.0 than in its first native release.
This is one run of 40 on WSL, in the second campaign's world. `health`, previews, `runs show`, `bench`,
`open --names` and `resume --list` were not compared.

| Command | First native release | 0.2.0 |
|---|---|---|
| `complete re` (0.1.12) | 0.26 ± 0.05 | 0.25 ± 0.05 |
| `complete open p` (0.1.12) | 6.32 ± 0.18 | 6.55 ± 0.34 |
| `complete edit …` (0.1.12) | 5.99 ± 0.10 | 6.11 ± 0.22 |
| `help` (0.1.13) | 2.37 ± 0.19 | 2.43 ± 0.22 |
| `actions --json` (0.1.13) | 9.21 ± 0.25 | 5.92 ± 0.31 |
| the palette's listing (0.1.14) | 9.42 ± 0.33 | 6.31 ± 0.52 |
| `open --list` (0.1.15) | 6.67 ± 0.19 | 6.79 ± 0.22 |
| `open --cd p7` (0.1.16) | 15.1 ± 0.4 | 11.8 ± 0.5 |
| `runs list` (0.1.17) | 6.56 ± 0.79 | 6.68 ± 0.86 |
| `runs start -- true` (0.1.17) | 22.6 ± 0.4 | 10.3 ± 0.8 |
| `backup snapshots` (0.1.18) | 3.20 ± 0.44 | 3.22 ± 0.55 |
| `services list` (0.1.18) | 1.75 ± 0.11 | 1.83 ± 0.32 |
| `debug record` (0.1.18) | 1.07 ± 0.21 | 1.05 ± 0.16 |
| `resume --json` (0.1.19) | 57.9 ± 4.4 | 55.7 ± 1.7 |

The four that improved are the ones that wait for a child through `run_within`, whose pauses were
made short at first in 0.1.19. That is the likely reason; it was not isolated further. (`runs list`
is slower here than in the table above because the second campaign's own `runs start` had added records.)

### Commands by class

On Linux, 0.2.0. "Measured" means with the stand-ins above.

| Class | Commands |
|---|---|
| Under one millisecond | Completing a command or an option; `--help`; `--version`; `bench list` with no records; `baseline status` with no baseline. On RHEL the first two measured 0.8 to 1.0 at their release |
| One to five milliseconds | `help`; `runs list` and `runs show`; `debug`, `services` and `backup` up to the tool's own start; one preview (1.0 at 0.1.14) |
| Six to thirteen milliseconds, much of it spent asleep between two looks at a child | Completing projects or targets; `actions` and the palette; `open --list`, `--names`, `--cd`; `runs start`. For target completion `strace` shows 0.2.0 sleeping in fixed 5 ms steps, and the parts measured apart (0.3 and 1.4 ms) leave about 4 of its 6.1 ms unexplained by work |
| Dominated by another program, whatever `ws` does | With the real mise: `status`, `reconcile`, `apply`, `baseline snapshot` and target completion (mise's dotfile status: 58 to 76 ms on WSL, 105 to 123 on RHEL, 252 to 279 on Windows); `actions` and the palette (mise listing tasks: 92 to 144, 286 to 308, 261 to 264). With git: `resume`, one git start for each project |
| On Windows, everything | A process start measured 17 to 45 ms, so the fastest command took 16.8 ms, and each program started adds as much again |

### Remaining bottlenecks and what could be done later

Nothing was optimised for this assessment, and nothing below is authorised. The gains are
**predictions** drawn from the measured parts, ranked by how likely they are to be measurable.

| Rank | Bottleneck (measured) | Possible change | Predicted gain | Risk |
|---|---|---|---|---|
| 1 | `resume` asks git about one project after another. 100 projects: git's share is 3.9 to 4.4 s of about 4.7 s on Windows, about 190 to 510 ms of 590 to 670 on RHEL, 95 to 100 of about 150 on WSL | Ask a bounded number at once | Seconds on Windows, hundreds of ms on RHEL | Moderate: order of rows, limits and errors must stay as they are |
| 2 | Three git questions, one after another, at every `runs start`: 74 ms each of 304 ms on Windows | Ask them together | Up to about 150 ms on Windows; a few ms on Linux | Low to moderate |
| 3 | mise's dotfile status on each `Tab` for a target (58 to 279 ms) | A short-lived cache for completion only, never for `apply` or `reconcile` | Most of that time on a repeated `Tab` | Stale candidates; a cache is new state to keep right |
| 4 | mise listing tasks for the palette (92 to 308 ms) | Draw the catalogue first and add the tasks when they arrive, or a cache | The wait before the picker appears | The picker's rows are numbered and verified; adding rows late touches the safest part of the design |
| 5 | A fixed 5 ms pause in `discover::output_within`. A stand-in answers in 1.4 ms, the command takes 6.1 | Use the shorter pauses `run_within` already has | Up to 5 ms for project and target completion on Linux | Very low; the smallest change here, and too small for a person to notice |
| 6 | Starting `ws.exe`: 17 to 45 ms | Outside `ws`. Whether endpoint protection is the cause was never measured | Unknown | |

`backup`'s extra start of mise and of `ws` (its guard) is slower than the Python on Windows. The owner
accepted it as the price of never backing up to the wrong repository, and it is not listed.

### What the figures do not say

- **0.2.0 was timed on WSL only.** Its RHEL and Windows figures are those of each command's first
  release.
- **Not measured at all:** how fast a picker appears on a real terminal; `ws health` on Windows;
  `resume` with 500 projects on Windows; the ordinary interpreter lookup on Windows for `open`; the
  registry lock on RHEL or Windows, or under contention. On WSL, on a build before the release, it added
  0.3 to 0.5 ms to an open with one entry in the registry. With 200 entries 0.1.20 was about 1 ms
  faster than 0.1.19, which nothing in the change explains.
- The WSL host was doing other things. The two campaigns differ by up to a fifth for most cells and by
  almost a factor of two for native `help` (2.6 and 5.0 ms), for no reason that was found.
- Times under a millisecond are near what hyperfine can resolve. Read them as "under a
  millisecond", not as ratios to two digits.

## Behaviour: what stayed and what changed

**What stayed.** Command words, options, their abbreviations, exit statuses, output, the calls made to
other tools, the directory hand-back and the state files were recorded from the Python while it had
each command, on Linux and on Windows, and the Rust is held to those records. Where the Rust departs, the
record is marked and a separate test holds the decided behaviour.

**What changed on purpose**, by command. Every row was put to the owner before or with the stage's
merge. The complete lists are in the evidence under each stage's "Deliberate differences" and in the
plan's decision sections (H, L, M, N, Q and J).

| Command | The difference |
|---|---|
| All | Malformed input that ended in a Python traceback is now one line and a documented status. TOML 1.1 is read. A program that cannot be started is named. On Windows, `complete`, `help` and `actions` print UTF-8 with LF; `runs`, `bench`, `backup`, `services`, `debug` and `resume` keep the Python's CR LF |
| `complete` | mise gets 20 s, where the Python had no limit |
| `actions`, palette | A `change` that does not ask for itself is asked about, whatever words are given. A malformed or ambiguous action is listed and refused, not run. A pick is a verified row, not an id. Ctrl-C at the question ends `ws`. A preview reads only its own directory |
| `open` | Everything is checked before anything is recorded or started. An unreadable registry is refused and left as it is, where the Python replaced it. A session is attached to by its address, never by its name, and only with a registry entry for that directory. A line is typed only into a terminal this run made, in a shell known to be POSIX. A session tool that cannot answer means "refuse", not "none" |
| `runs`, `bench` | A command is stopped with a grace period and its whole group; a log that cannot be written stops it. `running` is said only of a process whose identity matches; no recorded process id is ever signalled. An unreadable record never stands in for another. A benchmark without a usable result is a failure |
| `backup` | The repository goes in the environment, not in the arguments. Two sources for it are refused; so is any change mise's environment makes to it. Links as restore targets, relative backup paths and an uninstalled restic are refused |
| `services`, `debug` | An interrupt no longer kills the tool after a quarter of a second; the tool ends itself and its status is kept. A port that is not a port is refused |
| `resume` | A project whose git fails shows `?`, not "clean". A picked directory that has been replaced is refused before any effect. `--note` never takes over another directory's name and never writes through a linked note. State directories that are links are supported |
| Registry | Written only under a lock; a writer that cannot have it within 10 s says so and writes nothing |
| Old shells | One notice line for each command, on any Python from 3.6 (eleven disclosed changes at 2.8a) |

One remark on approval. At stage 2.3 the owner's list of approved differences did not name eight rows
of the table that was put up for approval (placeholders in a task's name, `$SHELL` for previews and
the like). They rest on the general acceptance of the stage.

## The registry under concurrent use

Before 0.1.20, two `ws open` in the same instant could each succeed and one entry be lost (11 of 40 with
two writers, 27 of 60 with four, at stage 2.4b).

**Where it was shown.** The tests with concurrent writers ran on WSL and in CI on Linux and Windows,
and with the released binary on WSL and Windows. RHEL had the deployment checks only: the same Linux
binary, but no concurrent writers were run there.

**Guaranteed**, for writers that take the lock (0.1.20 and later) on a local file system:

- No lost update, and no session name taken over by a second directory. The lock covers the whole
  read, check, change and write, for `ws open` and for `ws resume --note`.
- A bounded wait: a try every 25 ms for at most 10 s, then a refusal with nothing written. There is no
  bypass. A permanent error is refused at once.
- Readers take no lock and always see a whole file (96,896 reads on Linux, 31,494 on Windows).
- The lock is free as soon as its holder ends, killed or not. It is never held while another
  program is started, a person is asked or a terminal is attached.
- Just before each write, the lock file and the state directory are checked by identity to be still
  the ones that were locked.

**Not guaranteed**, and documented:

- **Older versions take no lock.** 0.1.19 and 0.1.20 work one after the other, not at the same moment.
  Never roll back while a newer writer is running.
- **Network file systems** are out of scope. A Linux NFS mount with local locking cannot be detected.
- **Power loss**: nothing beyond what the file system provides.
- **A change between the last check and the rename** is not seen.
- **The note and the registry are two writes**, not one. If the second fails the note is kept, the
  outcome is said, and the status is 1.
- **Waiting is not fair.** Under constant load a writer can time out.

## Releases, deployment and recovery

All ten releases are immutable, built and attested by `ws-release.yml`, and pinned by checksum in
`mise.lock`. The evidence records a check of each release's attestation and archive before its
deployment, except for 0.1.15, where it records none. From 0.1.16 on the check has a control: the
same question about another commit, which must fail.

| Release | Stage | Published (UTC) | Change / pin | Deployed | Result |
|---|---|---|---|---|---|
| 0.1.12 | 2.1 | 12-08 08:28 | #209 / #210 | 12-08 | ordinary update, exit 0 on all three |
| 0.1.13 | 2.2 | 12-08 19:58 | #215 / #216 | 12-08 | the same |
| 0.1.14 | 2.3 | 12-09 11:43 | #219 / #220 | 12-09 | the same |
| 0.1.15 | 2.4a | 12-10 14:51 | #224 / #225 | 12-10 | WSL and Windows on the second start (`pull.rebase` with local changes; the Store's `python` alias) |
| 0.1.16 | 2.4b | 12-11 16:25 | #230 / #232 | 12-12 | RHEL stopped on an unfinished mise operation; exit 0 when repeated |
| 0.1.17 | 2.5 | 12-14 11:48 | #237 / #238 | 12-14 | exit 0 on all three |
| 0.1.18 | 2.6a | 12-15 23:23 | #244 / #245 | 12-16 | the same |
| 0.1.19 | 2.6b | 12-17 08:18 | #248 / #249 | 12-17 | held for a decision about a rendered comment on Windows, then exit 0 on all three |
| 0.1.20 | 2.6d | 12-18 21:18 | #253 / #254 | 12-20 | RHEL's connection broke during the update; run again detached, exit 0 |
| 0.2.0 | 2.7 | 12-20 23:08 | #258 / #259 | 12-21 | exit 0 on all three |
| none | 2.8a | | #261, #262, #264 | 12-21, 12-22 | the tree only; production stays on 0.2.0 |

The plan expected seven releases. Splitting 2.4 and 2.6 and adding the lock made it ten.

**State on the hosts** (as last checked there, 2026-12-21 and 22): the released 0.2.0 active on all three;
every managed file matching its source; the backup sets as they were; the WSL host's two local changes
kept. Around each update from 0.1.19 on, the registry, the notes and the run and bench records were
fingerprinted and had not changed. Before that the fingerprints were mostly taken around the checks and
not the update, and one deployment check was not read-only: on 2026-12-08 `ws open --cd` rewrote the
checkout's own entry in each host's registry.

**Recovery**, and how far it was tested:

- **Going back.** Until a stage's Python was deleted, reverting the pin was enough. Since 2.6c, and
  certainly for 0.1.18 and older, the tree has to go back with the pin: an old binary forwards to a
  Python that is gone. The notice and the pointer then answer 127 with the command that repairs it.
  0.2.0 to 0.1.20 or 0.1.19 needs only the pin, because those forward nothing (0.1.19 takes no lock).
  Checked for this document in a scratch copy of `3168d06f` with the pin set back: the released gates
  of 0.1.20 and 0.1.19 accept the tree, and 0.1.18's refuses it and names the missing files. Rollback
  was rehearsed in scratch clones, never on a host; no host has needed one.
- **A missing or outdated pointer**: 127, or 1 with "run mise -C ~ run update". Exercised in scratch.
- **An interrupted update**: on RHEL, updates now run detached with their log and exit status kept on the
  host, after a lost connection hid the result of one.

## Acceptance evidence, by kind

These are kept apart because they prove different things. In this document "agent-operated" means that a
Claude Code agent ran prepared scripts on the host and the owner accepted the record. It is not
a check by the owner.

| Stage | Automated, on the development host | CI | Agent-operated on the hosts, with the released binary | By the owner's own hand |
|---|---|---|---|---|
| 2.1 | 56 completion cases against the Python; 101 Python tests | green | deployment checks on all three; `strace` shows no Python on Linux | 8 checks, Windows console |
| 2.2 | 55 cases | green | the same | none |
| 2.3 | 87 cases; the real fzf on a pseudo-terminal | green | isolated checks on all three | 14 checks, Windows console |
| 2.4a | 88 cases; 20,477 parser lines | green | isolated checks on all three | none |
| 2.4b | 136 cases; 536 Rust tests | green after #231 repaired the Windows job | the same | 21 checks: Windows, and WSL with the real herdr-core |
| 2.5 | 396 transcripts; 548 Rust tests | green | 38/38 WSL, 38/38 RHEL, 27/27 Windows | 32 checks, WSL and Windows |
| 2.6a | 196 records | green | 66/66, 66/66, 57/57; 34/34 with the real mise | 23 checks, WSL and Windows |
| 2.6b | 215 transcripts and 60 of identity; 659 Rust tests | green | 121/121, 121/121, 88/88 | 28 checks, WSL and Windows |
| 2.6d | 697 Rust tests; the 15-part lock matrix | green | WSL all steps. Windows: one step failed on the first run, all passed on the second. RHEL: deployment checks only | none |
| 2.7 | 743 Rust tests; 31 no-Python cases | green | WSL and RHEL 615 passed, 0 failed, 0 not verified. Windows 608/2/1, then 610/0/1 | none |
| 2.8a | 743 Rust tests | green: 100 Python tests and 59 Nushell checks with nothing skipped; the notice on EL8's Python 3.6 | WSL 88/0/1, Windows 61/0/0, RHEL 86/1/1 (a FAIL), then 87/0/3 on the corrected tests; Windows interrupts 20/20 | none |

Things to know when relying on this:

- **The owner did 126 checks by hand**, none of them on RHEL, and none after stage 2.6b. From
  2.6d on the owner accepted agent-operated records.
- **Three accepted results are "INCOMPLETE"** by the procedures' own rule, which allows no unverified
  check: Windows at 2.7 (the bridge's refusal of an old Python could not be shown there; 2.8a removed
  the rule), WSL at 2.8a (the four tests that need the real mise, left out on purpose) and RHEL at 2.8a
  (those four, and two groups that need programs that host does not have). CI runs all of them.
- **The Windows shell functions were read, not run, against the real binary at 2.8a.** CI covers this
  in part: both functions against the binary on Linux, and on Windows PowerShell's only, with a recorder
  in the binary's place.
- **Rust test totals are not one series.** Some stages counted the crate, some the workspace.
- **Each stage was reviewed independently**, some in several passes, and several reviews refused the
  work as it stood. The evidence does not say outright whether a reviewer was a person or an agent, but its
  wording fits agents, so nothing here counts a review as acceptance.
- CI builds its own binary from source. Only the host checks and part of `ws-ci` use the released file.

## Failures, incidents and what they changed

The complete accounts are in the evidence. These are the ones that changed how the work is done, or that
remain unexplained.

| Date | What happened | Effect | What changed |
|---|---|---|---|
| 12-08 | Completion was tested by typing keys into live shells. Ctrl-C closed a menu but left the line, and mistyped commands ran on all three hosts | An entry added to `config.toml` and an empty file, on both Linux hosts. The agent restored the file before asking | No automated key presses on a live home, ever |
| 12-09 | A benchmark opened a real picker on the live Windows home and waited 21 minutes | Nothing typed. That nothing ran is inferred | Benchmarks never rely on terminal detection; every start has a deadline and closed input (#222) |
| 12-10 | Two early test runs asked the real herdr-core for its list, some tens of times | None known. Nobody looked at the core before or after | A test world refuses to start a workspace command unless it is closed off |
| 12-10 | A test failed one time in six. The bridge could lose an interrupted command's status | A rare wrong exit status | Fixed in #226 |
| 12-12 | RHEL's update met an unfinished mise operation. Its recovery data vanished between two looks, and the agent ran the update although the authorisation assumed a recovery | About 45 minutes with a new tree and an old binary, which refused the guarded commands | If the premises of an authorisation change, stop and ask. What cleared the data is **not known** |
| 12-15 | A file search run from the wrong directory deleted 471 fixtures in a worktree; they were restored before anyone was told | None: nothing was committed | Stop, keep the evidence, report, then repair |
| 12-16 | An unquoted heredoc, writing a benchmark script, ran `ws resume --json` twice on the real home | Very probably asked the real herdr-core and set off a network mount. No change found; not claimed that there was none | Scripts are written with file tools or a quoted heredoc; isolation covers preparing a test too |
| 12-17 | A driver typed captured screen text into two scratch PowerShell sessions | None seen | Terminal input is never taken from output |
| 12-17 | An internal path was found in a branch's commit | #248 was squashed. The published branch may still hold it | No internal names in anything public |
| 12-20 | Windows' production-state fingerprint changed during the first 2.6d acceptance run | The registry and records were unchanged. Which entry changed was never found | The run stays a FAIL. A plausible cause (file attributes) was seen a day later and is **not proven** |
| 12-20 | A mutation test cleared a child's environment, and the real `python3 -c pass` ran once | None | Mutations never remove isolation |
| 12-21 | Around the Windows interrupt check, two things in the production state's manifest differed: an attribute bit on 13,168 files, and one directory's recorded size (0, then 40,960) | No content, identity or time differed, and no entry came or went | The owner accepted both as exceptions to that one comparison. The cause of the second is **not known** |
| 12-21 | 2.8a's own tests assumed that programs were absent from the host, first the caches git keeps, then `fzf`, `glow` and `bat` on RHEL | Verification stopped twice; two test-only corrections (#262, #264) | Tests bring their own absences. RHEL's first result stays a FAIL |

Three tests are known to have failed now and then. A broken pipe in `scripts/test-mise-install.sh` and a
Windows interrupt test that depends on timing were left alone on the owner's instruction. A case in
`scripts/test-ws-bench.ps1` ("a found process is stopped only through a handle to the same process") failed
once in CI and was not investigated.

## Limitations and open items

**In what `ws` does:**

1. **"No Python" is shown for what `ws` starts by those names through `PATH` or mise.** The tripwires would not
   see an absolute path, another name, or a start with an emptied environment, nor on Windows a start of
   `py`, which is in a directory searched before `PATH`. A search of the source found no interpreter that
   `ws` would start. It names some only to read them in a tree (the gate).
2. `resume` is no faster than the Python with few records on RHEL and Windows.
3. SIGKILL or a shutdown leaves a run's record saying `running` (it is then shown as interrupted), and a
   backup check's temporary directory. Nothing cleans up later.
4. On Windows a process started in the instant before the job object takes hold can escape it.
5. Checks by path leave short windows in which another process of the same user could swap a file. This is
   not a sandbox.
6. A session's registry entry is necessary to attach, not proof of who made it.
7. On the Linux hosts `ws open --run`, and an `editor` preference, are refused when a session would be
   made, because herdr-core's configuration names no `shell`. That one line of configuration is the owner's
   deferred decision. So a command typed by `ws open` into a real herdr-core terminal has never been
   observed; only stand-ins have shown it.
8. zellij has only ever been a stand-in, as it is not installed.

**In the code:**

9. Comments in `crates/ws/src` still speak of the Python as if it were there, and one names a deleted
   script (`cli.rs`). They wait for a release that touches those files.
10. `WS_FORWARD_SCRIPT` keeps a name that no longer fits.
11. Two ways of waiting for a child exist (`run_within`, `output_within`), with different pauses.
12. The Rust is large for what it does (see "Code removed and added"). A pass to remove what only
    reproduced the Python's accidents is possible once the notice has gone. Not proposed as work here.

**Follow-ups that belong to other phases or to the owner:**

| Item | Where |
|---|---|
| The Windows task for the dependency environments asks for a bare `python`, which can be the Store's alias | Phase 3 |
| `pull.rebase` with local changes stops the update's pull | Phase 4 |
| `tasks/health` needs `wpy` and `python3` for two rows | Phases 3 and 5 |
| Nushell's `ws` on Windows probably sends a small file to the Recycle Bin on each call (inferred, never checked) | Separate; not started |
| Older memory files on `main` still hold an internal server's name | The owner's; known since 2.6b, not touched in this migration |
| Evidence directories, backups and scratch worlds kept on the hosts | The owner's to remove |
| Compiled caches of the deleted Python on the hosts | Harmless; the owner decided to leave them |

## Python that remains

| Use | What | Future |
|---|---|---|
| **Compatibility** | `scripts/ws/ws.py`, the notice (164 lines) | Stage 2.8b |
| **Production** | `scripts/tool-env.py` (334 lines): the Python and language-server environments, on every host | Phase 3 |
| **Production, small** | The Claude Code hooks fall back to `python3` only where `jq` is missing (`secret-guard.sh`, `dangerous-command-guard.sh`, the repository's `lib.sh`, `session-context.sh`, `session-end-notify.sh`) | On no plan |
| **Production, inside other programs** | GDB's own Python runs `gef.py` and `gdbinit`; Herdr's `sessions` mod runs `list.py` on the machine it shows | Stays: those programs' extension languages |
| **Repository maintenance** | The Python inside `scripts/gen-tool-memory.sh` | Phase 3 (amended later on 2026-12-22, by the owner's decision: repaired in phase 3, moved to `wsdev` in phase 6) |
| **Testing** | `tests/ws` (3,159 lines), `crates/ws/tests/support/*.py` (714), `scripts/test-tool-env*.py` | Stays: the owner's decision 5 |
| **Development and CI** | Parts of `check-invariants.sh` and `bump-versions.sh`; `ws-bench-report.py` | Phase 6 for the checks; the rest stays |
| **Third-party** | `glances`, `asciinema`, `harlequin` and basedpyright are installed from PyPI, with mise's Python; the `wpy` environment is a Python for the person's own scripts | Stays: the product, not a dependency of ours |

So mise's Python cannot leave the tool list after phase 2, and will not after phase 3 either: the
person's environment and four tools need it. What phase 3 can end is needing a Python to *provision*
a host.

## Did phase 2 meet its objectives?

| Objective | Verdict |
|---|---|
| Every first-party `ws` command native, on EL8, EL9 under WSL and Windows | Met |
| No Python for any `ws` command | Met, for what `ws` starts itself |
| Behaviour preserved, or changed only by decision | Met. The changes are many, and each was put to the owner |
| Concurrent use of the registry made safe | Met on local file systems, between versions that lock. Not exercised on RHEL |
| `main` working throughout; each stage reviewable and separately approved | Mostly. For part of 2.4b the Windows Rust job could not start, because of the runner's image (#231). Three pull requests were very large to review: 2.4b, 2.5 and 2.6a each added 4,900 to 5,800 lines to `src` |
| Faster | Met on Linux for everything but `resume` without records on RHEL. On Windows met for everything measured but `backup` and small `resume` lists (`health` was not measured); commands that ask mise gained 1.2 to 1.4 times over the Python alone |
| Simpler | Mixed. Simpler: one program, one runtime, no dispatcher deciding who serves a command, no lookup of an interpreter, shell functions that look nothing up. Not simpler: nine times the lines, a release and a pin for every change, and a body of frozen records that must be kept |

## Recommendation

**Phase 2 satisfies its completion criteria. I recommend accepting it as complete**, on this basis:

- all five technical criteria are met on `main` and on the three hosts;
- stage 2.8b stays deferred, with its own date and its own approval. Until then the notice is the one
  remaining piece of the old program, and it runs nothing by itself;
- the limitations above are accepted as known. None of them blocks daily use, and none is hidden behind a
  passing test.

Acceptance would not authorise stage 2.8b, any of the optimisations listed, or phase 3's
implementation. For phase 3, three lessons carry over:

1. **Decide what not to reproduce before writing it.** Phase 2 copied the Python exactly by default,
   and paid for it in code.
2. **Split large stages at the plan**, not at the review.
3. **Build the closed-off test world first.** Most of the incidents came from tests and
   measurements, not from the program.
