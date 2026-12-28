# The workspace registry that was missing for a while on Windows: the investigation

2026-12-27; accepted by the owner on 2026-12-28. This is its durable record. GitHub deletes the artifacts of the runs seven days after 2026-12-27.

**In short.** One Windows CI run on 2026-12-24 read the workspace registry 40,321 times, and 17,934 times there was no file. The registry was whole at the end. Experiments A, B and E looked for it again.

- **The original disappearance remains unexplained.** It was not reproduced in 240 runs on 40 Windows runners.
- **A conditional weakness is established, in 0.2.0 and in the later version alike.** *If* a replacement fails for good after the old name is gone, `ws` deletes the last complete copy, and the next `ws open` begins a registry with one entry and reports success. That was made to happen. Whether Windows ever does it is not shown.
- **No connection between the two is shown.**
- **Decided on 2026-12-28:** a separate corrective release after 0.3.0, provisionally 0.3.1, before stage 3.1b is activated. Its scope is `../plans/2026-12-28-ws-registry-correction.md`. Experiments C, D and F are not approved. The branch `investigate/registry-gap` stays for now, and is never merged.

## What was compared, and what holds for the code of today

**The investigation compared 0.2.0 with `e2d75b67`, which is the branch of stage 3.1a before S5.** It did not run the code of S5.

| Name in the data | Exactly |
|---|---|
| `old` | `d9348ab144532484695a46a911ee9ff29d48eb6d`, the commit of `ws-v0.2.0` |
| `now` | `e2d75b67895f964b0c58ce52ab12a7d099749102` |
| The kit | branch `investigate/registry-gap`: `c7e1d1fc2259598a70ef1f347171257831d0f982` (pilot), `035f765d` (matrix) |
| The accepted S5 | `c8f404778682c8dd86622a2183de949e6fb7a524` |

**The changes after `e2d75b67` did not alter the registry, its lock or the file functions that they use.** Checked on 2026-12-28 between `e2d75b67` and `c8f40477`:

- `git diff` over `crates/ws/src/core` and `crates/ws/src/workspace` is empty. All of the registry's code is there, with its lock, the notes, the shared file functions and the JSON.
- The SHA-256 of `core/fs.rs` (`de08de6d…`), of `workspace/registry.rs` (`0e462a28…`) and of the test `registry_lock.rs` (`81aeef29…`) are the ones in the investigation's own manifest (`programs.json`, `prepared`).
- Outside `src/provision/` the program changed in two files. `cli.rs`: one more hidden command, `claude-settings`, in the list and in the branch that starts it. `checkrepo.rs`: the gate for the callers of that command. `src/provision/` is used by these two and by nothing else: `cli.rs` starts the command, `checkrepo.rs` reads the layers and the rules (`settings::layers`, `rules`, `guards`).
- `Cargo.toml` and `Cargo.lock` differ in the version of `ws` alone (0.2.0, 0.3.0). The toolchain, cargo's settings and the dependencies are the same.

So what was found for `now` holds for the registry in 0.3.0 too. That is a conclusion from equal source, and not a measurement of 0.3.0.

## What was run

| | |
|---|---|
| Pilot | run 52172525731, one runner: every control and every injected case with both versions, before the matrix was started |
| Matrix | run 52173624723, 43 jobs, all succeeded, 2026-12-27, 21:23 to 21:33 UTC. 40 of them are the runners of A and B |
| Compiler | rustc 1.100.1 (20ddd0171, 2026-11-25), one job for all programs |
| Runner image | `win25-vs2026` 20261213.340.1 on all 40. The run of 2026-12-24 had the same version, so another image does not explain the difference |

Each runner made six runs: two recorded and one raw of each version. A raw program has no recorder, no clock and no injection in it at all. The order was balanced over eight patterns, each on five runners. The comparison, the criteria and what counts were fixed before the first run (`design.md`).

## The four counts

They are not mixed. Reads and gaps on one runner hang together, and are not counted as independent.

| | Reads that found no file | Gaps | Affected runs | Affected runners |
|---|---|---|---|---|
| `now`, recorded | 0 of 2,760,699 | 0 | 0 of 80 | 0 of 40 |
| `old`, recorded | 0 of 2,918,832 | 0 | 0 of 80 | 0 of 40 |
| `now`, raw | 0 of 1,329,128 | not recorded | 0 of 40 | 0 of 40 |
| `old`, raw | 0 of 1,434,246 | not recorded | 0 of 40 | 0 of 40 |

**The comparison, with the runner as the unit:** no runner on which only one version was affected. The exact test on 0 discordant runners gives p = 1, one-sided and two-sided. That favours neither version. By the criteria fixed beforehand this is criterion 5: *not reproduced; the cause is unknown.*

**What "none in 40" is worth.** *If* the runners are independent and alike, and like those of the week of the first finding, a runner's chance of being affected is below 7.2% with 95% confidence. The first finding was 1 of 14 runs, each on a runner of its own (exact 95% interval 0.2% to 34%). With a true rate of 1 in 14, none in 40 would come out in about 5% of such experiments. None of these conditions is known to hold: all 40 ran within ten minutes and may share hosts.

Beside it: none of 81,077 recorded attempts to replace the registry failed. The state in which the weakness could begin did not come up. No entry was missing at the end of any of the 240 runs. The two versions take the same time (median of the ratio per runner: 0.98 recorded, 1.00 raw).

## The controls

All held, on every runner and with both versions.

| Control | Result |
|---|---|
| The recorder sees a gap that the test makes itself (the reader answers before the file is put back, so it does not go by time) | Exactly one gap in each version on each of the 40 runners |
| A reader without a writer | 20,000 reads each, 1,600,000 in all, no gap |
| Every path given to a started program is in its closed world | Yes |
| Programs are at their paths, with their SHA-256, after the artifact was unpacked | 12 of 12 on each runner; one manifest for all jobs |
| The recorder's mark is in the recorded programs and in no raw one | Yes |
| The injection touches only the made-up registry of its case, and is off for the next writer | Yes, by its own record |
| The two trees got the same patch and the same test file | The same SHA-256 for both |
| The recorder does not change what is measured | A recorded run makes 1.03 times the reads of a raw one (median; 0.71 to 1.65) |

The numbers were counted three times, by three programs: the kit's analyser, a second count from the lines that the runs printed, and on 2026-12-28 the one that wrote `runners.tsv`. They agree.

## Experiment E: what `ws` does after such a failure

Everything here was **injected**. It says nothing about what Windows does. Each case ran three times with each version (once in the pilot, twice in the matrix), with the same result each time.

| Case | What was made to happen | What has to be so | |
|---|---|---|---|
| E0 | Nothing | All entries are there | Holds |
| E1 | Three attempts fail, the old file stays | The write succeeds, all entries are there | Holds |
| E2 | Every attempt fails, the old file stays | The message says so, the old registry is whole | Holds |
| E3 | The name is gone for one attempt, until a reader has seen it | The write succeeds, exactly one gap, all entries are there | Holds |
| **E4** | Every attempt fails, and the old name is gone | A whole registry is still somewhere, and the message names it | **Does not hold.** "could not be written … Nothing was opened", and no copy is left |
| **E5** | Then another `ws open` | All four entries, or a refusal | **Does not hold.** It succeeds, with 1 entry of 4 |
| **E6** | Then `ws resume --json` and `ws open --list` | They say that the registry is missing | **Does not hold.** Both end with 0 and show what is left as if it were all |

At stake is the list of which session was opened for which directory. Notes, settings and sessions are not touched. A running session would be refused as "not ours" until its project is opened again.

## What this does not show

- Why 17,934 of 40,321 reads found no file on 2026-12-24.
- That it cannot happen again, or that Windows cannot leave the state of E4.
- That the two have to do with each other.

The test that saw the gap (`registry_lock.rs`, `t7_a_busy_writer_…`) stays as it is, and is not called flaky.

## The data

In `2026-12-27-ws-registry-gap/`:

| File | What it holds |
|---|---|
| `design.md` | The comparison, the criteria and the controls, as fixed before the first run |
| `runners.tsv` | The paired results: one line a runner, with both versions' reads, gaps, attempts, missing entries and controls, and the sum |
| `injected.tsv` | Every injected case: how it was judged, what the first writer said, and what lay there at the end |
| `analysis.txt`, `second-count.txt` | What the kit's analyser and the second count printed |
| `programs.json` | The commits, the compiler, the SHA-256 of the patch, the tests and each program that ran |
| `artifacts.tsv` | GitHub's own digests of all artifacts of both runs |

The raw artifacts and the logs (158 MB) are too large for the repository. A copy outside the temporary directory is kept on the development host. The list of their SHA-256 has itself the SHA-256 `82c73d8e…` for the matrix, and the log of the matrix has `f0d563dd…`.
