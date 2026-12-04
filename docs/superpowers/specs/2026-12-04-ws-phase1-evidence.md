# ws Phase 1: evidence

Plan: `docs/superpowers/plans/2026-12-04-ws-phase1-dotfile-core.md`. Every entry is labelled
**verified** (run; where and what it printed), **from documentation** or **not testable
here**. Status: stages 1 and 2 done; later stages are added as they land.

## Stage 1: the real executable, as a forwarder (#181, release 0.1.0)

| Exit criterion | Label | Result |
|---|---|---|
| `ws-v0.1.0` published, immutable, attested | verified (GitHub Actions run 47375330125) | built from `8ea1913`; both assets; `gh attestation verify` exits 0 for both; the Linux archive lists exactly `ws` |
| The pin PR moved to 0.1.0 and stayed a draft titled `[not for merge]` | verified | #175 `[not for merge] chore(ws): pin ws-v0.1.0`, draft; the pin job logged `release to propose: 0.1.0; pin branch: 0.0.3; PR: 175 (draft: true); production: false -> rewrite` |
| `production-pin` fails for the intended reason | verified | "The first production pin is not approved yet (phase 1, stage 7): PRODUCTION=0 in scripts/ws-pin.sh" |
| Install checks on EL8, EL9, Windows | verified (containers; Windows runner, PowerShell 5.1.26100) | `ok cold: mise 2026.12.0 alone installed only github:ArrushC/workstation 0.1.0, which runs`; `ok tamper`; `ok scratch-config`; Windows `ok cold`, `ok tamper` |
| No placeholder proposed | verified | no open PR pins `0.0.x`; `skip prune: no release older than the pinned 0.1.0 (and not a placeholder) exists yet` |
| No workstation changed | verified | `main` pins nothing; the binary is not installed on the WSL host; the only new file a bootstrap could see is `tasks/rust-toolchain`, which nothing runs |

Behaviour of the forwarder, verified on WSL AlmaLinux 9.8:

- The whole Python suite passes as itself and again with every black-box call going through
  the binary (`WS_BIN`), including the real-mise class and the fzf tests on a pty.
- Cost of a forwarded command: `ws help` 142 ms against 81 ms for `python ws.py help`. The
  difference is the `mise which python3` lookup, which today's shell wrapper also makes, so a
  forwarded command costs what `ws` costs today. Not optimised: forwarding goes in phase 2.
- `tasks/rust-toolchain` run with scratch directories: the toolchain installed in 12 s and
  all four lock files were byte-identical afterwards.

Independent review before the merge: nothing that could pin a placeholder or produce a
non-draft pin PR. Fixed from it: the prune check would have installed 0.0.3; `production-pin`
would have stayed red after a promotion; forwarding on Unix now replaces the process; a wide
Windows exit code cannot become 0; the Python no longer passes its hand-off variables on to
programs it starts.

Not yet verified: the `promote` path of the pin job against GitHub (first exercised at stage
7.2); anything on a real Windows or EL8 host (first at stage 7.2).

## Stage 2: commands mise implements, and the pin check (release 0.1.1)

`edit`, `diff`, `status`, `record` and `update` are the binary's own. Both `NATIVE` lists
name them; `native_lists_agree_and_partition_the_commands` holds the lists equal.

| What | Label | Result |
|---|---|---|
| Same behaviour as the Python | verified (WSL and CI; differential harness) | 10 cases over the five commands: identical stdout, exit status and `mise` argument vector, including a failing mise, arguments with spaces and `--` |
| The palette reaches the binary for these commands | verified | every catalogue action whose first word is a native command, dispatched through `palette.dispatch`, ends in the binary with one hand-off |
| `update` is not blocked by a marker | verified | `update_still_delegates_with_the_marker_set` |
| An older released binary refuses repo commands but still updates | verified | `an_older_binary_refuses_repo_commands_but_runs_update`: `check-repo` exits 1 naming `mise -C ~ run update`; `update` and `status` still reach mise |
| The Python suite, both ways | verified (WSL) | 140 tests pass as Python and 140 through the binary |

Performance, same workload, same host (WSL AlmaLinux 9.8), real mise, hyperfine, 15 runs
after 3 warm-ups:

| Command | Mean | Note |
|---|---|---|
| `mise -C ~ dot status --json` | 73.3 ms ± 5.8 | what mise itself takes |
| `ws status --json`, binary | 74.4 ms ± 6.1 | about 1 ms over mise |
| `python ws.py status --json` | 127.7 ms ± 9.5 | the same command in Python |
| the shell's path today (`mise which python3`, then Python) | 217.2 ms ± 13.6 | what typing `ws status --json` costs now |

Nothing uses the binary on a host yet, so no user sees this difference until stage 9.

Found in the independent review and fixed before the merge:

- **A hand-off loop between versions.** Python held its own static list of the commands to
  hand back. A released binary older than the checkout (0.1.0, which runs none of these five
  itself) would have forwarded `status` to Python, been handed it back, and repeated until the
  depth limit: `ws update` included. Nothing was pinned, so no host could meet it. Now the
  binary names its own commands when it starts Python (`WS_NATIVE`) and Python hands back only
  those. Verified: `forwarding_names_the_native_commands`,
  `test_an_older_binary_is_not_sent_what_it_does_not_run`; and 0.1.0 sets no such variable,
  so beside this checkout it is handed nothing back.
- The differential test fails in CI when it cannot run, instead of skipping unseen.
- `check-repo <dir>` reads the pin from `<dir>`, not from the home checkout.
- The hand-off variables are removed from mise's environment.

Differences from the Python that are deliberate, each small and none in stdout or in an exit
status mise produced:

- With `HOME` (Windows: `USERPROFILE`) unset, the binary stops with "HOME is not set" (exit
  2). The Python fell back to the account database, which a static binary cannot read for a
  directory account, and a wrong home is worse than an error.
- When mise cannot be started both exit 127; the binary also says so on stderr.
- On Unix the binary becomes mise, so a signal that ends mise shows as the shell shows it
  (143 for SIGTERM, where the Python returned 241), and Ctrl-C no longer prints an extra blank
  line. On Windows the binary leaves with mise's full 32-bit exit code, as the Python did.

Deviations from the plan, stage 2:

- The shared file, lock and typed-mise modules the plan put here are written in the stages
  that first use them (3 and 4), with their tests. This stage has no caller for them.
- The store takes the lock the Python takes (stage 3), so there is no separate general lock.

## Known, to resolve before stage 9

- On Windows the forwarder waits for the Python instead of replacing itself; Ctrl-C at a
  Python prompt can return the shell prompt slightly before the Python has finished.
