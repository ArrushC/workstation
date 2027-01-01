# A failed replacement must not lose the last complete copy: scope and acceptance criteria (provisionally `ws` 0.3.1)

**Status: finished on the branch `ws/0.3.1-registry-correction`, as a draft pull request (#275), for the owner's final review. Not merged, not released, not pinned, on no host.** On 2026-12-28 the owner approved its place (a corrective release of its own after 0.3.0, before stage 3.1b is activated), the baseline index as a part of it, and the answers in section 6; and added the requirements that are marked *(owner)*. On 2026-12-29 the owner approved the implementation up to an open pull request, and decided what section 7 says. **Where they differ, a later one of the sections 7 to 10 goes before what is above it.** What was built, run and found: `../specs/2026-12-22-ws-phase3-evidence.md`, "The correction 0.3.1", "The correction 0.3.1, finished", "The correction 0.3.1 after the owner's review" and "The last corrections of 0.3.1".

**Why.** `../specs/2026-12-27-ws-registry-gap.md`: if a replacement fails for good after the old name is gone, `ws` deletes the last complete copy, and the next `ws open` begins a registry with one entry and reports success. It is in 0.2.0 and unchanged in 0.3.0. Whether Windows ever leaves that state is not known, and this correction does not claim to explain the gap of 2026-12-24.

**How the audit was made:** by reading every caller of `core::fs::atomic_write`, `atomic_write_if` and `atomic_write_existing` at `c8f40477`. Nothing was run for it. Where a consequence is named that was not made to happen, it says "read".

## 1. The mechanism, in three functions

1. `rename_over` tries for a second on Windows (errors 5 and 32), then gives the error back. Nobody looks at whether the target is still there.
2. All three write functions then remove the temporary file, whatever happened to the target. That file is complete and flushed. If the target is gone, it was the only copy.
3. `registry::read` answers `Absent` for a file that is not there. For the writer that means "none yet, begin one"; for the readers "nothing recorded". So a lost registry and a new host look the same.

**The temporary name is a second weakness.** It is `.<name>.ws-tmp-<process id>`, opened with *create or truncate*:

| | What can happen | |
|---|---|---|
| T1 | A process that was killed left a file under that name. A later process gets the same id (Windows gives ids out again soon) and writes the same target: the leftover is emptied and written over. **Once a kept copy lies under such a name, this would destroy it** | Read. Today it costs nothing, because nothing is kept |
| T2 | The file cannot even be opened (another program holds it): the error path removes it all the same, though this call did not make it | Read |
| T3 | The leftover's mode stays where no mode is given (the registry, a generated layout): `mode` counts only for a file that is made | Read |
| T4 | A link under that name is followed, its target is written over, and the link is then renamed into place | Read; somebody has to put it there |
| T5 | Two living processes with the same id (two containers with one home) write into one file at once. The registry and the baseline index are safe behind their locks, the other targets are not | Read; contrived |

So the first two points of the correction belong together: a copy may only be kept under a name that no later process takes.

## 2. The callers

| Target | If the replacement fails and the old name is gone | How it is noticed later | In 0.3.1 |
|---|---|---|---|
| **The registry** (`workspaces.json`) | Every entry is lost | **Not at all:** the next open begins a new one (E5), and both lists look complete (E6) | **Yes:** keep, refuse, say |
| **The baseline index** (`dotfiles/baseline.json`) | Every baseline's record is lost | **Not at all, and it gets worse** (read): the index then counts as "none yet", without a warning, although a *damaged* one is warned about and kept. The next save writes one with only its own changes, **and `clean_blobs` then removes every stored content that this index does not name.** No live file is touched. `ws reconcile` can no longer tell whose change a difference is | **Yes:** the same three, and no content is cleaned up meanwhile |
| **A note** (`ws resume --note`) | The old and the new text are both gone | The message says that it could not be written, and not that the old one is gone. After that it looks as if there was never one | **Yes:** the shared function keeps the new text, and the message names it. No rule for readers: a note is optional |
| **A run's or benchmark's record** (`record.json`) | The record is gone, its directory and the output stay | It counts as incomplete: lists pass it over, a repeat is refused. **The message at the time is wrong** (read): "it still says the run is running" | **Yes:** the shared function keeps it, and the message says what is so |
| **A dotfile or its source** (`ws reconcile`) | The live file is gone, and so are the new bytes | The old bytes are in the backup made before, and the message gives the command to restore them. It does not say that the file is missing | **The words only** |
| **A backup's copy** | It is written into a new directory of its own. A failure stops everything before any file is changed | The message says so | No change |
| **A baseline's content** (`blobs/<sha256>`) | It is named by its content and written before the index | The save fails, and the index stays as it was | No change |
| **The record of `ws activate`** | What `ws` pointed at is not known any more | The next activation refuses the pointer as not its own (read). Nothing is lost, but a person has to remove the link | **The shared function only** |
| **A generated layout, `backup.toml`'s template, previews, merge drafts** | Made again, or in a scratch directory, or written only where nothing was | At once | No change |
| **The Claude settings** (`provision/`, 0.3.0) | They have a way of their own: a random name, made exclusively, and a message that names what is left | At once | **Not touched** |

## 3. What the correction does

1. **Keep.** The new file is removed after a failed replacement only if it is *known* that the previous complete file is still the one that is there. **That something has the target's name is no evidence of that** *(owner)*: it can be another program's new file, half a one, a link or a directory. What can be known, and is asked:
   - before the first attempt: the target is opened without following a link, and its identity (volume and file number), size and bytes are kept (they are small, and the registry and the index were just read anyway), or that there was none;
   - after the last failure: it is opened again in the same way. The same identity *and* the same bytes: the old one has survived, and the new file goes, as today. If there was none before and is none now, only the new content is at stake, and that is kept too.
   - **Everything else is "uncertain":** gone, another file, other bytes, not to be opened or read. Then the new file stays where it is, and the error carries its path and says which of these it was. No further rename and no copy: each could fail as well.
2. **A name nobody takes again.** The temporary file is made exclusively, with a random part, and tried again under another name if that one is taken. Only a file that this very call has made is ever removed. That closes T1 to T5.
3. **Look at what lies there with care** *(owner)*. A file that was to replace it is something that anybody may have put there. It is opened without following a link, a junction or any other reparse point, and without waiting (a pipe or a device must not hold `ws` up); what is open is then asked what it is, and only an ordinary file is read, and only up to a limit (proposed: 1 MiB for the registry, 16 MiB for the index, 32 candidates). What is over a limit or no ordinary file is named, and not read. That the directory cannot be listed is no "there are none": it is said, and counts as interrupted for a writer.
4. **Refuse.** If the registry (or the baseline index) is not there, but beside it lies a file with the name of one that was to replace it, that is a state of its own, *interrupted*, and not "none yet". A writer refuses in it: nothing is recorded, opened or started. **Every command that would change an interrupted state refuses** *(owner)*. Files under the old name pattern count too, because an older `ws` or a killed process may have left one. Beside a registry that *is* there such files mean nothing, as today.
5. **Say.** Whoever meets that state is told:
   - that the registry is missing, and that a replacement or a first write was interrupted (`ws` cannot tell which);
   - each file that is there, by its path, with its time and size, and whether it reads as a whole registry, and with how many entries;
   - the command to put one back, for this system, without overwriting anything, and what to do to begin anew instead.
6. **Keep every stored content of the baselines** *(owner)*. While the index is interrupted, `ws` removes none of them, whatever it does. The same where that cannot be told. *Found in the source for this:* `clean_blobs` asks `damaged_kept` whether a damaged index is kept, and that answers "no" also where the directory cannot be listed, or an entry of it cannot be read. Then it goes on and removes. In 0.3.1 it removes only after it has listed the directory whole, and an entry that cannot be read ends the clean-up.
7. **Never restore by itself.** The file is not trusted: it can be old, from another writer, or put there. `ws` reads it only to say whether it is whole. It never renames, changes or removes it, prints nothing of its content, and chooses none if there are several.

### Do readers need to try again?

**Not in general. The evidence does not support it.** In 8,442,905 reads over 240 runs no file was ever missing. In the run of 2026-12-24 it was missing in 44% of the reads: no short retry would have bridged that, and a long one would make `ws` wait on every host that has no registry yet.

**In one state, yes, and the correction itself is the reason.** While a writer is still trying (a second on Windows), a reader can see the name gone and the new file there: that is E3, and it ends well. Without another look the new message would be a false alarm. So *(approved, as the only one)*: only where the registry is missing **and** such a file lies there, look again for as long as a writer can be trying (a little over a second in all), then say it. A writer needs none, because it holds the lock.

## 4. What it does not do

- **No general rewrite of the file functions.** Three functions get one look, one name and one error more. Their other promises stay: flushed before the rename, private from the first byte, nothing said about a loss of power.
- No change to the registry's format, its lock, its timing or its one-second limit. No repair, no merging, no restoring.
- No clean-up of files that older versions left (repository rule).
- No statement about the cause of the gap, and no experiment C, D or F.
- No protection against an older `ws` on the same host: 0.3.0 and before would still begin a new registry. That ends with the update of each host.

## 5. Acceptance criteria

**E0 to E6 become ordinary regression tests on both systems,** in a closed world, with the failure put in by a seam that a release build does not have.

| | Has to be so |
|---|---|
| E0 to E3 | As today: all entries are there, and with E2 the old file is untouched and **no** new file is left |
| E4 | Exit 1, nothing opened. A whole registry with every old entry and the new one is there, and the message names exactly that path |
| E5 | Exit 1. The second writer records and starts nothing, and the kept file is byte for byte as it was. **After the command in the message was run by the test,** a third open succeeds and every entry is there |
| E6 | `ws resume`, `ws resume --list` and `ws open --list` end with 0, and say on standard error that the list is **incomplete**, why, and the file. `ws resume --json` ends with 1, with the same words there, and with the rows that it has as valid JSON on standard output (section 6) |
| E4k to E6k | The same with a process that was *killed* right after the name was gone, so that nobody could say or remove anything |

**Beside those:**

1. *A new host:* no registry and no such file. The first open works as today, and no reader waits.
2. *A leftover beside a registry that is there:* no message, no delay, not touched.
3. *An untrusted file:* damaged, empty, a link, a junction, a directory, a pipe without a writer, over the limit, not readable, and more of them than the limit. Never restored, opened for writing, followed, waited for or removed; nothing of its content is printed; none is chosen.
4. *What survived:* the old file untouched (the new one goes); gone; replaced by another file of the same name; the same file with other bytes; cut short; a link in its place; not to be opened. In every case but the first the new file is there afterwards, whole, and the message says what is so.
5. *Names:* a file that is already there under any name this call could take keeps its bytes, mode and time, also under the old pattern with this process's own id (T1), and also if it cannot be opened (T2). A link there is not followed (T4).
6. *The baseline index:* E4 to E6 in its terms. While it is interrupted, no stored content is removed and nothing is recorded; `ws status` and `ws reconcile` say so. The same with a state directory that cannot be listed, and with an entry in it that cannot be read. After the recovery every content that the recovered index names is there.
7. *Notes and run records:* the message is true in both cases (the old one is there; it is gone), and names what was kept.
8. *Recovery* (the command in the message, run by the test): with one candidate; with several, where the message leaves the choice to the person and each choice works; with old and new names beside each other; with one that was left by a process whose number a living one has now; and after a clean-up that was itself interrupted (the new file half removed from view: there in the list, and gone when it is opened).
9. *Another look:* a reader that meets E3 in the middle says nothing and shows all entries. One that meets E4 says it after the limit, and not later.
10. *Formats and versions:* what 0.3.1 writes, 0.2.0 reads, and the other way round. The registry's bytes are the same as before.
11. **Each new test is shown to fail** without the part of the correction that it is about.
12. The whole suite and T7 on both systems; T7 itself unchanged.

## 6. What it touches, and what has to be decided

**Existing tests and records:**

- **Four frozen records hold the present name pattern in a message** (`records_reference/start-the-final-save-fails.snap` and `…-after-a-failure.snap`, `tools_reference/backup-config-closed.snap`, `resume_reference/note-registry-cannot-be-written.snap`). They stay as they are. The name therefore keeps its beginning, `.<name>.ws-tmp-<process id>`, and gets the random part behind it. The tests that put a placeholder for the number have to accept that part, which is a change to three test files. **It is made as narrow as it can be** *(owner)*: the exact form of the random part (its length and its letters), only behind `.ws-tmp-<number>` and only in these four records. A test shows that another change of the same messages, one word or one other path, is still a difference.
- Two unit tests use the fixed name (`core/fs.rs`, `dotfiles/store.rs`).

**Size:** at most **220 lines of the program, absolutely** (the owner), counted by the rule of stage 3.1a and by the same program, before each change is applied, in a scratch copy. It is a count of its own and does not touch stage 3.1a's 3,800. My estimate was 120 to 170, and 350 to 500 of tests. The requirements that came after it (the look at what survived, the care with candidates, the clean-up) add about 40 to 60 lines to it by my reckoning: 160 to 230. **So the ceiling can be reached.** Then the work stops, and it is not made shorter by leaving a safeguard out.

**Decided by the owner on 2026-12-28:**

1. The baseline index is part of it.
2. Lists for a person (`ws resume`, `--list`, `ws open --list`) end with 0 in the interrupted state, with a clear warning on standard error that the result is incomplete.
3. Commands that would change an interrupted state refuse.
4. Only the bounded second look, no general one.
5. **`ws resume --json` in the interrupted state:** status 1; on standard output valid JSON in the array form it has now, with the rows that there are; on standard error a clear warning that the result is incomplete, and why. (Approved on 2026-12-28, after 0.3.0 had its approval to be published. What was looked at for it is below.)
6. **The damaged registry stays as it is for now:** `ws resume --json` goes on ending with 0 there. That it does not fit together with 5 is written down below, as a decision about compatibility that is still to be made.

The ceiling of 220 lines and every requirement on the recovery that was approved before stay in force.

**`ws resume --json` in the interrupted state: what there is to be compatible with** (looked at in the source on 2026-12-28, before decision 5; to be looked at again before the implementation):

| | |
|---|---|
| Who reads it | Nobody in this repository: no profile, hook, task, mod or workflow. What a person's own scripts do is not known |
| What is documented | README, "Resume": `--json` "returns the rows", and a registry that cannot be used "is said on stderr". It names no status |
| What is frozen | 14 cases of a registry that is absent, damaged, of another version or not readable (`resume_reference/registry-*`): `ws` ends with 0 and valid JSON in all of them. (In seven the Python's record has a traceback and 1, and the decision was against that: L9.) **None has a file beside a missing registry,** so no record speaks against another status there. `registry-absent` stays as it is |
| What the output looks like | An array of rows. A member that says "incomplete" would have to go into every row or change the outermost form. Either breaks a reader; a status does not |

Why status 1 and the array as it is: `jq` and the like go on reading the array, and `set -e` or a look at the status notices it.

**A decision about compatibility, to be made later: the damaged registry.**

| | |
|---|---|
| What does not fit together | From 0.3.1 `ws resume --json` ends with 1 where the registry was *interrupted* while it was replaced, and still with 0 where it is *damaged*, of another version or not readable. In all of them rows can be missing. Standard error says so each time; the status says so only for the first |
| What follows from it | A script that looks only at the status takes the list from a damaged registry for complete |
| Why it is so | An accepted decision (phase 2, L9 and M3), which the frozen records hold |
| What a change would be | A departure from those accepted records, and another status for whoever calls `ws resume --json` today. So a decision of its own, with its own look at who reads the status |
| Until then | Unchanged (the owner, 2026-12-28). 0.3.1 does not touch it, and the frozen records stay as they are |

**Then, each with an approval of its own:** the change as a pull request with tests first, an independent reader, the release, the pin. Stage 3.2a's release becomes 0.3.2.

## 7. What the owner decided on 2026-12-29

| | Decision |
|---|---|
| **Size** | At most **400** lines of the program, absolutely, for both corrections in one release. (220 before that. A draft outside the repository, which had everything in it, measured 345.) The count comes before each change is applied, on the formatted text, over committed, uncommitted and untracked files. Work stops early if what is left cannot fit |
| **A1: the lock of the baseline index** | A reader that finds the index gone and a file beside it takes the existing lock and looks again under it. Who holds the lock already does not take it a second time. A lock that cannot be had never turns an uncertain index into an empty one that can be written |
| **B2: lists** | `ws resume`, `--list`, `ws open --list` and `--names` warn on standard error and end with 0. An interactive `ws open` or `ws resume` refuses before its picker is started. Completion says nothing and never waits |
| **C2: the baseline index** | While it is interrupted, nothing changes a managed dotfile, its source, the index or the stored contents. What only looks goes on. That holds for the hook before an apply (which stops it, exit 3), the hook after it (exit 0, and it says that nothing was recorded), `ws apply`, `ws reconcile`, `ws record` and `ws edit`. **The state is looked at again right before each change:** a session may have been open before the interruption. Neither `WS_BACKED_UP` nor `WS_NO_BACKUP`, apart or together, is a way past it; anywhere else both do what they did |
| **`ws update`** | Its pull stays first. Its apply is stopped by the hook, and what has changed before that is documented (README, Troubleshooting) |
| **Recovery** | At exactly the intended name, over nothing and into nothing, only the content that was looked at, checked afterwards. On Linux in two steps (a second name, then the first one's removal). Stopped between them it is not called complete: `ws` says so, and the same command finishes it |
| **Stored contents** | None is cleaned up while any candidate index lies beside the index, also beside a good one |
| **Limits** | 1 MiB for the registry, 16 MiB for the index, 32 candidates, held while reading |
| **Names** | `.<name>.ws-tmp-<process id>-<16 hexadecimal digits>`, made exclusively. The old form counts as a candidate too |
| **Files** | `core/fs.rs`, `workspace/{registry,open,select}.rs`, `workspace/resume/{mod,rows,notes}.rs`, `dotfiles/{store,hook,reconcile,apply,session}.rs`, `commands.rs`, `records/{runs,bench}.rs`. (`core/owned.rs` and `workspace/discover.rs` were approved and not needed) |
| **Existing tests** | Two may change. The unit test of private files in `core/fs.rs` (a leftover with a loose mode is not touched any more). And `creation` in `registry_race_reference.rs`: against the released 0.1.19 it stays what it was; against this build the second first-ever open is refused, the first can finish, and the next open has both entries |

**No normaliser of the frozen records had to change,** against what section 6 expected. In those four cases the existing tests hold the program to an expectation that was decided for it, and not to the Python's text, and none of the four has the temporary name in it. The records, their digests, those tests and T7 are untouched. What did change is the message of a run or benchmark whose record cannot be saved: it names `record.json`, and no longer a temporary file that is gone.

**One thing is not as section 5, point 6, says.** `ws status` is mise's own command and says nothing about the index. `ws baseline status` and `ws reconcile` do.

## 8. What was decided later on 2026-12-29

The first review of the branch found places where section 7 was not kept. The owner decided on them in two rounds.

| | Decision |
|---|---|
| **Size** | At most **600** lines, absolutely (400 and 460 before) |
| **Files** | Also `palette/dispatch.rs`, for the refusal alone. `core/owned.rs` and `workspace/discover.rs`, not needed in section 7, are needed now |
| **Recovery** | A command of `ws`, `ws baseline put-back <digest>`, in place of the shell text of section 7. It **copies** the candidate and leaves it where it is; a person removes it. Nothing is rolled back by itself |
| **What gets the name** | The file that was made for it, and only if it has the bytes that were chosen. What Linux cannot rule out is reported, and is the owner's to accept in the final review |
| **C2** | Holds for the palette too, and where the state of the index cannot be told (a directory that is away or cannot be entered). In healthy states both variables do what they did |
| **Dotfiles** | What cannot be put in place is kept in `dotfiles/kept` in the state directory, private, and not where mise would copy it from. A person's work on a conflict stays until it is written |
| **A project by a word** | Only with a registry that could be read; otherwise nothing is opened or written |
| **Left as they are, and documented** | Findings 17, 23, 24, 26, 27 and 29 of the first review |

Two answers differ from what the program did before 0.3.1. `ws reconcile` changes nothing where the state directory lies inside a directory that mise copies whole. And a dotfile that is saved while it is written stays, which is an error of the write.

## 9. What the owner decided on 2026-12-30 and 31

The owner read the finished branch, and then the measured proposal for what was found in it.

| | Decision |
|---|---|
| **Size** | At most **750** lines, absolutely (600 before). It is 750. The features are frozen: what was left of the 750 was for faults in these corrections alone |
| **Files** | Also `dotfiles/model.rs`; more in `dotfiles/apply.rs` and `dotfiles/session.rs`. Not `dotfiles/backup.rs` and `core/process.rs` |
| **A recovery that is called one** | Only after the bytes were read again at their place. Otherwise it says what is known, the candidate stays, and nothing at the place is removed or written over |
| **"Cannot be compared"** | Is not "unchanged". A dotfile that cannot be compared right before it is replaced or removed stays |
| **An index that is there and cannot be read** | Stops what would change something, whatever is set. Section 8 had left that open |
| **A template that is saved while mise is asked** | Not deferred. It is never recorded as deployed, with a baseline or without one |
| **Where private copies are kept** | Not in what mise manages, nor in the checkout; asked again after a person's answer and before each copy. Where it cannot be told: refused. A refusal because of an excluded part of an entry is accepted, and documented |
| **Two reconciles at once** | One after the other, if it can be shown that an edit is lost otherwise. It could. An apply can't wait for them, so there what a person made of a template's conflict is kept as well |
| **Accepted, and documented** | On Linux a process of the same account that writes on purpose to the file of a recovery (finding 28); hard links and `/proc` for a recovery; what Windows shows as a reparse point; another file system; what mise does once it runs |
| **Left for a later decision on compatibility** | `ws resume --json` ends with 0 for a registry that is there and cannot be used. A frozen record holds that |
| **Demonstrations with the real mise** (2026-12-31) | Only where the live checkout and the real config cannot be reached or written to, after one had reached both. All were made again so |
| **Before a release** | The writes are measured on a Windows PC with endpoint protection. The script is prepared and tried on a hosted runner; running it there needs an approval of its own |

## 10. What the owner decided later on 2026-12-31

The owner read the final pull request and its evidence, accepted the box for demonstrations and commits, and withheld the merge and the measurement on a PC until some of what was left was corrected.

| | Decision |
|---|---|
| **Size** | At most **775** lines (750 before), for what is in this table and what its tests find, and nothing else. It is 775 |
| **Files** | Also `dotfiles/backup.rs`, for the clean-up alone |
| **h13, a word taken for another project in WSL 2** | Mandatory. A regression, and against what was decided for finding 19. (The tests found later that 0.3.0 does it too, seldom.) No fixed wait may decide which project is meant, and what is not known may not become an action on another one. First use and completion stay as they are |
| **h4, the clean-up by way of links** | Mandatory. Nothing unrelated is removed. Where that cannot be made sure, the files stay and it is said |
| **h12, private copies that an older `ws` left** | Mandatory. They are not deployed by `ws apply` or past the hook before an apply, and neither variable is a way past that. Nothing is moved or removed by itself; the message says what to do |
| **h3, a home whose path is not valid UTF-8** | To be corrected, after it was shown that another checkout can be applied: such a home is refused before anything that could change a file, whatever is set |
| **h1, edits inside a marked block** | Full protection is put off to a release of its own, as a technical debt. Until then no message may say more than was looked for |
| **h15** | What a success says is written down exactly (evidence) |
| **Performance** | Accepted for this release: about 152 % more for `ws reconcile --record`, and 59 % for the hook after an apply that deployed a template anew, at 240 files. Recorded as work for later, and not touched in 0.3.1 |
| **Everything else that was left** | Accepted as it is |
| **Found by the tests of h13, and not decided then** (k1 in the evidence; section 11) | In WSL 2, on a disk of Windows, `ws` now and then calls a write a failure that was none. The correction takes 4 lines, 779 in all, and the ceiling was 775: it was measured and tried outside of the pull request |
| **The measurement on a PC** | Not yet. First a new candidate of the final program, with its sums and its rehearsal; then the owner is asked |

**Left for a release of its own, by these decisions:** full protection of edits inside a marked block; the two commands that take longer; the status of `ws resume --json` for a registry that is there and cannot be used (section 6).

## 11. What the owner decided in the afternoon of 2026-12-31

The owner read the pull request with 775 lines and its evidence.

| | Decision |
|---|---|
| **Size** | At most **779** lines, absolutely, for k1's correction in `core/fs.rs` and nothing else. It is 779 |
| **k1** | Corrected, its tests first. It waits only after a rename that succeeded and where nothing seems to be there; for a bounded time, without a busy loop and without writing again; ordinary writes don't sleep. What stays away is a failure as before, and what was written is kept. Another file that comes meanwhile is treated as it always was. What a success promises is written down, apart from what a recovery promises |
| **The hosted runs with two `ws`** | Look at what is in the registry, not only at whether there is one |
| **j13, j14, j15, j20** | Looked into, with made-up files and repositories, and **not corrected**: what is shown comes to the owner with a small measured correction for each. They do not count as accepted |
| **Performance** | The hook before an apply with `WS_BACKED_UP=1` takes about 49 ms more (h12). Accepted for this release, as a debt; the earlier two stay on record |
| **The measurement on a PC** | Not yet. A new candidate of the final program replaces the one before |
| **#275** | Stays a draft. No merge, release, pin, deployment or activation |

**Waiting for the owner then,** with what each would take (evidence, "What each would take"): A to E, and the findings of the last two readers that are not among them. Decided on 2027-01-01: section 12.

## 12. What the owner decided on 2027-01-01

The owner read the evidence for j13, j14, j15, j20 and m4, and the draft for each.

| | Decision |
|---|---|
| **Size** | At most **830** lines, absolutely, measured in a scratch copy first. It is 830 |
| **Files** | `dotfiles/apply.rs`, `hook.rs`, `reconcile.rs`, `commands.rs`, `core/fs.rs` and, newly, `core/process.rs`, for these corrections alone |
| **A (j13)** | Approved, with every one of the 18 cases. The two variables keep what they mean for a backup. Neither is a word for handing out private files. Where a protected test contradicts that, its very expectation is named before anything about it is changed |
| **B (j15)** | Approved: `ws reconcile --apply`, a pick in its session, and `ws edit --apply`. What else is in the same directory has to go as before |
| **C (j14)** | **Put off.** This repository's lint refuses `symlink` and `symlink-each`. The limit is documented. No new mode and no change to the lint |
| **`track`** | **A technical debt of its own:** mise puts a tracked file's contents into its own history when it is only asked for its status. To be considered before this repository takes an entry with that mode |
| **D (j20)** | Approved: that another checkout could choose restic's program, settings, credentials, proxy or the place of a relative repository is reason enough, without `forget` or `prune` |
| **E (m4)** | Mandatory. No longer wait without a whole copy; the contracts of a replacement and of `put-back` stay as they are; what another writer wrote is not overwritten, and the last whole copy is not removed |
| **The measurement on a PC** | Not yet. A new candidate of the final program replaces the one before |
| **#275** | Stays a draft. No merge, release, pin, deployment, activation, and no later stage |

**Waiting for the owner:** whether an apply should be refused wherever mise doesn't say what it manages, also with a variable. It would close the last way in A (a source outside the checkout that mise doesn't tell of), takes about 20 lines more than there is room for, and contradicts three protected tests (evidence, "What A leaves open"). And, for a later correction, whether the moment between a rename and its copy is to be closed by looking at the directory's listing, in which a hidden file is found (evidence, "E: ended while it waits"); nothing of that is built or tried.
