# The workspace registry was missing for a while on Windows: the experiments, as they are run

Third version, 2026-12-27, with the owner's six corrections. **It was written before anything was run.** What is decided here (the comparison, the criteria, what counts) is not changed after the first result; if it has to be, that is said beside the result.

Approved: experiments A, B and E, on GitHub-hosted Windows runners only. Not approved, and not here: C, D, F, a correction, deleting the branch.

## 1. What is known, and what is not

- **Seen:** in one Windows CI run (51583004843), 17,934 of 40,321 reads of the registry found no file. Every write reported success. The registry was whole at the end. In 13 other saved runs of the same test: none of 564,213 reads.
- **Shown, on a condition:** if a replacing rename takes the old name away and then fails for good, `ws` deletes the only complete copy, and the next writer begins a registry with its own entry alone.
- **Not known:** why the file was missing; whether the condition can come about on Windows; whether the two have to do with each other.

These three stay apart in every result. A name for each kind of statement: *natural* (nothing was made to fail) and *injected* (this kit made it fail). No injected result says anything about what Windows does.

## 2. The kit and the four programs

The branch `investigate/registry-gap` begins at `e2d75b67895f964b0c58ce52ab12a7d099749102` and adds one workflow file and one directory, `investigate/registry-gap/` (the kit). It changes no file of the product, not even on the branch.

| Name | Source | Changed by the kit |
|---|---|---|
| `now` | exactly `e2d75b67895f964b0c58ce52ab12a7d099749102` | the recording patch, and the test file `registry_gap.rs` |
| `old` | exactly `d9348ab144532484695a46a911ee9ff29d48eb6d` (the commit of `ws-v0.2.0`) | the same patch and the same test file |
| `now-raw` | as `now` | nothing |
| `old-raw` | as `old` | nothing |

Both versions go through the same steps, by the same script: check out the exact commit, compare its id, apply the patch (`git apply --check` first), copy the test file, and compare the SHA-256 of what was copied and of the patched `core/fs.rs` between the two trees. They have to be equal, or the job stops. One job builds all four, with one compiler (`rustc -vV` is recorded).

**The programs know the path they were built at.** The build writes a manifest: for each program that a later job starts (each test program, each `ws.exe`, each stand-in), its absolute path and its SHA-256; the four commit ids; the compiler; the SHA-256 of the patch and the test file. A later job checks out the same trees at the same paths, unpacks the programs, and compares each absolute path and SHA-256 with the manifest before it starts any. One that is missing, elsewhere or another: the job stops, and nothing of it counts.

## 3. What one run is

Each is a process of its own, in a closed world of its own, as the test T7: a writer that replaces the registry 300 times under its lock, 5 ms apart; two `ws open --cd` at a time; one reader without the lock, as fast as it can.

- **Recorded** (`now`, `old`): `registry_gap.rs`, which is T7 with a recorder.
- **Raw** (`now-raw`, `old-raw`): T7 itself, `t7_a_busy_writer_…` of `registry_lock.rs`, unchanged, from the unchanged source. No recorder, no clock read, no injection is in that program at all. It prints how many reads found no file.

The recorder, in recorded runs only:

| Where | What | When |
|---|---|---|
| The reader | Reads without a file that follow each other are one *gap*: its first and last time, how many reads, which step found nothing (the look or the read), the raw errors | always |
| In a gap | the names in the state directory | at its start, and every 100 ms, ten times at most |
| `rename_over`, in every writer | start and end of each attempt; of one that failed the raw error, and right after it whether each of the two names is there (or the raw error of that look) | each attempt; nothing is looked at after one that succeeded |
| `atomic_write_if` | that it removed its temporary file after an error | then |
| The end | the whole expected mapping (all five: the seed, `alpha`, `beta`, `wa-…`, `wb-…`, each with its path) and the whole mapping that is there, **both printed before anything is asserted** | once |

Times are the system's precise clock (`SystemTime::now()`), for all processes. The record is in memory, and is printed at the end; an opened `ws` appends its attempts to a file of its own outside the state directory. Every line of a run with an injection in it begins with `INJECTED`.

## 4. Experiments A and B: the matrix

**40 runners. On each, six runs:** two recorded with `now`, two recorded with `old`, one raw with `now-raw`, one raw with `old-raw`. That is 80 recorded runs of each version, and 40 raw ones of each. The versions are exposed to the recorder equally, and each runner has a raw run of both.

**The order** is balanced over blocks of eight runners. A runner's six places are the four recorded runs, in the order `N O O N` or `O N N O`, and the two raw ones together, in the order `n o` or `o n`, before them or after them. 2 × 2 × 2 = 8 orders; each comes on five runners. So over the forty each version is in each place equally often, recorded and raw.

| `(runner − 1) mod 8` | Order |
|---|---|
| 0 | n o · N O O N |
| 1 | o n · O N N O |
| 2 | N O O N · o n |
| 3 | O N N O · n o |
| 4 | n o · O N N O |
| 5 | o n · N O O N |
| 6 | N O O N · n o |
| 7 | O N N O · o n |

Before the six: the programs compared with the manifest, and the first two controls of section 6 (with `now` and `old`, in the order of the runner's recorded runs).

A run that ends in another way than its own assertions (a crash, a time limit) is counted as *no result* and named; it is not run again. A runner on which a control fails gives no result at all, and is named.

## 5. The comparison and the criteria, fixed beforehand

**Four counts, never mixed:** (a) single reads that found no file; (b) gaps, each a contiguous row of such reads; (c) affected runs, with at least one; (d) affected runners. Reads in one gap, and gaps on one runner, hang together. They are described and never counted as independent.

**The unit of the comparison is the runner.** For each runner and version: is at least one of its two recorded runs affected? The runners on which only one of the two versions is affected (*discordant*) are compared by the exact binomial test (McNemar's, exact), one-sided towards "`now` more than `old`", and the two-sided value is reported beside it. The raw runs are the same comparison again, by themselves (one run a version and runner).

| | Criterion | Reading and consequence |
|---|---|---|
| 1 | An entry that was written is missing at the end of any *natural* run | **Entry loss is established.** Stop; propose the sequence, with 0.2.1 before 0.3.0 |
| 2 | One-sided p ≤ 0.05 (from five runners to none; seven to one; nine to two), recorded or raw | **Credible evidence that this branch made it worse.** Stop; propose the sequence |
| 3 | At least one affected runner with `old`, and 1 and 2 not met | It is in 0.2.0. Whether this branch makes it more frequent is **not decided** by that; the numbers are given |
| 4 | Affected runners with `now` only, fewer than five | **Not decided, and said to be suspicious.** It is not read as clearance |
| 5 | No affected runner at all | **Not reproduced; the cause is unknown,** in these words |

*The recorder's own effect:* on each runner the numbers of reads of its recorded and raw runs are compared (the median of the ratio over the runners, and its range), and the affected runs among the raw ones are compared with those among the recorded ones, in words. If gaps come only in recorded runs, the recorder is a possible cause, and that is said.

*Probabilities.* If each of 40 runners had, independently, the same chance of being affected that was seen (1 in 14 runs, each on a runner of its own; the exact 95% interval of that is 0.2% to 34%), none of 40 would be affected in about 5% of such experiments. None in 40 puts the 95% upper bound of that chance at 7.2%. Both suppose that the runners are independent and alike, and like those of the week in which it was seen. That is not known: they can share an image, a host or an hour. So the numbers are a guide and no proof, and 1 of 14 came out of the search that found it.

**Time and cause.** For each gap: which attempts of which writers overlap it in time (failed, successful, none). An overlap is *association*. It is not said that a call made the gap, unless what was recorded shows it: a failed attempt right after which its own look finds the target's name gone and the temporary file there, and before which the name was seen.

## 6. Controls

| | Control | It holds if |
|---|---|---|
| 1 | **The recorder sees a gap** (each recorded program): the test itself moves the registry aside, waits until the reader has said that a read found nothing (not a time), and moves it back | exactly one gap; it begins after the move aside began and ends before the move back has ended; error 2; the registry's name is not among the names that were seen; no failed attempt |
| 2 | **Quiet:** the reader, for as many reads as T7 has at least (20,000), and no writer | no gap |
| 3 | **The world is closed:** every path that a started program gets is in the world; `refuse_unless_isolated` as in every workspace test; the state directory named in the run's record is the world's | always |
| 4 | **The programs are those that were built** (the manifest) | each path and each SHA-256 |
| 5 | **The raw programs have no recorder:** the marker text of the patch is in the recorded programs and not in the raw ones | always |
| 6 | **The injection is where it should be** (section 7): by its record, only the registry of that case, and nothing in the second writer | always |

**The pilot comes first,** on one runner and by itself: all controls with both versions, every case of E with both, and one row of six. It is looked at by hand: the recorded lines, the manifest, the artifacts. Its natural runs are reported apart and are not among the 80. If all controls hold, the matrix follows without another question (the owner's word). If one does not, nothing more is started until the reason is known, and that reason is reported.

## 7. Experiment E: what `ws` does after such a failure (injected)

The patch gives `rename_over` an injection, which is asked for by one variable in the environment of one process: the exact absolute path of the target, how many attempts fail, whether the first of them takes the target's name away, and a file by which the reader answers. **It does nothing unless the target of the rename is exactly that path,** and the test refuses to set it for a path outside its own world. An attempt that is to fail returns error 5. The second writer (the recovery) is started without the variable, and its own record has to say that nothing was injected.

| Case | Injected | Then | Has to be so | Expected today |
|---|---|---|---|---|
| E0 | nothing | a second writer records | all entries there | holds (control) |
| E1 | three attempts fail, the target stays | | the write succeeds; all entries there | holds (control) |
| E2 | every attempt fails, the target stays | a second writer records | the first says that it could not be written; the old registry is whole; all entries there | holds (control) |
| E3 | the first attempt takes the name away and fails; the injection then waits until the reader has said that it found nothing; the next attempt succeeds | a reader beside it | the write succeeds; exactly one gap; all entries there | holds (control) |
| **E4** | every attempt fails, the first takes the name away | the directory is looked at | a whole registry, old or new, is still somewhere, and the message names it | **does not hold** |
| **E5** | as E4 | a second `ws open --cd beta`, nothing injected | all entries there, or a refusal that says what is missing | **does not hold: success, one entry left** |
| **E6** | as E4 | `ws resume --json` and `ws open --list` | they say that the registry is missing, or show what they showed before | **does not hold: nothing recorded** |

Each case is a test of its own in a process of its own, for each version, twice. Each writes its evidence (the mappings expected and there, the names in the directory, statuses, messages, the injection's record) into a file **before** it judges, and its judgement is a line of that file, `HOLDS` or `DOES NOT HOLD`. The script goes on to the next case whatever came out, and the files are kept in every case. At the end the job is red if a control (E0 to E3) does not hold, or if one of E4 to E6 has no result. That E4 to E6 do not hold is an expected result and makes no job red.

## 8. Boundaries

- GitHub-hosted `windows-latest` runners, those that are free for a public repository; no larger or paid ones. `max-parallel: 20`.
- `permissions: contents: read`, for all jobs; `persist-credentials: false`; no secret, no environment, no `id-token`, no cache; each action by its full commit id.
- The workflow starts on a push to `investigate/registry-gap` and on nothing else. The other workflows were read again on 2026-12-27: `ws-release`, `ws-ci`, `ws-compat`, `lint` and `disk-budget` start on pushes to `main` and on pull requests (some by the clock or by hand), and `version-bumps` by the clock or by hand. None starts on this push. To be read again right before it.
- No pull request, no merge, no tag, no release, no change to `main` or to `ws/stage-3.1a`. The branch is not deleted.
- Synthetic worlds only. No host of the owner's, no real state directory, nothing read of the machine's scanner or policy.
- Artifacts are kept for 7 days. The logs are downloaded, and their SHA-256 written down, before they go.

If something else happens (a job that reaches outside its world, a workflow that starts and should not): stop, keep, report, and start nothing again without the owner's word.
