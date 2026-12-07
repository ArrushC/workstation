# ws in Rust, phase 2: what was built and what was measured

Plan: `../plans/2026-12-07-ws-phase2-cli.md`. One section per stage, in the order they
happened. What ran on a host, what ran in isolation and what CI ran are kept apart.

## Stage 2.0: preparation (repository only, no release)

Authorised by the owner on 2026-12-07, with the plan. Nothing under `crates/ws/src`, no
manifest, no lock file and no workflow is changed.

### The differential harness

`crates/ws/tests/support/worlds.rs`, used by `crates/ws/tests/phase2.rs`.

- **Two worlds.** A case is a function that builds a scratch home, checkout, state and
  configuration. It is called once per side, into separate directories. The Python is
  copied into each world's checkout with a small fixture catalogue beside it (the Python
  finds its catalogue beside itself), so it reads nothing of the real one.
- **What a run yields**, all compared: stdout, stderr, exit status, every call to a
  stand-in (argv and chosen variables), the `WS_OUT` hand-back, and every file under the
  world with its content and, on Unix, mode.
- **One normalisation:** the world's own path, however written (native, forward slashes,
  JSON-doubled backslashes), becomes `<ROOT>`; line endings become `\n`. A test holds it to
  that: a different path under the root, a different number, a different word, a different
  time and a path outside the root all stay different.
- **Which side answered is shown.** The Python is started as itself (interpreter and
  `ws.py`, no `WS_SELF`, no pointer in the scratch home). For a command the binary lists
  as its own, the binary runs with an interpreter that records being started and exits 97.
  A test shows all three facts: a native command never starts it; a forwarded one does and
  returns 97; the Python asked for a command it no longer has refuses (127) and prints
  nothing that could be taken for an answer.
- **Stand-ins are `wsfake`**, the program the Rust suite already builds for both platforms,
  so the same cases run natively on Windows CI.
- **The cases change role by themselves.** While the binary forwards a command, a case
  compares the Python with the path every shell takes today. When the binary lists the
  command in `NATIVE`, the same case becomes the differential test, with the trap
  interpreter, and no edit. When the Python no longer has it, the case fails by name,
  asking for its guarantee to be mapped to a Rust test and the case removed.

### Characterisation: completion, help, actions

57 cases, 51 of them with a snapshot of the Python's behaviour
(`crates/ws/tests/fixtures/phase2/snapshots`):

| Group | Cases | What they fix |
|---|---|---|
| Completion | 34 | subcommands (the hidden ones stay hidden); project names from the default root, two levels down, the registry and zoxide; flags and their prefixes; dotfile targets through `mise dot status --json`; the word lists of `runs`, `bench`, `backup`, `debug`, `services`, `resume`, `health`; an unknown command; mise failing or printing rubbish; an unreadable `projects.toml` |
| Help and usage | 8 | the cheatsheet for zsh, bash, Nushell, PowerShell and no shell; extra words; `--help` and `-h` |
| Actions | 9 | the list, the JSON, per shell, search words, a synonym, two words, no match, discovered mise tasks with a curated one replacing its task, mise failing |
| The real catalogue | 6 | `help` in the four shells and `actions` both ways, the two sides against each other, no snapshot (that file changes often) |

Things the snapshots put on record that the port has to decide about, each at its stage:

- An unreadable `projects.toml` prints the Python TOML parser's own message
  (`…: Invalid value (at end of document) (ignored)`) and completion goes on. A Rust parser
  words the reason differently; the line's shape and the "ignored" stay.
- Completion of project names starts zoxide once (`query --list --score`); of dotfile
  targets, mise once; of everything else, nothing.
- `ws actions` shows the editor an `edit` action would start, so its text depends on
  `EDITOR`; the harness fixes it.
- A word after a flag still completes as a project (`open --cd a`).

Snapshots with paths or OS-filtered content are consulted on Unix only (22 of the 51); on
Windows those cases still run and are compared between their two sides.

### The transitional lint rule

`scripts/lib/ws-ported.sh`, called by `check_ws`: `core.PORTED` is a subset of `cli.rs`
`NATIVE`, and a native command that is not ported still has its branch in `cli.py`. It
replaces the rule that the two lists are equal, which could not hold between a command's
release and the deletion of its Python. `scripts/test-ws-ported.sh` (lint): the lists equal;
native with its Python still there; after it has joined `PORTED`; ported before the binary
has it (refused); native, not ported and no branch (refused); two at once; either list
unreadable (refused, not treated as empty); and the real files.

### The benchmark method

`scripts/ws-bench.sh` (Linux), `scripts/ws-bench.ps1` (Windows),
`scripts/ws-bench-report.py`. The phase 1 method made repeatable: hyperfine with no shell
in between, 5 warm-ups, 40 runs (30 on Windows), output discarded; the binary and,
optionally, the Python started directly; the parts once per run (the binary starting, mise
starting, mise finding Python, mise's dotfile status, the interpreter starting); on Linux
the number of times each side starts mise. Before timing a case it runs both sides once and
refuses to go on if they exit differently or print different bytes. It writes only under
its output directory. `scripts/test-ws-bench.sh` (lint) drives it with stand-ins.

Run for real, as a check of the scripts and not as a result (few runs, one command each):
in the WSL scratch home and, read-only against a copy of the state, on the Windows host;
both wrote their results and the report read them. The baselines for stage 2.1 are taken
at stage 2.1, with the full run counts.

### The release-policy verification this stage carries

This stage adds integration tests and fixtures under `crates/ws/tests` and changes nothing
that is a release input. It is the genuine test-only change the release policy was waiting
for.

| What must be true | Result |
|---|---|
| No release input differs from `ws-v0.1.11` | `git diff --quiet ws-v0.1.11 HEAD -- <the eight inputs>`: no difference |
| The version stays 0.1.11 | `crates/ws/Cargo.toml` and `Cargo.lock` untouched |
| `wsdev version-check` passes without a bump | "compared against ws-v0.1.11", "ok: crates/ws declares 0.1.11", exit 0 (locally, and CI's `version-rule` job) |
| `wsdev release-state` | `duplicate` |
| The suites run all the same | `ws-ci`: the Rust suite on Linux and Windows, the Python suite and Nushell checks through the built binary; `ws-compat`; lint |
| No executable is published | to be confirmed after the merge: `ws-release` is not started by this push (its path filter), the daily run answers `duplicate`, and the newest release stays `ws-v0.1.11` |
