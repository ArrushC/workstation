# ws phase 3: evidence

Design: `2026-12-22-ws-phase3-design.md`. Plan: `../plans/2026-12-22-ws-phase3-provisioning.md`. One section per step, in the order they
happened. What was read, what was computed, what was tried in isolation and what ran on a host are kept apart. No private name, permission rule
or value from a person's settings stands here.

## Design: reviews and the ownership model (2026-12-22, documents only)

Nothing of phase 3 is implemented. No host, release, pin or production file was changed for any of this.

### The independent reviews

Each reviewer was a fresh agent that had not written the text, with a written brief: read-only, a scratch directory of its own, made-up data, nothing of ours started, no real settings file opened.

| | Read | Result |
|---|---|---|
| A, B, C | The amended design and plan, a third each: settings; environments; commands, tests and stages | No blocker, 12 major |
| Fourth | The corrected documents, 6.5 above all, with models of its own | No blocker, 3 major, all in 6.5 |
| Fifth | The final ownership rule, interruption, the first migration, the four residual cases | Below |

The 15 major findings of the first four, each checked by the author against the code or the documentation before anything was changed:

| Finding | What changed |
|---|---|
| After an interrupted update `ws` could claim a rule that a person wrote | The record holds a pending step with digests of the settings before and after |
| Three more ways to misjudge a rule: after an interrupted *first* run, in a run after a pending step, and when the repository stops naming a list | Each list is marked settled or not, and a run goes on from what counts, not from the old record |
| "Absent" was decided at one look | Two looks, 250 ms apart |
| The guard check missed settings in `env` and a policy helper | Added |
| The warning was not repeated on the path an ordinary Windows update takes | Repeated there too |
| The test for problem 13 passed without the fix | It runs without `claude` and with a failing download |
| Cleanup opened generations by path | Everything is reached from the held root |
| Interrupts were lost in the interfaces, and undescribed after publication | Both specified |
| The recipe tests could miss a changed environment, file or table line | They record all three, and released lines are held unchanged |
| The planned directory type could not do what the launchers needed | Interface corrected, and what the requirements do not ask for cut |
| Several tests could not be written with the stand-ins | The stand-ins are extended, the seams named |
| A launcher conflict would have stopped the bootstrap *before* the guard hooks are merged | It is loud, but not a failure |
| The tool-list generator writes an empty block when an input cannot be parsed, and exits 0 | Problem 18, repaired in stage 3.3 |

(The second row is three findings.)

### A reviewer did not keep to the brief

Reviewer B reported this about its own work, unasked. It is kept as it was written:

> I fetched four public mise 2026.12.0 source files with `curl` into my scratch directory. One uv source file was refused with 404. The brief allows only the web tools.

> I ran bare `python3` twice, to check the two hashes and to read `uv.lock`, instead of the interpreter you named.

It also listed the host's provisioning directories, `~/.local/bin` and mise's node and python directories, read-only, and stated: "I changed nothing outside the scratch directory."

What it means: the brief limited the network to the web tools and named one interpreter by its path, started with `-I`. A bare `python3` is whichever is first on the host's `PATH`. Both are breaches of the rules for reviewers, whatever they did. Nothing was changed by them as far as the reviewer's
report and the unchanged state of the checkouts show; that is the extent of what is known. B's findings were not taken on its word: each was checked again by the author. The files it fetched are kept in its scratch directory. The brief of the fifth review names both cases.

### The owner's corrections

Two points that the reviews had let pass were rejected by the owner on 2026-12-22:

- A list that equals the repository's, rule for rule, was taken as ours when there was no record. **Equal content does not establish ownership.** The models had not shown it, because of what they took as given (below).
- Each host was to be updated once with the old merge shortly before the switch, to make the lists equal. That merge removes a person's rules: **a preparation that destroys what the migration is to preserve.**

A third point was a gap: `--keep-rules` and `--drop-rules` applied to whatever was in conflict when they ran, not to what the person had been shown.

### The ownership rule as a model

`../acceptance/phase3-ownership-model.py`: pure computation, no file read or written, nothing started. It keeps what the rule cannot see (who put each rule there, and what a person was shown before they decided) beside what the rule sees.

```
python3.14 -I docs/superpowers/acceptance/phase3-ownership-model.py cases
python3.14 -I docs/superpowers/acceptance/phase3-ownership-model.py histories <count> <first seed> [fault]
```

**The written-out cases:** 22, all as section 6.5 says. 18 are regression cases; the last four describe the residual ones.

**Generated histories** of 4 to 18 steps over two lists: 600,000 (seeds 0 to 599,999), **none read wrongly**. A decision took effect in 190,753 of them. A residual case was met: 1 in 6,508 histories, 3 in 11,772, 4 in 13,653. (Case 2 is no misreading: the rule asks.)

**Each wrong form of the rule, put back,** in 60,000 histories from seed 1,000,000:

| Form | Was in a draft | Read wrongly | The shortest history that shows it |
|---|---|---|---|
| `exact`: a list equal to the repository's, rule for rule, is ours | yes, until the owner's final points | 32,053 | One run without a record. A person's rule that the repository also has is claimed; the repository drops it, and it is gone |
| `subset`: a list with nothing but repository rules is ours | yes | 11,116 | One run without a record, the list shorter than the repository's |
| `unbound`: a decision applies to whatever waits | yes, until the owner's final points | 5,002 | A run reports a conflict; the person answers `--drop-rules`, and between its look and its write another program adds a rule: dropped with the rest |
| `raw-base`: after a pending step, a run goes on from the raw old entries | yes | 1,453 | See the case `written_again_after_a_stop_and_two_runs` |
| `unnamed`: an unsettled list that the repository does not name is entered as settled | yes | 1,006 | See `a_waiting_list_the_repository_stops_naming` |
| `no-pending`: old and new sets are written together before the settings | yes | 728 | See `written_after_a_stop` |
| `lost-is-first`: a lost record is taken for one that never was | yes, until the owner's final points | 462 | See `a_lost_record_is_not_a_first_run` |
| `looked-once`: a decision's state is checked at the start only, not at each attempt | no: a trap for the implementation | 272 | See `a_rule_that_came_during_the_answer` |
| `stale-ours`: a waiting list keeps rules in `ours` that are no longer in the file | yes | 6 | See `written_again_while_its_list_waits` |

`stale-ours` is why the cases are written out as well: histories meet it only once in 10,000. The command with the fault's name prints the shortest history of every kind of breach, with the state before each step.

**The earlier models were wrong too,** and it is worth knowing how:

- All of the author's five began from lists that the old merge had written, so every rule in them was ours. Three had an excuse ready for a person's list that equals the repository's. So the owner's first point appeared as one of the things that cannot be known, not as a fault.
- One excused every misreading of a rule that the record had as ours, also where only a stopped run had entered it. That hid a finding about interrupted runs.
- Until the last but one, the repository could not stop naming a list, so that fault could not appear. The fourth review, with models of its own, found it and the two others in 6.5.
- The final one first reported 6 histories of its own as wrong: a residual case was booked one step late. The book-keeping was changed, not the rule.

A model shows that the rule does what it says in the situations it can generate. It does not show that the Rust will follow the rule (stage 3.1a's tests are for that), nor that no other situation exists. What it leaves out: rules that are not texts, a
`permissions` that is no object, two `ws` at the same time (the lock), and the moment between the last look and the rename (6.4).

### The fifth review

To be entered when it has been made.
