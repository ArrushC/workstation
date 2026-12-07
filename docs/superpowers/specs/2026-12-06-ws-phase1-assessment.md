# ws in Rust, phase 1: final assessment

Phase 1 moved the dotfile core of `ws` from Python to the Rust program in `crates/ws`, in
stages 1 to 9.2 (design: `2026-12-04-ws-rust-design.md`; plan:
`../plans/2026-12-04-ws-phase1-dotfile-core.md`; what was measured at each stage:
`2026-12-04-ws-phase1-evidence.md`). This is the assessment at the end of stage 9.2,
2026-12-06. Figures are measured unless a sentence says otherwise.

## Summary

- The eight dotfile commands and both bootstrap hooks run only in the binary. Their Python
  is deleted.
- Every host installs a released, attested binary through mise; no host builds it.
- The same workloads are 1.6 to 2 times faster than the Python alone on Linux, and 2.5 to
  3 times faster than what the old shell function actually ran. On Windows the gain is 1.2
  times, because mise's own status call dominates there. `baseline status`, which calls
  nothing else, is 30 to 80 times faster on Linux and 6 times on Windows.
- On Linux, forwarded commands, completion and shell start-up are unchanged in speed. On
  Windows, forwarded commands through the binary are about twice as slow as Python started
  directly (measured); how they compare with the old Windows shell function, which also
  asked mise for Python on every call, was not measured.
- The code is larger, not smaller: about 9,700 lines of Rust (tests apart) replaced about
  1,900 lines of Python and added a gate, a pointer and a Windows process supervisor that
  had no Python counterpart.
- The objective was architectural simplification. It was met in the runtime path and in
  what a fresh host needs; it was paid for in program size and in a release-and-pin step
  for every change to the program.

## What moved to Rust

| Area | Where | Was |
|---|---|---|
| `ws edit`, `diff`, `status`, `record`, `update` (pass-through to mise) | `commands.rs` | `wslib/commands.py` |
| `ws baseline record / snapshot / status` (the post- and pre-apply hooks) | `dotfiles/hook.rs`, `model.rs` | `cli.baseline`, `wslib/dotfiles.py` |
| `ws apply` (wsa) | `dotfiles/apply.rs` | `wslib/apply.py` |
| `ws reconcile` (list, json, record, apply, merge, the fzf picker and its previews) | `dotfiles/reconcile.rs`, `session.rs`, `ui.rs` | `wslib/reconcile.py` |
| The baseline store, its lock and backup sets | `dotfiles/store.rs`, `backup.rs`, `pyjson.rs` | `wslib/baseline.py` |
| Unified diffs, patch application, three-way merge | `dotfiles/diffs.rs` | `wslib/diffs.py` |
| Paths, private files, atomic writes, fingerprints, process start | `core/` | parts of `wslib/core.py` |

New in Rust, with no Python predecessor:

- **`ws check-repo`**, the compatibility gate (`checkrepo.rs`, `shell.rs`): seven contracts a
  tree must meet for a given binary to operate it. CI runs the pinned binary's gate on
  every pull request.
- **`ws activate`** and the pointer (`pointer.rs`): the link `~/.local/bin/ws` on Linux, a
  verified copy on Windows.
- **Forwarding** (`forward.rs`, `core/process.rs`): handing what is not ported to the
  Python; on Windows a supervisor that leaves Ctrl-C to the child and takes the child down
  if `ws.exe` is killed.
- **`crates/wsdev`**: the release rules (version check, pin), never shipped.

## What remains

**Python (`scripts/ws`, 2,352 lines; was 4,157 before phase 1):** the palette and its
catalogue (`palette.py`, `catalog.py`), `ws open` and workspaces (`workspace.py`), `help`,
`actions`, `health`, `complete`, `runs`, `bench`, `resume`, `backup`, `services`, `debug`,
the `_preview` callbacks, and the dispatcher (`cli.py`, `core.py`, `ui.py`). Also the bridge:
`ws.py` run by a shell that was open before stage 9.1 sends the eight commands to the
pointer. Python remains a requirement for all of these.

**Bash (61 lines in the three hook tasks):** `tasks/dotfiles-snapshot`, `dotfiles-baseline`,
`ws-activate`: find the pinned binary through `mise where`, install it if absent, run it.
The `ws` function in `zshrc.tera` and `bashrc.tera` (about 20 lines each): start the pointer
by path, then do what a child cannot (change directory, fill the prompt). Completion
functions that call `ws complete`. The pin automation (`scripts/ws-pin*.sh`,
`ws-pinned.sh`, `ws-production-approved.sh`, `ws-install-check.sh`: 847 lines) is CI's.

**PowerShell (130 lines in the three hook scripts) and Nushell:** `scripts/ws-dotfiles-
snapshot.ps1`, `ws-dotfiles-baseline.ps1`, `ws-activate.ps1`; the `ws` function and
completer in the PowerShell profile and in `config.nu`; `ws-install-check.ps1` (CI).

## Lines of code

Counted with `wc -l` at the end of stage 9.2, and `git diff --shortstat` from `c14b3dd` (the
commit before the first Rust) for the totals.

| | Lines |
|---|---|
| Rust, `crates/ws/src`: all | 13,483 |
| of which outside the in-file test modules | 9,659 |
| of which the gate and its shell reader (`checkrepo.rs`, `shell.rs`) | 2,276 |
| of which the pointer (`pointer.rs`) | 517 |
| Rust, `crates/ws/tests` (integration tests and their support) | 8,902 |
| Rust, `crates/wsdev` | 663 |
| Python removed by phase 1 from `wslib` + `ws.py` (4,157 to 2,352) | 1,805 net |
| Python tests (2,521 before phase 1; 3,154 before stage 9.2; now) | 2,034 |
| Stage 9.2 alone, documents apart | +707, −5,251 across 39 files |
| Phase 1 as a whole, documents included, before this file | +33,076, −3,189 across 135 files (stage 9.2's part included) |

Read plainly: the six deleted Python modules were 1,833 lines. The Rust that does the same
work (`dotfiles/`, `commands.rs`, `core/`, `ui.rs`) is about 6,500 lines outside tests,
roughly three and a half times as much. Some of that is the language; a good part is
behaviour the Python did not have: failing closed when a check cannot run, reading mise's
status strictly, an index kept byte-compatible with a second writer, Windows path and
process handling, and messages for every stop. Tests are larger than the code they test.

## Measured performance

Method, hosts, every figure and the per-part breakdown are in the evidence file ("Stage 9.2:
Performance"). In short, mean wall time in milliseconds, hyperfine, 40 runs (30 on Windows)
after 5 warm-ups, the stage 6 Python against the released 0.1.9 on the same home and state:

| Command | WSL: Python / as the shell ran it / Rust | RHEL 8.10 | Windows 11: Python / Rust |
|---|---|---|---|
| `status --json` | 107 / 167 / 67 | 226 / 359 / 120 | 374 / 311 |
| `reconcile --list` | 143 / 210 / 83 | 365 / 506 / 196 | 469 / 403 |
| `baseline status` | 48 / 107 / 1.3 | 137 / 265 / 4.3 | 111 / 19 |
| `baseline snapshot`, nothing to back up | 135 / 192 / 67 | 350 / 471 / 178 | 467 / 391 |
| `apply`, refused without a terminal | 144 / 220 / 82 | not measured | not measured |
| `help` (forwarded) | 54 / 114 / 110 | 145 / 280 / 266 | 115 / 223 (direct Python, not the old shell path) |
| `complete op` (forwarded) | 41 / 99 / 97 | 94 / 223 / 221 | 94 / 211 (direct Python, not the old shell path) |
| zsh start (old rc / new rc) | 474 / 476 | not measured | n/a |
| bash start (old rc / new rc) | 315 / 318 | not measured | n/a |
| the binary starting (`ws --version`) | 0.4 | 0.7 | 17 |

Where the improvement comes from, largest first on Linux:

1. **Not asking mise where Python is, on every call:** 56 ms (WSL), 124 ms (RHEL), 94 ms
   (Windows). The old shell function did this before any work.
2. **No interpreter start and no imports:** 37 ms (WSL), about 70 ms (RHEL, Windows).
3. **The work itself:** a few milliseconds either way, except where there is nothing else
   (`baseline status`).

What did not change: the one `mise dot status --json` every status-reading command makes (58
ms on WSL, 123 on RHEL, 279 on Windows), which is now most of a native command's time
(about 87 per cent on WSL, 90 on Windows); and, on Linux, forwarded commands (still one
`mise which` and one Python), completion and shell start-up.

Windows forwarded commands need their own sentence. The Windows column above sets the
binary's forwarding against Python started directly, and forwarding is the slower of the
two by a factor of about two (`help` 115 to 223 ms, completion 94 to 211 ms). That is a
measured slowdown against direct Python. It is not a measurement against the old Windows
shell function, which was never timed as a whole. A second session (in the evidence) timed
a stand-in for that old path and found forwarding 10 to 20 per cent faster than the
stand-in, but the stand-in starts a process the old function did not, so it does not
settle the question. Whether Windows forwarded commands got faster or slower than they
were is not known.

Limits of these figures: one run per host, minutes apart, on machines doing other things
(standard deviations of 5 to 15 per cent are in the evidence); the RHEL and Windows runs
used the real home read-only, so `apply` and shell start-up were not measured there.

## Executable size and distribution

| | |
|---|---|
| Linux binary (`x86_64-unknown-linux-musl`, static, stripped) | 1,704,792 bytes; download 817,494 bytes (tar.gz) |
| Windows binary (`x86_64-pc-windows-msvc`, static CRT) | 1,790,976 bytes; download 793,785 bytes (zip) |
| Direct dependencies | 5 (`anyhow`, `chrono`, `serde_json`, `sha2`, `toml`); 85 packages in `Cargo.lock` |
| Installed copies per host | one per pinned version under mise's installs; on Windows one more, the active copy |
| For scale: mise's Python 3.14.8 install on WSL | 114 MB |

Distribution overhead, as it works today:

- A change to the program is three steps: the change with a version bump, the release
  (built, attested and published by `ws-release.yml`, immutable), and the pin pull request
  that hosts follow. Ten releases (0.1.0 to 0.1.9) were made in phase 1; 0.1.10 follows
  this stage. Two of the eleven (0.1.8 and 0.1.10) changed tests only, and part of 0.1.7 was
  the repair of a test: tests live under `crates/ws`, which is a release input.
- Installation is a download of under 1 MB, verified against the lock and the release
  attestation. A fresh host gets it in the pre-apply hook, before the tools phase.
- Rust is not installed on any host. CI builds on Linux and Windows.

## Compatibility and regression coverage

- **CLI contracts:** each ported command was compared with the Python, output and exit
  status, on shared scenarios at the stage that ported it (stages 2 to 6), and again for
  the benchmark inputs here (identical bytes). Deliberate differences are recorded in the
  evidence, the main one being design 5.4: a pre-apply check that cannot run stops the
  apply, where the Python let it go ahead with a warning.
- **State formats:** the baseline index is written byte for byte as the Python wrote it,
  unknown fields and number spellings preserved; backup sets and their manifests are the
  same layout. No host's state was migrated or rewritten.
- **Platforms:** released binaries ran on EL8 (glibc 2.28, a directory-backed account), EL9
  under WSL, and Windows 11; CI installs the pinned release cold in AlmaLinux 8 and 9
  containers and on Windows for every pull request.
- **Old shells:** a shell open across the stage 9.1 update keeps working through the
  bridge; verified in shells that really survived an update, and accepted by the owner.
- **Tests now:** 305 Rust tests on Linux (Windows runs its own set, including the hook
  wrappers under real mise and the forwarder's supervision); 99 Python tests, 12 of which
  need a binary and run in `ws-ci`; 38 Nushell checks, 11 of which need a binary; the
  upgrade matrix (9 revisions on Linux, 8 revisions and 2 shells on Windows); 132 checks of
  the pin automation. The table mapping each of the 76 deleted Python tests to its Rust
  test is in the evidence.
- **The gate:** `ws check-repo` by the pinned binary on every pull request. It was not
  relaxed in this stage; the released 0.1.9 accepts the cleaned tree as it is.

## Limitations and technical debt

1. **Two runtimes remain.** Until phase 2 a forwarded command needs mise's Python, and pays
   a `mise which` each time. The Python cannot run a dotfile command and the binary cannot
   run the palette.
2. **The bridge** (`ws.py` sending ported commands to the pointer) exists for shells opened
   before stage 9.1. Removing `ws.py` in phase 2 breaks those shells until they are
   reloaded; that needs a notice.
3. **Tests are release inputs.** A test-only change under `crates/ws` forces a release and
   a pin. It has happened twice outright (0.1.8, 0.1.10). The owner has decided (2026-12-07)
   that independent test-only changes should not need a production release, while anything
   that can affect the shipped executable stays a release input, the compatibility fixtures
   under `crates/ws/tests` that are embedded in the program included. A separate proposal
   for that boundary is to be approved before anything changes.
4. **The gate's exact comparisons** (hook files byte for byte, allow-lists for config tables,
   settings and environment variables) make a change to any of them a release first. This
   is the recorded phase 4 follow-up.
5. **Python tests that need a binary** are skipped by lint and run only in `ws-ci` (on
   Linux). The Python suite does not run on Windows at all: its stand-ins are bash scripts.
6. **mise's status call dominates** native commands, most of all on Windows (279 ms).
   Nothing in phase 1 addressed it.
7. **Endpoint protection** on the corporate hosts: both executables installed and ran. What
   the protection did was never observed and is not claimed.
8. **Windows is a best-effort supervisor.** The Job Object and console handler cover Ctrl-C
   and the death of `ws.exe`; the documented gaps (a child that breaks away, a hard kill
   between start and assignment) remain.
9. **Outstanding on the WSL host, outside the migration:** the system steps of the update
   (dnf batch, `/etc/wsl.conf`) were skipped for want of a sudo password.
10. **Small, noticed, left alone:** the `scripts/test-mise-install.sh` broken-pipe flake;
    a `BrokenPipeError` message when a forwarded command's output is cut short on Python
    3.13; PowerShell's `TabExpansion2` returning unfiltered candidates when driven
    non-interactively (interactive completion was confirmed working by the owner).

## Did phase 1 meet its objectives?

| Objective | Verdict |
|---|---|
| The dotfile core is one native program, built in CI, released immutably with attestations, pinned and installed by mise | Met |
| CLI contracts, state formats and user data preserved | Met; the deliberate differences are recorded and were approved |
| EL8, EL9, WSL and Windows | Met, verified on a host of each |
| `main` stays working; each stage reviewable and merged on the owner's word | Met; every stage was its own pull request |
| Architectural simplification, not Rust for its own sake | Partly. Simpler: the hooks no longer need a Python before the tools phase and no longer pass silently when they cannot run; a native command starts one process instead of mise, Python and the script; the shells' functions look nothing up. Not simpler: more code, a second language, a release for every change to the program, and a gate that must be kept in step |
| Performance | Native commands improved on every host, modestly on Windows. Forwarded commands and shell start unchanged on Linux. Windows forwarded commands: about twice as slow as direct Python, and not measured against the old shell path |

## Final acceptance (2026-12-07)

`ws-v0.1.10` is released (immutable, attested) and pinned on `main` (`3561140`), and the
cleaned repository is deployed on the WSL, RHEL 8.10 and Windows 11 hosts. On each: the
ordinary update ran to exit 0, the pre-apply hook ran the pinned binary, the active
executable is 0.1.10 and is byte for byte the released one, the binary's gate accepts the
live checkout, native and forwarded commands, exit statuses, the directory hand-back, a
conditional `wsa` and the pre-9.1 shell function all behave as before, and no state, backup
or local change was lost. Missing and outdated pointers were exercised in a scratch home:
each stops with the command that repairs it (127, or 1 for an outdated one), and that
command repairs it. The detail, separated into host verification, isolated testing and CI,
is in the evidence file ("0.1.10 released and pinned; the cleaned tree deployed").

**Blockers: none.** Phase 1 is complete as planned.

Open items that are not blockers:

- System provisioning steps skipped on WSL and, for this update, on RHEL (no elevation was
  requested). The owner's ordinary update at a terminal applies them.
- Not exercised on the hosts against the cleaned tree: the palette's dispatch (covered by
  the pty tests through the released binary) and interactive completion on RHEL and Windows.
- Endpoint protection behaviour was not observed.
- The limitations listed above, which are the starting point for phase 2 and for the
  release-policy refinement.

## Recommendations for phase 2

In the order they would pay back:

1. **Port completion first.** It is the one forwarded command people run constantly, it is
   small, and it costs 100 to 220 ms on Linux today, nearly all of it mise and Python
   starting. A native completion would start neither; what it would then cost has not been
   measured. Its flag lists already name the native commands.
2. **Port `help` and `actions`** (the catalogue reader): small, read-only, and they remove
   the most visible wait after completion.
3. **Then the palette and `ws open`**, the bulk of what remains, with the fzf previews.
   The less used commands (`runs`, `bench`, `resume`, `backup`, `services`, `debug`) are
   not exempt: the objective remains to replace every first-party Python implementation
   with Rust, keeping the shell adapters. Where they fall in the order is for the phase 2
   plan. (An earlier draft of this document suggested they might stay in Python; the owner
   corrected that.)
4. **Remove `ws.py` and the bridge last**, with a notice that open shells must be reloaded,
   and only once the pointer has been everywhere for a while.
5. **Before phase 2 starts:** the release-policy refinement (limitation 3) as its own
   approved proposal, and a view on how much of the gate's exact comparison to keep
   (phase 4's question, but phase 2 will touch the same lists).
6. **Keep measuring on the same footing.** The benchmark script and its inputs are simple
   enough to repeat; the per-call `mise which` for forwarded commands disappears by itself
   as commands are ported, so it needs no separate optimisation.

Performance work beyond the migration is a separate subject, not folded into phase 2. The
measurements point at two things outside ws's own code: starting mise (the status call and
the Python lookup) and starting a process on Windows.

Phase 2 has not been started. Its sequencing is for its own plan, approved separately.
