# The corrections of 2026-12-30 for `ws` 0.3.1, on Windows

This branch is never merged. It shows on a hosted Windows runner what the findings of 2026-12-30 say, first on the
program as it is on the pull request (`88c542c9`), and then on a draft of the corrections. The pull request's own
branch is not changed by it. Written before the first run.

**First commit** (`stage`: `before`): the program of `88c542c9` with points for the tests alone (`#[cfg(test)]`: in no
other build, a debug one included) and the tests. No other line of the program is changed.

**Second commit** (`stage`: `corrected`): the draft of the corrections. The tests are the same, but for the changed
arguments of two functions. Then also the whole suite, and the breakages of `breakages/`.

What `shown.sh` runs, and what is expected on Windows before the corrections:

| Test | Before | Why |
|---|---|---|
| `what_is_put_back_is_called_so_only_once_it_was_read_again` | fails | A: `closed` and `a directory` are called a success |
| `no_more_are_read_to_put_one_back_than_are_named` | fails | C: the 33rd is read and put back |
| `a_dotfile_that_cannot_be_compared_stays` | fails | B: closed to readers, a link, larger than 16 MiB |
| `a_dotfile_that_cannot_be_compared_when_windows_tries_again_stays` | fails | B: a further try after a look that failed |
| `what_is_saved_right_before_the_change_is_neither_removed_nor_replaced` | fails | c8, and B through `execute` |
| `an_index_that_cannot_be_read_stops_a_change` | fails | decision 2 |
| `an_interrupted_index_stops_a_change_where_no_home_is_known` | fails | b9 |
| `a_state_directory_in_what_mise_copies_is_not_used` | fails | e2 |
| `a_file_on_another_file_system_is_not_written_beside_itself` | fails, if the runner has two | finding 25 |
| `a_dotfile_that_is_saved_meanwhile_stays` | passes | what was right already |
| `a_dotfile_that_is_saved_while_windows_tries_again_stays` | passes | what was right already |
| `a_large_dotfile_is_reconciled_as_before` | passes | what has to stay as it is |

After the corrections every one of them is expected to pass.

**Fourth commit** (`stage`: `corrected`; the third only tried the endpoint script): the second draft, with what two
independent reviews of the first one found, and their tests. Written before it ran:

- Every test of `tests.txt` passes, the seven new ones too, and so does the whole suite.
- Each patch of `breakages/` is noticed by the tests that it names (8 to 12 are new).
- `cloud.ps1`: open. A review says that a dotfile kept in step by OneDrive or the like cannot be written any more,
  because such a file has a reparse point. Microsoft's documentation says of the same interface both that most
  programs see that reparse point and that it is hidden from all programs outside of the Windows directory. If `ws`
  ends with 0 on the synchronised file and the file has the new content, it is hidden from it, and the finding is
  left for other kinds of reparse points; if it ends with 1, the draft has to change.

**What the fourth commit showed.** `cloud.ps1`: `ws` ended with 0 on the synchronised file, and the new content was
there: the reparse point is hidden from it. All 12 breakages were noticed. One test failed,
`a_path_is_resolved_as_far_as_it_is_there`: it made a link of the kind for files to a directory, which Windows does
not open by itself. The test is put right. What it showed stays: below such a link, what is not there yet is not
recognised as being in the directory that it leads to.

**Fifth commit** (`stage`: `corrected`): the third draft, with what the same two readers found in the second. Written
before it ran: every test of `tests.txt` passes, the seven new ones too, and so does the whole suite; each of the 15
breakages is noticed (13 to 15 are new; 8 is now about opening the store).

**Sixth commit**: the same with what the last reading of the third draft found (no new line of the program): the words
of the hook, the repo's file right before mise is started, and nothing that mise writes is read in another way than it
was before. The fifth run is left to end; the expectations are the same.

## The final draft (after the owner's review of 2026-12-30)

**Seventh commit** (`stage`: `corrected`): the draft with the correction of what `mise dot status` calls applied, of the
place of the state directory, and of two reconciles at once. Written before it ran:

- Every test of `tests.txt` passes, the twenty-four new ones too, and so does the whole suite.
- Each of the 33 breakages is noticed by the tests that it names. 16 to 33 are new; 9, 10, 12 and 14 are the same faults
  put into the code as it is now.
- **`wsl`** (new): `ws` for Linux in a WSL distribution of its own, with a home on the disk of Windows. The state
  directory is put into a directory that mise manages: as it is written, in other letters, by way of a junction and
  of both kinds of links that Windows makes, and by way of links that Linux makes, on that disk and on its own; there
  already or not. Expected each time: the check before an apply ends with 3, the record after it with 0, a reconcile
  with 1, each says that `ws` would keep copies of private files there, and nothing new is on the disk. In two places
  where copies may be kept all goes as ever. Both versions of WSL are tried; one that the runner cannot start is said
  to be not shown, and it counts as a failure only if neither runs. Not known beforehand: how a link made by Windows
  reads in WSL 1, and whether a hard link, which a recovery needs, can be made on that disk. A recovery may be refused
  there; it must not claim to have worked, and what it copied from has to stay.
- **The endpoint script**, corrected as the owner asked: a project of its own for every `ws open`, the registry read
  whole before and after each; before anything is measured a program that writes nothing and ends with 0 has to be
  noticed for each kind of write; the median of an even number; what the backups hold; a result of its own for each
  of the two versions. The rehearsal breaks each of these on purpose, and expects status 1 for the candidate's
  failures, 2 for those of the released version alone, and 3 where the script cannot trust itself.
- **What is measured later is what ran here.** The job first compares git's numbers of everything that a build is made
  of with those of the pull request's commit (`investigate/corrections/candidate`). After the rehearsal it keeps the
  three files that it ran, with their SHA-256: `ws.exe`, the stand-in for mise, and the script with those sums written
  into it. That is the one artifact of this branch. It is no release, and nothing installs it.

**What the seventh commit showed.** The endpoint script and all 33 breakages went as expected. Two things did not:

- `wsl`, WSL 2: no copy came into what mise manages, by any link or spelling, and WSL 1 did all as expected. But where
  copies may be kept, `ws` could not write a file on the disk of Windows: after the rename neither name was found, `ws`
  said so, and it wrote what it held a second time under another name.
- `a_state_directory_in_what_mise_manages_is_known_in_every_spelling`: by way of a link of the kind for files, with no
  state directory there yet, each command stopped with the status that was expected, but gave another reason: the index
  cannot be read, because Windows finds nothing behind such a link. The test expected the words of the other reason.

**Eighth commit** (only `wsl`; the program is the same): why a file is lost there. Written before it ran:

- `probe.rs` gives a file its name by a rename, once for each way of holding it meanwhile, on both disks. The suspicion
  is that WSL 2 loses a file that is renamed while it is open to be written, as 0.3.1 has it and 0.3.0 did not. Then
  the cases `closed` and `held-as-a-path` have the file, and `open-to-write` has not.
- `ws` 0.3.0 as it was released does the same two commands in the same kind of home. If it writes the files, this is a
  fault of 0.3.1, and has to be corrected.
- `ws` with `held-as-a-path.patch` does them too. If the suspicion is right it writes the files.
- `inside.sh` fails in WSL 2 as before, so the job is red.

**What the eighth commit showed.** The suspicion was half right, and the patch did not help. In WSL 2 (kernel 6.18), on a
disk of Windows, a file that was renamed is not found under its new name as long as anything in the process holds it:
open to be written, open to be read, or only as a path. The directory lists it, and once it is let go it is there for
every process. `ws` 0.3.0 closes the file before the rename, and wrote everything. So this is a fault of 0.3.1: the
file was replaced each time, and `ws` said that another program had changed it, kept a second copy, and ended with an
error. Nothing was lost. WSL 1 and the disk of Linux are not concerned. The patch is withdrawn.

**Ninth commit** (only `wsl`): the program with a first form of the correction: the new file is let go as soon as it has its
name. It was not run by itself: two independent reviews of it said that on an ordinary disk of Linux its number could
then be given to another file, which would be taken for it, and that a program which only looks could find nothing.

**Tenth commit** (only `wsl`): the form that is meant to stay, which is not in the pull request yet. The new file is held
while it is looked at, as before; only if nothing is found it is let go, and looked for again. Written before it ran:

- `inside.sh` ends with "all as expected" in both versions of WSL. It now also opens two projects, which replaces the
  registry of the workspaces, and looks for temporary files that were left.
- `probe.sh`: `ws` does the two commands as 0.3.0 does them. The probe itself shows the same as before: it is the system
  that is shown there.
- A recovery (`put-back`) makes a hard link on the disk of Windows and looks at it while the first name is still held.
  Whether WSL 2 finds that one is not known beforehand; if not, `ws` has to say so, and what it copied from has to stay.
- The probe also has another process look while the file is held. If that finds nothing either, a second `ws` can miss
  the registry on such a disk for as long as the first one takes from the rename to letting go. The two reviews expect
  that. It is reported then, with what it can lead to.

**What the tenth commit showed.** As expected in both versions of WSL: all of `inside.sh` as expected, the recovery too
(WSL 2 finds the hard link, and what it was copied from stays), and no temporary file left. The probe shows that **another
process does not find the file either** as long as the first one holds it. So a second `ws` can find no registry there
for the moment from the rename to letting go. That is left, and reported: it is so only in WSL 2 on a disk of Windows.

**Eleventh commit** (`stage`: `corrected`; all jobs): the program of the pull request's last commit that changes a line of
it, the two tests that only Windows can run (a registry, and a dotfile that mise manages, that another program holds
for a moment), and one that the last reading of the reviews led to: where a new file goes is worked out before the
last look at what is there, so that what is saved meanwhile stays. Written before it ran:

- Every test of `tests.txt` passes, and so does the whole suite. The two unit tests that failed on the runner in the
  seventh commit's run had looked for a home that the runner's environment does not name: they are put right, and so
  is the wording that the test of the spellings expected.
- Each of the 36 breakages is noticed by the tests that it names (34 to 36 are new). In the seventh commit's run some
  of them were noticed by those same two tests, which failed without a breakage too. So this run is the one that counts.
- `wsl`: as in the tenth commit.
- `endpoint`: as in the seventh commit, with the final program. The files that it keeps are the ones that are proposed
  for the measurement; those of the seventh commit's run are not.

**What the eleventh commit showed.** The 53 tests of `tests.txt`, the whole suite and both versions of WSL as expected, and the rehearsal
too (38 checks; 100 writes of each kind, none wrong, for the candidate as for 0.3.0). Each of the 36 breakages was noticed.
But the job `breakages` ended red, because for two of them a second test was named that does not notice it:

- `9-case-counts`, `a_state_directory_in_what_mise_manages_is_known_in_every_spelling`: Windows gives a name back with
  the letters that the disk has, so nothing is left to compare without regard to case where the directory is there.
  `nor_in_another_repository_or_under_another_spelling` asks for one that is not, and notices it. (`wsl` has the
  same spellings on a disk of Windows; this fault was not tried there.)
- `16-what-cannot-be-told-is-as-it-is-written`, the same test: `ws` stops there before that question matters, because the
  index cannot be read. The unit test notices it.

In the seventh commit's run these two had counted as noticed because that test failed without a breakage too. The two
names are taken out. Nothing was run again for that: the program and the files that were rehearsed are the same.

**Twelfth commit** (only `stage` and `breakages`): the owner asked for a run in which the corrected lists hold. Written
before it ran:

- The job ends green: each of the 36 breakages is noticed by every test that its patch names, 9 and 16 by the one test
  that is left for each.
- `stage` compares the program with the pull request's first (`candidate`), so this run is about the same program.
- No other job runs. So nothing is rehearsed or kept a second time: the files that are proposed for the measurement
  stay those of the eleventh commit's run.

**What the twelfth commit showed.** As expected: the 36 breakages noticed, each by every test that is named for it.

**Thirteenth commit** (all jobs): the program with the owner's final corrections (the instruction of 2026-12-31), which is
the pull request's (`candidate`). Written before it ran:

- `shown` and `whole`: every test passes. New in `tests.txt` are 16 tests of the last corrections that run on Windows, two
  of which put junctions and both kinds of symbolic links where the clean-ups look. (A home whose path is not valid
  text is tried on Linux alone: here a test cannot make such a directory.)
- `breakages`: each of the 64 is noticed by every test that its patch names. 5, 12 and 13 are made anew, as their text has
  changed; 37 to 64 are new.
- `wsl`, `inside.sh` and `probe.sh`: as in the eleventh commit.
- `wsl`, `window.sh`, which is new. A program takes the registry's lock and replaces the registry as `ws` does, and stays
  right after the rename for three seconds, twice as long as was waited for before the correction. Meanwhile `ws` is asked
  for `omega`, which only the registry knows, where `omega-two` is found without it.
  - WSL 2, disk of Windows: another process finds no registry meanwhile. The program before the correction (built from
    `0efe0daf`) takes `omega-two`, at least once of the three times: it opens it, or leaves it the note. The corrected one
    takes `omega` each time, after it has waited.
  - WSL 2 on WSL's own disk, and WSL 1 on both: the registry is found all the time, and both programs take `omega`.
  - Held for twelve seconds, longer than the lock is waited for: the corrected program ends with an error that names the
    lock, and neither opens nor writes anything.
  - Two `ws` at once for 20 seconds, one that writes and one that looks for `omega`: the corrected one never takes the
    other project and never refuses. How often the program before takes it is not foretold: the moment is short.
  - Where there never was a registry both programs take the same time. Where one was removed and the lock file is still
    there, the corrected one takes a lock, which I expect to be under 10 ms more on the disk of Windows.
- `endpoint`: as in the eleventh commit, with this program. The three files that it keeps, with their sums, replace those of
  run 52942860462 as what is proposed for the measurement. Nothing of it runs on anybody's PC.

**What the thirteenth commit showed** (run 52971288946, and run 52972033869 for `wsl` alone: the first time a step that
builds the earlier program gave `tar` a path as Windows writes it, and the job ended there before it measured anything).

- `wsl`: as expected. WSL 2 (kernel 6.18), disk of Windows: another process finds no registry while the writer is at it. The
  program before the correction took `omega-two` three times of three: opened twice, and it got the note. The corrected one took
  `omega` three times of three, after 3.2 seconds. On WSL's own disk, and in WSL 1 on both, both took `omega`. Held for 12
  seconds: an error that names the lock. Two `ws` at once for 20 seconds: neither program took the other project (97
  and 96 looks in WSL 2), so the moment is short there; the one before the correction refused once without need.
- What an absent registry costs: nothing where there never was one (93 and 92 ms a list before, 94 and 91 now). Where one was removed
  and the lock file is there, 14 to 20 ms more on the disk of Windows, and 1 to 3 on WSL's own. **I had expected under 10.** The clock of
  WSL 1 only knows whole seconds, so it says nothing there.
- `shown`: 66 of the 69 tests passed. **Three failed, and the fault is theirs:** they look for a path in a message as they had
  written it themselves, with `/` in the middle of a path of Windows. The program had refused as it should, and named the file.
- `breakages`: so for those three tests this run says nothing: they fail without a breakage too. `breakages.sh` did not look for
  that. It does now, before the first patch.

**Fourteenth commit** (all jobs): the same program, with those three tests put right as in the pull request (`candidate`).
Written before it ran:

- `shown` and `whole`: every test passes.
- `breakages`: each test that a patch names passes without a breakage, and each of the 64 is noticed by every one of them.
- `wsl`: as before.
- `endpoint`: as before. The files of this run are the ones that are proposed for the measurement, not those of 52942860462
  or 52971288946.

**What the fourteenth commit showed for `wsl`** (run 52974309722): not as before. In WSL 2, on the disk of Windows, with two `ws` at
once for 20 seconds, the corrected program took the right project 101 times of 103, never the other one, and **refused twice**. The
program before the correction refused once of 101, as in the run before. Nothing says what they refused with: `window.sh` did not write
it down. All else in the job was as expected.

**Fifteenth commit** (`wsl` only): the program is the same. `window.sh` writes down what is said at each refusal, looks for 90
seconds in WSL 2, and lets 0.3.0 do the same. Written before it ran: the program refuses a few times of some hundreds and never takes
the other project. What I suspect: a registry that is found, and then cannot be opened, because the system of Windows is just
removing the one that was replaced ("Permission denied"). The second look under the lock is only taken where none is found.

**What the fifteenth commit showed** (run 52976151776). My suspicion was wrong: nothing is refused while it is read. **A write is called
a failure that was none.** In WSL 2, on the disk of Windows, in 90 seconds with two `ws` that write at once:

| | Opened, of all that were tried | Called a failure | The other project |
|---|---|---|---|
| 0.3.0 | 944 of 944 | 0 | 0 |
| The pull request before the last corrections | 878 of 880 | 2 | 0 |
| The pull request now | 888 of 896 | 8 | 0 |

Each of the ten says "could not be written: another program changed it while it was replaced: it is not there now, and what was to
replace it is kept". In WSL 1 there was none; on WSL's own disk this was not run. So 0.3.1 made this.

**Sixteenth commit** (`wsl` only): the program is the same. Written before it ran:

- `held.rs`: who has to hold the file so that it is not found? I expect: another process that had the *new* file open before the
  rename. Whether it is so for the *old* one, or for one that opens the new file later, I do not know.
- After each such failure the names in the state directory are written down. I expect the registry there, and one file more beside it.
- `ws-trial`: the same program with `trial/wait-until-it-is-found.patch` (4 lines; in no pull request). Where the system said that the
  rename was done, and nothing is found under the name, it looks again for at most a second. I expect no such failure.

**What the sixteenth commit showed** (run 52978916582):

- `held.rs`: as I expected. Held by another process from before the rename, the *new* file is found only once that one lets go of it
  (501 and 502 ms of 500). Who holds the *old* one, or opens the new one later, changes nothing: found at once.
- After each failure the registry is there, and one copy more beside it, 17 times of 17. (Its name was looked for, not its content.)
- Two `ws` that write all the time: 0.3.0 no failure in 1,255 writes, the program before 6 in 1,138, the program now 11 in 1,123, **the
  trial none in 1,200.** So looking again for a moment ends it. What it is that holds the file at that instant is not established.
- **0.3.0 took the other project once** in 656 looks. So what the last corrections put right (h13) is older than 0.3.1. The program
  before and the one now did not, in 584 and 583.

The trial is not in the pull request: its 4 lines are more than the ceiling has room for.

**Seventeenth commit** (all jobs): the program is the pull request's with that correction (`candidate`): after a rename that
the system called done, where nothing has the name, it looks again every 10 ms and for a second at most. The change that was tried
(`trial/`) is not built any more. Written before it ran:

- `shown` and `whole`: every test passes. One test is new here: nothing is waited for where the file is there, or where nothing was
  renamed. The three others of this correction are for Unix, and run in the pull request's own CI.
- `breakages`: two more, 66 in all. A program that waits also for what is there, and one that waits also where nothing was renamed:
  that one test notices both.
- `wsl`, two `ws` that write the registry all the time (`pair.rs`). After each of them the registry itself is read, and held to:
  the very text that `ws` writes; every entry recorded so far, by either of the two, each with its directory and not with an older time;
  the one just recorded, with a time between start and end; no other. At the end: the exact set of entries, and no file left. I expect:
  - WSL 2, disk of Windows: 0.3.0 calls no write a failure, the program before this correction (`ws-last`, from `468e708d`) some, and
    in each of those the entry is in the registry all the same. The one now: none in 180 seconds, and nothing wrong with any registry.
  - WSL 2 on WSL's own disk, and WSL 1 on both: none, for every program.
  - 0.3.0 may take the other project now and then.
- `wsl`, one `ws` that writes, and another process that has the new file open from before the rename (`pair.rs grab`). WSL 2, disk
  of Windows: held for 300 ms, the program before calls it a failure, and the one now waits and says it is recorded, which it is. Held for 3
  seconds both call it a failure, the one now after about a second, and keep a copy with the very bytes of the registry. All other
  places: nobody waits.
- `wsl`, the rest: as in the sixteenth commit.
- `endpoint`: as in the fourteenth. Its three files, with their sums, replace those of run 52974309722 as what is proposed for the
  measurement. Nothing of it runs on anybody's PC.

**What the seventeenth commit showed** (run 53038277859; `breakages` was still running when this was written):

- `whole`: 1,160 passed, none failed. `shown`: each of the tests passed. `endpoint`: 38 of 38 checks.
- `wsl`: every check as expected, in both versions.
- **One `ws` that writes while another process holds the new file** (WSL 2, disk of Windows). Held for 300 ms: the program before
  calls it a failure after 104 ms, though the entry is in the registry once it is let go; the one now waits, ends after 423 ms
  with 0, and the entry is there. Held for 3 seconds: both call it a failure, the one now after 1,110 ms, and each keeps one copy with the
  very bytes. 0.3.0 says 0 at once, and right then nobody finds a registry. On all other places nobody waits.
- **Two `ws` that write all the time:** the program now 296 of 296 with the entry read in the registry, 175 entries of 175 at the
  end, no file left. **But that says little: the program before called none of its 197 a failure either.** I had expected some. `ws
  open` looks at every directory that the registry has, and this check gave it up to 200 of them on the slow disk: 2 writes a second,
  where the run before had 12. So the two seldom met. In WSL 1 and on WSL's own disk, where nobody expects a failure, there was none, and
  every registry was right (1,485, 1,147 and 117 writes of the program now).

**Eighteenth commit** (all jobs): the program is the pull request's after two more commits that change comments and tests only
(`candidate`). Written before it ran:

- `shown`, `whole`, `breakages`, `endpoint`: as in the seventeenth. The three files of `endpoint`, with their sums, replace those of
  runs 52974309722 and 53038277859 as what is proposed for the measurement. Nothing of it runs on anybody's PC.
- `wsl`, two `ws` that write all the time, once more, with every check of the contents as before: the directories that are recorded are
  on WSL's own disk now, and 14 for each of the two. The registry, the home and all else stay on the disk of Windows. I expect
  the program before (`ws-last`, 150 seconds) to call about one write in a hundred a failure, with the entry in the registry all the
  same; the one now (300 seconds) none, and no registry that is wrong. If the program before shows none again, the run says nothing
  about it, and I will say so.
- `wsl`, **an interruption while it waits** (`pair.rs killed`; found by a reader of the change). The new file is held for 4
  seconds, and that `ws` is killed half a second after. Then another `ws` records one more. On the disk of Windows in WSL 2 I expect:
  - 0.3.0: the first says 0 at once. The next one finds no registry, begins a new one, and the three entries of before are lost. Nobody
    has to be killed for that.
  - The program before (`ws-last`): it has ended by itself with 1 and kept a copy; the next one refuses; nothing is lost.
  - The program now: killed while it waits, nothing is beside the registry's place, the next one begins a new one, and the entries
    of before are lost. So the correction has made a window of some milliseconds one of a second at most, for somebody who is
    interrupted just then, and only if the file is held longer still.
  - `ws-trial` (the same program with `trial/a-copy-while-it-is-waited-for.patch`, in no pull request): a copy is beside it before
    it waits, so the next one refuses, and nothing is lost.
  - In all other places: nothing is hidden, and nothing is lost.
- `wsl`, `ws claude-settings` with made-up settings and a home on that disk (found by a reader too; not a part of 0.3.1's
  correction): that code keeps hold of the new file while it looks for it. I expect that on the disk of Windows in WSL 2 the settings are
  merged, and that `ws` says all the same that another program replaced them, in 0.3.0 as now. It only writes down what is said.

**What `breakages` of the seventeenth commit showed:** all 78 pairs of a change and a test that has to notice it were noticed (66 changes), after
each of those tests had passed without a change.

**What the eighteenth commit showed** (run 53041772483, every job green):

- `shown`: each of the tests passed. `whole`: 1,160 passed, none failed. `breakages`: 78 of 78 pairs. `endpoint`: 38 of 38 checks.
- `wsl`: 252 checks, every one as expected.
- **Two `ws` that write all the time, WSL 2, disk of Windows.** This time the program before shows its fault: 21 of 2,148 writes were called a
  failure, and each of the 21 entries was in the registry, with a whole copy that nobody needed beside it. The program now: none of
  4,220 (at the rate of before it would have been 41). No registry was wrong, and at the end each had 29 entries of 29. 0.3.0: 2 of 862,
  one of them with the entry in the registry. On WSL's own disk and in WSL 1 nobody called anything a failure.
- **The interruption while it waits: as expected, all of it.** On the disk of Windows in WSL 2 the program now, killed while it
  waits, leaves nothing beside the registry's place; the next `ws` ends with 0, and the three entries of before are lost. The program
  before had ended by itself and kept a copy, and nothing was lost. 0.3.0 loses the three without anybody being killed. The trial
  with a copy before the wait: the next `ws` refuses and names the copy, and nothing is lost; with two `ws` at once it called none of
  842 writes a failure and left no file. In all other places nothing was lost.
- **`ws claude-settings`: not as I expected.** I had written that the settings would be merged and called replaced by another
  program. The command refuses a home on a disk of Windows before it writes anything, in WSL 1 and 2, in 0.3.0 as now, because it doesn't
  know the access rules of that disk. So the fault that the reader described can't happen there. (In WSL 1 it refuses its own disk too.)

**Nineteenth commit** (all jobs): the program is the pull request's final one, with four more corrections (`candidate`): private copies are looked for
also where the check before an apply cannot run, in what a person has `ws reconcile` or `ws edit --apply` deploy, no other directory is
taken for a home that is no UTF-8, and what was written is beside a file before that file is waited for. The change that was tried
for that (`trial/`) is built no more; in its place the pull request's program before this correction is, as `ws-k1`. Written before it ran:

- `shown`, `whole`: every test passes. Twenty tests are new here. (Those that are for Unix alone, the one about the home and most of
  the new ones of `core/fs.rs` among them, run in the pull request's own CI.)
- `breakages`: 114 in all, 48 of them new, and some of the others in the words of the program now. Each is noticed by each test that it names.
- `wsl`, **an interruption while it waits** (`pair.rs killed`), for the registry and now for the baseline index as well. The new file is
  held for 4 seconds, and that `ws` is killed half a second after. While the file is still held another `ws` records
  one more, and what it names is put back as a person would. Once the file is let go, its contents are read, and once more after
  one more was recorded. The dotfiles that the index knows are changed first, so that no later record can make up for a lost entry. I expect:
  - WSL 2, disk of Windows, the program now: killed while it waits; one copy is beside the file, whole, with all four entries; the
    next `ws` begins nothing anew and names that copy; nothing is lost. For both files.
  - `ws-k1` there, the registry: no copy, the next one begins a new registry, and the three entries of before are lost. So this is
    the control that the demonstration can show a loss. For the index I don't know it beforehand: it only says what is seen.
  - What putting back does while the file is still held I don't know either. It must not cost anything: that is in "nothing is lost".
  - Everywhere else the file is found all the time, there is nothing beside it, and nothing is lost.
- `wsl`, **one `ws` writes all the time, and another one is ended at any moment of its work** (`pair.rs ended`, new). After each
  time it is looked at whether every directory that a `ws` said it had recorded is in the registry. It only says what it saw. Between
  the rename and the copy that is whole there is a moment (some milliseconds) in which nothing beside the file says what was
  there; who is ended just then, while something holds the file, and is followed by another `ws` at once, can lose what was recorded. I
  expect 0.3.0 and `ws-k1` to lose something now and then on the disk of Windows in WSL 2, and the program now less or nothing. Everywhere
  else: nothing, in no program.
- `wsl`, two `ws` that write all the time: as in the eighteenth. The program now calls no write a failure, no registry is wrong, and
  no file is left: so no copy stays beside a file that came up.
- `wsl`, **what is found while the new file is hidden** (`held.rs`, three questions more). Is it found by the name that it had before
  its rename, and is it lost if it is removed by that name? Is it in a listing of its directory? What becomes of an empty file that is made beside it, under that name or under one
  that no file had? I don't know the answers. The program is written for the worst of them: it forgets the first name once the rename is
  done, and where it can make no copy it gives the empty file a name that no file had.
- `wsl`, the rest: as in the eighteenth. The job may take 75 minutes now: it does more.
- `busy` (new). In the pull request's CI of `373cf72c` (tests alone; its program is `9d4c40b5`) T7 failed on Windows, which nobody had
  foretold: one of 21,949 reads found no registry and was told "it was not there just now, and is again". All 300 replacements and
  all 193 `ws open` were recorded, and no read found a torn file. The same test had seen such a gap once before, on 2026-12-24, with
  the program of then; that is not explained. What writes, locks and reads the registry on Windows is the same in `before` and
  `now`. So the same unchanged test runs 25 times here with each of three programs, in turn: ws 0.3.0 as released, `before`, and the
  final one. I expect no gap, or one or two, in any of them. Few runs: no gap proves nothing, and one in `now` alone would not
  show that the corrections made it. More than that in `now` and none in the others would be a reason to stop. The test stays as it is.
- `endpoint`: as before. Its three files, with their sums, replace those of run 53041772483 as what is proposed for the measurement.
  Nothing of it runs on anybody's PC.

**What `busy` of the nineteenth said** (run 53168400004): `now` passed 25 of 25, and none of its 537,292 reads missed the
registry. **The other two were not measured at all:** each of their 50 runs ended while the test made its world, because my script
had unpacked those two programs without `scripts/ws`, of which a world has a copy. The job was green all the same, as it judges
nothing. I had tried the script with stand-ins for `git` and `cargo` only, which could not show that.

**Twentieth commit** (`[busy only]`): `scripts/ws` is unpacked too, a program that gives no count ends the job with 1, and there are
60 runs of each program. Tried with the three real programs on Linux first, twice each: all counted. Nothing else changes, the
program least of all. What I expect is what is written above for `busy`.

**What the nineteenth and the twentieth showed** (runs 53168400004 and 53169651436; every job green), held against what is written above:

- `shown` 95 passed, `whole` 1,180 passed, none failed. `breakages`: 114 changes, 137 pairs of a change and a test, all noticed.
  `endpoint`: 38 of 38 checks. `wsl`: 259 checks, all as expected.
- An interruption while it waits, WSL 2, disk of Windows: as expected for the program now, for both files: one whole copy, named, and
  nothing lost. `ws-k1` and 0.3.0 lost all three earlier entries, **for the index too, which I had not known**. 0.3.0 loses them
  without being ended: the next `ws` begins anew while the file is hidden. Putting back while it is held is refused, as the name is taken.
- Ended at any moment: **not as expected.** I had thought that 0.3.0 and `ws-k1` would lose something now and then. None of the three
  did, in about 1,025 times each. So it shows no difference between them.
- Two that write all the time: as expected, 0 of 4,402 called a failure and no registry wrong (18 of 2,230 for `ws-last`).
- What is found while a file is hidden: not found by its first name, and not removed by it. It **is** in a listing of its directory. An
  empty file made under the first name is read as the file itself meanwhile; one under a name that no file had is not.
- `busy`: 60 of 60 for each program, 0 of 1,754,602, 2,001,614 and 1,951,640 reads missed the registry. Not seen again, and not explained.

**Twenty-first commit** (all jobs): the program is the pull request's with the strict refusal (`candidate`, 847 lines). Where nobody can
tell what mise would deploy, or whether there is a copy of a private file in it, nothing is applied, whatever is set. Written before it ran:

- `shown`: each of the 108 tests that are listed passes. Those of the strict refusal are in the list now. `whole`: none fails.
- `breakages`: 145 changes. Of the 114 of before three are others now under their number (55, 74 and 113: what they took away is not said any
  more); 31 are new, for the refusal, for the check itself and for what a hook says. Each pair of a change and a test that has to notice it is noticed,
  after each of those tests has passed without a change.
- `wsl`: as in the nineteenth, all of it: what is written, renamed, waited for and put back is the same, line by line, and so are the
  lock and the registry. All checks as expected; for the program now, `ws` ended while it waits leaves one whole copy, and the next one
  names it; two that write all the time: no write is called a failure, no registry is wrong, no file is left.
- `busy`: no read misses the registry, or one or two do, in any of the programs. It is not explained what made the two that were ever seen.
- `endpoint`: as before. Its three files, with their sums, replace those of run 53168400004 as what is proposed for the measurement.
  Nothing of it runs on anybody's PC.

**What the twenty-first showed so far** (run 53202103357; `wsl`, `busy` and `breakages` were still at work when this was written):

- `endpoint`: 38 of 38 checks.
- `shown` 107 passed and one failed, `whole` 1,190 passed and the same one failed: `a_source_is_the_one_that_the_check_goes_by`. **The mistake is
  the test's, and mine.** It put two copies in one source and wanted the one named that it had made first. Which one is met first is the
  order in which the system lists a directory. The program refused in each of the four cases, as it should, and named the other copy.
  So `breakages` will end red too: three of its changes (139, 140 and 141) name this test, and it fails without them.

**Twenty-second commit** (all jobs): the program is the same, file by file. The test has one copy now, as in the pull request (`candidate`).
What I expect is what is written above for the twenty-first, and this time all of it: `shown` 108 passed, `whole` none failed, 145 changes
each noticed. Its three files of `endpoint` are the ones that are proposed for the measurement; those of the twenty-first are not.
