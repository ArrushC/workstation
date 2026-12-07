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
  stand-in (argv and chosen variables), the `WS_OUT` hand-back, and everything under the
  world afterwards: each file with its content and, on Unix, mode; each directory, an empty
  one included; each link with where it points.
- **Where a case runs.** Inside the world's checkout, which is made a git worktree, so
  that "the project the current directory is in" is always that checkout (never counted as
  a project) and never something above the temporary directory. The suite passes with the
  temporary directory inside a repository.
- **Two kinds of comparison, kept apart.**
  - *What a program prints* (stdout, stderr, and the stand-ins' call records and the
    hand-back file, which are text written for a reader) is compared as text: the world's
    own path, however written (native, forward slashes, JSON-doubled backslashes), becomes
    `<ROOT>`, and `\r\n` becomes `\n`, because a Windows program's text streams write it.
    A test holds this to hide nothing else: a different path under the root, a different
    number, word or time, and a path outside the root all stay different.
  - *What is left on disk* is compared as bytes. Nothing is decoded and no line ending is
    touched; the single replacement is the world's own path, as a byte sequence. A test
    shows that two files differing only in an invalid UTF-8 sequence, in `\r\n` against
    `\n`, in a final newline or in a NUL are reported, that the two invalid sequences are
    shown as different bytes, and that bytes around a replaced path are kept.
- **Permissions.** Unix permission bits are recorded for files and for directories (a
  directory made 0755 on one side and 0700 on the other is a difference, with a test). On
  Windows the bits are recorded as 0 for everything: access there is by ACL, which the
  harness does not read, and no equivalence is claimed.
- **Which side answered is observed on every case.** The Python is started as itself
  (interpreter and `ws.py`, no `WS_SELF`), in a world with no active `ws` at either place
  one could be: `~/.local/bin/ws` under the scratch home, and on Windows
  `%LOCALAPPDATA%\workstation\bin\ws.exe`, with `LOCALAPPDATA` pointed into the world (the
  harness asserts both are absent). The binary is first run with an interpreter that
  records being started and exits 97: if it was never started, the binary answered alone
  and that run is the Rust side; if it was, the binary forwards the command and the
  comparison is with the binary forwarding to the real Python, in a world of its own.
  Nothing is read from the binary's lists of commands to decide this, so it holds for the
  routes that are not command names too (`--help`, the palette); the lists are checked
  against what was observed. A test shows the three facts the method rests on: a native
  command never starts the interpreter; a forwarded one does and returns 97; the Python
  asked for a command it no longer has refuses (127) and prints nothing that could be
  taken for an answer.
- **Stand-ins are `wsfake`**, the program the Rust suite already builds for both platforms,
  so the same cases run natively on Windows CI.
- **The cases change role by themselves.** While the binary forwards a command, a case
  compares the Python with the path every shell takes today. When the binary answers it
  alone, the same case is the differential test, with no edit. (That second role has not
  been exercised yet: no command is both native and still in the Python.) When the Python no longer has it, the case fails by name,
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
- "The project the current directory is in" is never this checkout, but the Python decides
  that by comparing a resolved path with `WS_REPO` as given. Where the checkout is reached
  by another spelling (a Windows short name, a link), the checkout is taken for a project
  and its tasks are listed twice over. Windows CI showed this when the harness first ran
  commands from inside the checkout; the harness now builds its worlds under the temporary
  directory's resolved name. Whether the Rust keeps or corrects this is for stage 2.2.

Snapshots with paths or OS-filtered content are consulted on Unix only (22 of the 51); on
Windows those cases still run and are compared between their two sides.

### The transitional lint rule

`scripts/lib/ws-ported.sh`, called by `check_ws`: `core.PORTED` is a subset of `cli.rs`
`NATIVE`; a native command that is not ported still has its branch in `cli.py`, and where
that branch loads a module named after the command, the module's file is there; and every
command in either list is one of `cli.py`'s `SUBCOMMANDS`. It replaces the rule that the
two lists are equal, which could not hold between a command's release and the deletion of
its Python. `scripts/test-ws-ported.sh` (lint): the lists equal; native with its Python
still there; after it has joined `PORTED`; ported before the binary has it (refused);
native, not ported and no branch (refused); the branch's module gone (refused); a native
command missing from `SUBCOMMANDS` (refused); two at once; a name with a digit; a comment
inside the list; either list unreadable (refused, not treated as empty); and the real files.

What it is not: proof that a branch's code works. Compared with the equality it replaces,
it no longer catches a command left out of `PORTED` by mistake while a branch still names
it and that branch's code is partly gone. That is what the dependency audit and the suites
are for (plan, section 6a). The three routes that are not command names are not expressed
in it yet; the dispatcher change of section 6b extends it.

### The benchmark method

`scripts/ws-bench.sh` (Linux), `scripts/ws-bench.ps1` (Windows),
`scripts/ws-bench-report.py`. The phase 1 method made repeatable: hyperfine with no shell
in between, 5 warm-ups, 40 runs (30 on Windows), output discarded; the binary and,
optionally, the Python started directly; the parts once per run (the binary starting, mise
starting, mise finding Python, mise's dotfile status, the interpreter starting); on Linux
the number of times each side starts mise. Before timing a case it runs both sides once;
if they exit differently or print different bytes (either stream), that case is not timed,
the comparison file says so and the run fails. A case's arguments are plain words, so what
is checked and what is timed are one command line; paths are quoted for hyperfine, so a
space in the home is harmless; a hyperfine failure fails the run. It writes only under its
output directory, which it makes absolute. Results are named `<label>@<case>@<side>`, so a
label or case with hyphens cannot be split wrongly, and the report refuses two results for
one column instead of overwriting. `scripts/test-ws-bench.sh` (lint) drives all of this
with stand-ins.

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
