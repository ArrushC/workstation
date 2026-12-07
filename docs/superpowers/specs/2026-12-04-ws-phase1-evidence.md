# ws Phase 1: evidence

Plan: `docs/superpowers/plans/2026-12-04-ws-phase1-dotfile-core.md`. Every entry is labelled
**verified** (run; where and what it printed), **from documentation** or **not testable
here**. Status: stages 1 to 4 done; later stages are added as they land.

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

## Stage 3: the baseline store and backup sets, as a library (release 0.1.2)

No command changed hands: `baseline` is still the Python's, and nothing on a host uses this
code yet. Stage 2's exit, verified first: `ws-v0.1.1` published (immutable, from `3fef75d`);
the pin job logged `release to propose: 0.1.1; pin branch: 0.1.0; PR: 175 (draft: true);
production: false -> rewrite`; #175 is `[not for merge] chore(ws): pin ws-v0.1.1`, a draft,
with only `production-pin` failing.

What was built: `core::fs` (atomic private writes), `dotfiles::store` (the index, blobs and
lock) and `dotfiles::backup` (backup sets). Each test below names the guarantee it holds.

**The format is the Python's, byte for byte** (verified on Linux, WSL and CI, and on Windows in CI, against Python 3.13 and 3.14):

| Guarantee | Test |
|---|---|
| The index is written exactly as `json.dumps(doc, indent=1)` writes it, for any document | `index_is_written_as_python_writes_it`, `strings_are_escaped_as_python_escapes_them` (quotes, backslash, control characters, DEL, non-ASCII, a character outside the BMP as a surrogate pair) |
| Python's own serializer reproduces an index this wrote, byte for byte | `rust_writes_the_index_as_python_would` (keys with non-ASCII, tab, quote, backslash, emoji, DEL), and again after 160 mixed writes |
| Records Python wrote are in the next index exactly as Python wrote them, including fields this version does not know | `rust_keeps_pythons_records_byte_for_byte`, `unknown_record_fields_survive_a_save_in_their_order` |
| Sorted keys, trailing newline, mode 0600; directories 0700; lock file 0600 | `a_saved_index_is_sorted_private_and_ends_with_a_newline` |
| Content is bytes: not UTF-8, NUL, CRLF all round-trip, through blobs and through backups, and across the two implementations in both directions | `python_reads_bytes_rust_wrote`, `non_utf8_and_crlf_content_round_trips`, `non_utf8_content_round_trips`, `a_set_holds_the_bytes_and_says_where_they_came_from`, and Python reading `b"\xff\xfe\x00not utf-8\r\n"` back after a Rust save |

**The lock excludes across the two implementations** (the real Python `Store` and the real
Rust one, separate processes, one state directory; verified on Linux and on Windows, where
all five tests below pass on the GitHub runner):

| Guarantee | Test |
|---|---|
| Python holds the lock: Rust's save is still waiting after 1.5 s, and completes when Python lets go; both records are there, read by both | `python_holds_rust_waits_then_saves` |
| The reverse | `rust_holds_python_waits_then_saves` |
| Python holds, short timeout: Rust says "baselines not saved: another ws held…", keeps its change pending, and the index is untouched | `python_holds_rust_gives_up_keeping_changes` |
| The reverse, with Python's own message | `rust_holds_python_gives_up_keeping_changes` |
| Two Python and two Rust writers, 40 saves each, at once: all 160 keys present with their content, read by both, and the index still canonical | `mixed_writers_lose_nothing` |

The lock is the one the Python takes on the same file: `flock` on Unix; on Windows the
standard library's exclusive lock on `baseline.lock`, which covers the one byte
`msvcrt.locking` takes. That the two exclude each other on Windows was the one
assumption that could have sent this stage back to design; it is now measured, not assumed.
Windows found two things on the way: opening a directory as a file is "access denied" there
(now also read as "nothing there"), and a lint that only that build has.

**An index that cannot be used, and interrupted writes** (one Rust test per Python test in
`tests/test_store.py`, same names):

`a_damaged_index_is_reported_kept_and_replaced`, `every_shape_ws_cant_use_counts_as_damaged`
(eleven shapes, three more than the Python's test), `another_format_version_is_read_only`,
`a_newer_format_written_meanwhile_is_not_overwritten`, `an_unreadable_index_is_read_only`,
`a_missing_or_altered_blob_is_no_baseline`, `store_for_another_home_is_read_only`,
`two_stores_keep_each_others_updates`, `one_stores_cleanup_spares_anothers_unsaved_blob`,
`no_lock_is_held_between_load_and_save`,
`a_held_lock_makes_save_wait_then_give_up_keeping_the_changes`, and
`a_write_cut_short_leaves_the_old_index_and_is_cleaned_past` (what a save killed between its
temporary file and its rename leaves: the old index is intact and read, the next save
succeeds, another writer's temporary blob is not removed). A crash cannot leave the lock
held: it is the operating system's and goes with the process.

**Backup sets:** `sets_made_in_the_same_second_never_collide`,
`backup_sets_from_both_never_collide_and_both_read_them` (four Python and four Rust processes
at once: eight distinct sets, each read back by both implementations),
`store_and_backups_are_private` (0700 at every level, 0600 files, the manifest remembers the
original's mode), `only_the_newest_fifty_sets_are_kept`,
`manifests_from_before_why_and_mode_were_recorded_still_read`,
`a_path_outside_home_and_checkout_goes_under_abs`.

**Found in the independent review of the persistence and concurrency code, and fixed:**

- *An index Python reads as valid could have been set aside as damaged, and replaced.*
  Python writes a file name that is not UTF-8 as a lone surrogate escape (`\udce9`), and
  accepts `NaN`; this program cannot hold either, so its parser rejected the index, classed it
  "damaged", and the next save would have started a new index with only its own key. Now
  "damaged" means what it means to the Python: text Python itself could not read
  (`dotfiles/pyjson.rs` checks syntax as CPython's scanner does). An index Python reads and
  this cannot hold is read-only here and left byte for byte as it is.
  `an_index_python_reads_and_this_cannot_is_left_alone`,
  `a_save_meeting_such_an_index_keeps_its_changes_and_the_index`, and against the real Python:
  `an_index_only_python_can_read_is_left_alone`.
- *One home spelled two ways was two homes.* `HOME=/home/u/` gave this program `/home/u/` and
  Python `/home/u`; each then saw the other's index as another home's and silently recorded
  nothing. The home is now normalised as Python's `Path` does.
  `a_home_spelled_differently_is_the_same_home` (through the store as ws itself opens it).
- *A short file could be renamed into place.* A write error that surfaces only at close (a
  full disk or a quota on a network home) was dropped. The file is now flushed to disk and the
  error checked before the rename; this applies to backup copies too.
- A version number of any size is a version (read-only), not "no version" (replaceable):
  `a_version_of_any_size_is_a_version`.
- Numbers in fields this version does not know are written back exactly as Python wrote them:
  `numbers_this_version_does_not_know_are_written_back_as_python_wrote_them`.
- Nothing in a path can take a backup copy out of its set (`..`, a root, a Windows UNC
  prefix): `nothing_in_a_path_takes_the_copy_out_of_the_set`.
- A file saved twice in one set counts once, as in the Python: `a_file_saved_twice_counts_once`.
- The lock is tried again until the deadline on any error, as the Python does.
- The waiting tests now hold the lock for 1.5 s, so a slow start cannot pass for a wait.

**Three persistence-safety points raised by the owner before the merge, and addressed:**

- *No path is ever written to persistent state with characters replaced.* The index and a
  backup manifest hold text. A home directory that is not valid UTF-8 now stops the store
  from opening by default, with a message, where it would have been recorded with
  replacement characters (naming a directory that does not exist). A file whose path is not
  valid UTF-8, or has a tab or line break in it, is refused by a backup set before anything
  is written: no set is claimed, no copy made. File *contents* are untouched by this: any
  bytes at all are stored and backed up as they are.
  `a_path_the_manifest_cannot_hold_exactly_is_refused_before_anything_is_written`, and the
  home cases in `follows_the_python_rules`.
- *A manifest line that did not reach the disk fails the save.* The manifest is flushed and
  the result checked before `save` returns, as for the copy itself, and the file is entered
  in the set's own record only after that.
  `a_manifest_that_cannot_be_written_fails_the_save` points the manifest at a full device
  and expects the save to fail with "no space left" and the file not to be counted as saved.
- *Two different files can never share one copy.* A path with a `..` in it, a relative path,
  and a Windows network-share or verbatim path are refused with a reason; the earlier fix
  had dropped the `..`, which could have sent two files to one place. Ordinary paths go
  exactly where they always went (`home/…`, `repo/…`, `abs/…`, a drive letter without its
  colon). Behind that, a save whose destination is already another file's copy is refused
  and the first copy left as it is. `a_path_that_is_not_plain_and_resolved_is_refused`,
  `two_files_never_share_one_copy`.

**What "safe" does and does not mean here** (also at the top of `core/fs.rs`):

- *A process that dies:* every write goes to a temporary file and is renamed over the real
  one, so the real file is the old content or the new, whole. Tested.
- *Power loss:* the new file's content is flushed before the rename, so a short or empty
  file is never renamed into place. The rename itself is not made durable (the directory is
  not synced; Windows has no way to, and the Python never did). After a power cut the index
  may be the previous one, as if the last save had not happened; it is never a mixture.
  Not tested: it cannot be, short of cutting power.
- *Permissions:* 0600 files and 0700 directories are Unix permission bits, set whatever the
  umask, and tested there. On Windows no permission is set or checked: files take the access
  rules of the directory they are created in, which for the state directory is the user's
  own profile.

Not verified, or different on purpose:

- An index holding a file name that is not UTF-8 is read-only to this program. Managed
  targets come from `config.toml` and the checkout, so such a key is not expected; if one
  appears after the Python is gone, baselines on that host cannot be recorded until it is
  removed. The message says why.
- On Windows a rename onto the index is retried for at most a second on "access denied" or
  "sharing violation" (the endpoint-protection case). The Python's store did not retry.
- When the lock file cannot be opened at all, a save here returns "not saved" with the
  reason; the Python raised.

## Stage 4: patch application, the dotfile model, and the `baseline` command (release 0.1.3)

Stage 3's exit, verified first: `ws-v0.1.2` published (immutable, from `990e6a0`); the pin
job logged `release to propose: 0.1.2; pin branch: 0.1.1; PR: 175 (draft: true); production:
false -> rewrite`; #175 is `[not for merge] chore(ws): pin ws-v0.1.2`, a draft.

`baseline` (`snapshot`, `record`, `status`) is now the binary's own. Nothing on a host uses
it yet: the hook tasks still run the Python until stage 8.

**Byte-preserving patch application and three-way merge** (`dotfiles/diffs.rs`; bytes
throughout, lines split on `\n` only):

| Guarantee | Test |
|---|---|
| The same result as the Python, or the same refusal, on patches Python's own `difflib` makes and on every way of cutting them short, prefixing or corrupting them | `apply_unified_agrees_with_python_on_a_corpus`: over 500 cases from 300 random edits, including header-like content, CRLF lines and non-ASCII |
| Content that looks like a diff's own lines (`--- x`, `+++ y`, `@@ … @@`) is content | `header_like_content` |
| A patch that stops inside a hunk, has wrong counts, a wrong start, a line that is no hunk line, or no hunk at all is refused | `incomplete_patches_are_refused`, `mise_style_missing_file_and_mismatch` |
| CRLF survives, and a CRLF file is not an LF file | `crlf_lines_survive` |
| A missing final newline is kept or made exactly as the patch says, in all three combinations | `a_missing_final_newline_is_kept_or_made_as_the_patch_says` |
| Bytes that are not UTF-8, and NUL, pass through | `bytes_that_are_not_utf8_pass_through` |
| A file with a NUL in its first 8 KiB is binary | `binary_is_a_nul_in_the_first_8k` |
| A three-way merge merges, counts conflicts, and passes CRLF and non-UTF-8 bytes through; it runs with no user or system git config | `merge3_merges_and_counts_conflicts` |

One deliberate difference: the Python decoded mise's diff as text with replacement
characters, so a template with bytes that are not UTF-8 could never be rebuilt, or was rebuilt
with those bytes replaced. Here the patch is applied to bytes.

**Classification, exactly as the Python's** (`dotfiles/model.rs`):

| Guarantee | Test |
|---|---|
| Every combination of live, repo and baseline being absent, equal or different gives the Python's class, and the Python's answer to "would an apply lose this?" | `file_entry_classes` (15 combinations, the mode-only case, and three for a template whose render is unknown) |
| A directory entry is judged file by file; excluded names (any path component, shell patterns) and files only the live directory has are never listed | `directory_entry_is_per_file`, `excludes_match_any_component_as_fnmatch_does` |
| A file the repo dropped is still seen, through the baseline; one deleted here is "deleted", and neither is at risk | `removed_from_repo_and_deleted_locally` |
| A template is judged by mise's state: applied means the live file is the render; one that differs is unknown, never recorded, and at risk unless the baseline holds the live file | `templates_are_judged_by_state_when_not_rendered` |
| A missing source is said, and nothing is at risk (mise refuses the whole apply) | `a_missing_source_is_said_and_nothing_is_at_risk` |
| Recording forgets entries no longer declared and files gone from both sides; an empty status forgets nothing | `record_forgets_entries_no_longer_declared_and_files_gone_from_both_sides`, `a_status_with_no_entries_forgets_nothing` |
| Content is compared as bytes | `content_is_compared_as_bytes` |
| A managed file whose name is not valid UTF-8 stops the model with a reason: nothing is guessed about any file | `a_file_whose_name_is_not_utf8_stops_the_model_with_a_reason` |

**The hooks, against the Python on the same inputs** (`tests/baseline.rs`; each scenario is
built twice, one hook run through each implementation, and stdout, the exit status and the
state directory compared: index records, blobs, each backup set's entries and the bytes of
every copy):

| Scenario | `snapshot` | `record` |
|---|---|---|
| in sync | same | same |
| a local edit (CRLF and a byte that is not UTF-8) | same | same |
| never recorded, and an entry not deployed yet | same | same |
| a directory: edited, repo-changed, dropped, deleted, nested, excluded, unmanaged files | same | same |
| templates: one edited here, one changed in the repo | same | same |
| a missing source, a symlink entry, a mode-only difference | same | same |
| backups cannot be written | same (exit 3) | |
| the caller already backed up (`WS_BACKED_UP=1`) | same (silent, exit 0) | |

`status` matches on a populated and an empty store. On the real home of the WSL host
(read-only, with a scratch state directory) both print `nothing to back up (109 managed
file(s) checked…)`.

**Fail closed** (design 5.4). The exit-status contract is unchanged, 0 or 3 (2 for an unknown
action); what changed is when 3 happens:

| Case | Result | Test |
|---|---|---|
| nothing the apply would overwrite | 0, `pre-apply backup: nothing to back up` | `nothing_to_back_up_goes_ahead` |
| a local edit | 0, `backed up 1 local edit(s)`, the copy holds the checked bytes | `a_local_edit_is_backed_up` |
| a file with no baseline | 0, backed up, and not called an edit | `a_file_with_no_baseline_is_backed_up_and_not_called_an_edit` |
| a file cannot be backed up | 3, names the file and why | `a_local_edit_that_cant_be_backed_up_stops_the_apply` |
| the check cannot run: mise fails, prints something that is not JSON, or is not there | 3 *(the Python: 0)* | `a_check_that_cant_run_stops_the_apply`, `a_check_that_cant_run_for_want_of_mise_stops_the_apply`, and against the real Python `a_check_that_cant_run_is_where_the_two_differ` |
| the home cannot be told; the binary is older than the checkout's pin; an unexpected failure inside the check | 3 | `the_hook_never_exits_with_any_other_code` |
| `WS_NO_BACKUP=1` on either failure | 0, with a warning every time; silent and still backing up when nothing is wrong | `the_override_goes_ahead_and_says_so_every_time` |
| `WS_BACKED_UP=1` | 0, silent | `a_caller_that_backed_up_skips_it` |
| `record`, whatever fails | 0, says why | `record_never_fails_a_bootstrap` |

**A baseline that cannot be trusted is treated as no baseline.** With the index damaged, in
another version, for another home, or holding something this program cannot represent, a live
file that differs from the repo is backed up as "no baseline", and the index is left exactly
as it was: `an_unusable_store_never_lets_an_edit_through_unsaved`.

Performance, same host, real home, real mise, scratch state, hyperfine 12 runs:
`baseline snapshot` 91.5 ms ± 10.1 natively, 158.0 ms ± 9.6 in Python; `mise dot status
--json` alone is 78.2 ms ± 11.2. So about 13 ms goes on reading and hashing 109 files and the
rest is mise.

The Python suite: 141 tests as itself; through the binary 141 with one more skipped (the
Python's own test of the old fail-open behaviour, which the binary deliberately does not
have).

**Found in the independent review of the classification and backup logic, and fixed:**

- *A message that could not be written turned "stop" into something else.* Printing was done
  with calls that abort the program when the write fails. With the backups unwritable and
  standard error on a full disk, the hook left with an abnormal status instead of 3, and the
  hook tasks, which today pass only 3 through, would have let the apply overwrite the edit.
  The exit status is now decided first and printing cannot change it, and the whole hook sits
  inside a guard that yields 3 for `snapshot` and 0 for `record` whatever happens.
  `a_message_that_cannot_be_written_does_not_change_the_exit_status` (standard output and
  error on `/dev/full`), `an_unexpected_failure_inside_the_check_stops_the_apply`.
- *A status of the wrong shape read as "nothing to back up".* `[]`, `null`, `{}`,
  `{"files": {}}`, an error object, or a list of things that are not entries all gave an
  empty model and exit 0, with a local edit present. The status must now be the document mise
  prints, or the check could not run. `a_status_of_the_wrong_shape_stops_the_apply`,
  `a_status_of_the_wrong_shape_is_an_error_not_an_empty_model`.
- *The pin guard came before the caller's promises.* A binary older than the checkout's pin
  stopped the apply even with `WS_BACKED_UP=1` or `WS_NO_BACKUP=1`. An older binary is now a
  check that could not run, handled like any other, after `WS_BACKED_UP`; and a usage error is
  still exit 2. `an_older_binary_stops_the_apply_unless_the_caller_has_spoken`.
- *An exclude pattern could hang the hook.* The matcher tried every split at every `*`:
  `*a*a*a*a*a*b` against 120 `a`s had not finished after a minute. It now retries only the
  last `*` and is linear in pattern times name.
  `a_pattern_with_many_stars_is_matched_in_no_time`.
- *When some files were copied and one could not be, only the failure was said.* Both are
  said now, as in the Python: where the copies are, then what could not be copied.
  `some_copied_and_one_not_says_both_and_stops`.

**Raised by the owner before the merge: a status entry that does not say enough must not
read as safe.** The first fix checked only that each entry had a target and a mode; a missing
`source` or `state` still became an empty string, and an entry with an empty source read as
"removed from the repo", which is not at risk. Now (`validate_status`):

- every entry must have a `target`, a `mode` and a `state`, each text that is not empty, and
  a mode ws knows (`copy`, `template`, and the ones mise looks after itself: `symlink`,
  `symlink-each`, `track`);
- an entry ws answers for (`copy`, `template`) must also be in a state ws can reason about
  (`applied`, `missing`, `differs`, `source_missing`) and name its source (`origin.source`,
  else `source`). A state such as `would_remove`, or one a later mise adds, is a check that
  could not run, not an ordinary entry;
- mise's output is decoded strictly: bytes that are not valid UTF-8 are output that could
  not be read, never read with characters replaced.

Checked against what the pinned mise really prints. On this host mise 2026.12.0 gives every
entry `target`, `source`, `mode`, `state`, `origin {config, config_root, environment,
source}`, `nested` and `omitted`, all text where ws reads them; that document (47 entries,
home path rewritten) is a test fixture and is accepted whole
(`the_pinned_mises_own_status_is_accepted`), as are a source given by either field alone, an
absent or null `origin`, absent `edits`, and fields ws has never seen
(`what_mise_legitimately_prints_is_accepted`). Against the real home with the real mise the
hook still reports `109 managed file(s) checked`.

Regression tests, each with a local edit present, each expecting exit 3, no backup set, the
live file untouched, exit 0 only with `WS_NO_BACKUP=1` (with its warning), and `record`
exiting 0 without changing the index:
`an_incomplete_or_malformed_status_entry_stops_the_apply` (15 cases: no, empty, non-text or
unknown state; no or unknown mode; no or empty target; no, empty or non-text source; an origin
that is not an object; an entry that is not an object; `edits` that is not a list; output cut
short), `a_status_that_is_not_valid_utf8_stops_the_apply`, and 22 shapes at the model's level
in `a_status_that_does_not_say_what_ws_relies_on_is_an_error_not_a_model`.

The comparison with the Python now includes standard error: the messages are the same, word
for word, in every scenario.

Differences from the Python that follow from failing closed, and what they cost:

- A file that cannot be read, a source directory that cannot be listed, or a managed file
  whose name is not valid UTF-8 stops every apply until it is fixed or `WS_NO_BACKUP=1` is
  set. The Python skipped an unreadable subdirectory without a word and went ahead when a
  live file could not be read.
- An unknown action is exit 2 at once; the Python opened the store and ran mise first.

Known and left as in the Python:

- A `copy` file entry whose source is absent, but which mise does not report as
  `source_missing`, is read as "removed from the repo" and so not at risk.
- `record` reports how many baselines it updated without checking that the save succeeded.

Deviations from the plan, stage 4:

- Template rendering (`mise dot diff` applied to the live file) and the display diff are not
  in this stage. Nothing here calls them: the hooks never render (as in the Python), and
  nothing shows a diff until `ws apply`. They arrive in stage 5 with their callers and tests;
  `apply_unified`, which rendering is built on, is here and tested.
- `reconcile` is wholly forwarded until stage 6, as agreed: no command is split by argument.
- The release profile no longer aborts on panic, so the hook can turn an unexpected failure
  into "stop the apply". The binary is 1.2 MB (it was 0.5 MB); most of that is the TOML
  parser for exclude lists.

## Stage 5: `apply` (release 0.1.4)

Entry: stage 4's release verified. `ws-v0.1.3` is published, immutable, built from `acf9f92`,
and `gh attestation verify` passes for both assets. The pin job rewrote draft PR #175 to
0.1.3 (`production: false -> rewrite`). On it: `pinned-binary-linux` (AlmaLinux 8 and 9) and
`pinned-binary-windows` pass, the full-toolbelt `linux` and `windows` jobs pass, and
`production-pin` fails, as it is meant to while activation is off.

What is native now: `apply`. Who does what is unchanged from the Python and stated at the top
of `crates/ws/src/dotfiles/apply.rs`: mise applies the dotfiles and renders the templates;
`ws` looks first, asks, checks again, backs up, and then runs
`mise -C <home> bootstrap --only dotfiles --yes <the caller's arguments>`. `ws` writes no
dotfile and renders no template. Production activation is still off: the shells' `wsa` runs
the Python until stage 9, so nothing a person types changes with this release.

**Verified** (Linux, WSL host; `cargo test --workspace` and the Python suite, both ways):

| Priority | How it is held | Where |
|---|---|---|
| CLI, argument forwarding, exit codes | Every argument after `apply` reaches mise as given (spaces, an empty one, `--`, `*`); `-h`/`--help` as argparse read it (prefixes, `-hx`, not after `--`, `--help=1` is exit 2). A stop or refusal is 1; otherwise the status is mise's own (0, 1, 2, 3, 7, 130 pass through); the hook's stop is 3 in the same situations | `arguments_reach_mise_as_given`, `help_is_printed_and_nothing_runs`, `help_is_read_as_argparse_read_it`, `apply_stops_are_1_and_the_hook_stop_is_3` |
| Confirmation | Shown, then asked only at a terminal; refused where nobody can be asked. Only an answer starting with `y` applies; an empty line, `n`, the end of input and input that is not text do not | `a_local_only_edit_is_shown_and_refused_without_a_terminal`, `it_asks_and_does_what_it_is_told`, `only_a_yes_is_a_yes` (10 answers), `an_answer_that_is_not_text_is_a_no`, `through_a_real_terminal` (a pty, no test switch) |
| Template rendering, byte-preserving | The render is the live file with `mise dot diff`'s own patch applied (`apply_unified`, stage 4); a diff with no hunk is a mode difference; a patch that does not apply exactly, or a `mise dot diff` that fails, leaves the file at risk and shown as "no diff to show" | `a_template_differing_only_in_mode_applies`, `a_template_that_cant_be_rendered_still_asks`, `a_render_mise_cannot_give_is_shown_as_unknown_and_still_asks`; against real mise below |
| Diff display | A picture only: `diffs::unified` takes two byte strings already in hand and returns bytes to print; it has no path to a file. Its output applies back to the same bytes | `what_a_diff_shows_applies_back_to_the_same_bytes`, `a_missing_final_newline_is_said_and_crlf_is_shown_as_it_is`, `the_diff_shown_agrees_with_difflib_on_a_corpus` |
| Revalidation after a yes | The whole check runs again: mise's status, the config root, every live file, every source, the baseline, and each template through mise's render | `the_recheck_goes_through_mises_render` (status and `dot diff` are each asked twice), `another_checkout_while_the_prompt_waits_stops_it`, `a_recheck_that_cant_run_stops_it` |
| Created, deleted, modified while the prompt waits | Each stops the apply with nothing backed up and nothing run: the file edited again; deleted; put back as the repo has it; another file put at risk; the repo side changed; the template's render changed; the baseline gone | `an_edit_while_the_prompt_waits_stops_the_apply`, `a_file_deleted_or_put_right_while_the_prompt_waits_stops_it`, `a_file_put_at_risk_while_the_prompt_waits_stops_it`, `the_repo_side_changing_while_the_prompt_waits_stops_it`, `a_template_render_changed_while_the_prompt_waits_stops_it`, `the_baseline_changing_while_the_prompt_waits_stops_it` |
| The backup is what was checked | The bytes the second check read are the bytes saved (CRLF, not UTF-8, a NUL, no final newline) | `the_backup_holds_the_bytes_the_second_check_read`, `it_asks_and_does_what_it_is_told` |
| No silent backup failure | Any file not saved is an error: an I/O failure, a path the set refuses, or a save that reports nothing written. One failure among several stops the apply and names the file and where the others went | `a_backup_that_fails_stops_it`, `one_backup_failing_among_several_stops_it_and_is_not_called_backed_up` |
| `WS_BACKED_UP=1` only after every backup | Set in one place (`bootstrap`), only on `Decision::Apply { backed_up: true }`, which only a fully successful `back_up` returns. Not set when nothing was at risk (the hook then looks for itself), nor past a failed backup under the override | `it_asks_and_does_what_it_is_told`, `without_a_prompt_the_hook_backs_up`, `a_status_that_fails_stops_unless_overridden`, the second half of `one_backup_failing_among_several…` |
| Fail closed | No model, no apply: mise's status failing or not the document ws reads (6 shapes), an unreadable file, mise missing, a binary older than the pin, a panic inside the check | `a_status_that_fails_stops_unless_overridden`, `a_status_ws_cannot_read_stops_it`, `an_unreadable_file_is_a_check_that_couldnt_run`, `mise_missing_is_a_check_that_couldnt_run`, `an_older_binary_stops_unless_overridden`, `an_unexpected_failure_inside_the_check_stops_it` |
| `WS_NO_BACKUP=1` | Past a check that cannot run and past a backup that fails, with a warning each time, and without `WS_BACKED_UP`. It is not consent: a local edit still asks, a wrong config root still refuses, a re-check that cannot run still stops | `a_status_that_fails_stops_unless_overridden`, `the_override_never_answers_the_question`, `a_wrong_config_root_always_refuses`, `a_recheck_that_cant_run_stops_it` |
| Against the Python, where nobody can be asked | 16 scenarios built twice and run through each: exit status, standard output, standard error, the state directory, and what mise was asked, all equal | `apply_matches_the_python_where_nobody_can_be_asked` |

The Python's twenty `test_apply.py` tests have twenty counterparts of the same names in
`crates/ws/tests/apply.rs` (54 tests in all); two changed with design 5.4 and are marked
there. The Python suite passes both ways (145 tests; 4 skipped without PowerShell, a fifth
through the binary as before). Through the binary that includes `test_mise.py::RealMise`:
real mise 2026.12.0, a real template, `ws apply` answered at a pty.

Against real mise, by hand in a scratch home (not a test): four templates whose variable
changed after a local edit, one with no final newline, one with CRLF line ends, one of twelve
lines edited in two places, one never deployed over an existing file. `mise dot diff` printed
a two-line preamble before each patch and `\ No newline at end of file` where it applied;
every patch applied exactly, and the four files were shown and refused with exit 1.

**Deliberate differences from the Python:**

- Arguments that change what mise applies, and bare words, are refused (the list is under
  "Owner's review" below). The Python does the same now.
- A live path of the wrong kind stops the apply and the hook (review finding 2).
- Control characters in the diff shown are in caret notation.

- A first check that cannot run stops the apply (exit 1) instead of warning and applying
  (design 5.4). `WS_NO_BACKUP=1` restores the old outcome for one run.
- A backup that fails says how to go past it (`WS_NO_BACKUP=1`), and the override does so.
- Ctrl-C at the prompt ends the program by the signal (the shell sees 130) instead of
  printing "nothing applied" and exiting 1. Nothing is applied either way. Catching the
  signal would need unsafe code or a new dependency for a message.
- The help text is wrapped at 80 columns, not to the terminal's width.
- `mise` missing when the apply itself is to run is exit 127 with a message, as for the
  other commands mise implements; the Python raised an error.
- Where two alignments of a diff are equally short, the lines shown can differ from
  difflib's (which is not a shortest-script differ); on the corpus at least nine in ten are
  the same text, and every one applies back to the same bytes.

**Not verified, or known and left as it was:**

- Windows: the tests run in CI there (see the PR's checks); nothing was run on a Windows
  host by hand. The pty test and the comparison with the Python are Unix-only.
- **The race that remains** (accepted by the owner; no lock, watcher or transaction is to be
  built for it in this phase). The last look at any file is the third check, after the
  backup is written. From then until mise writes each file nothing looks again: mise starts,
  runs its pre-dotfiles hook (silent, because it was told a backup exists) and reaches the
  file. That time was not measured. A file saved in that window is overwritten: with its
  earlier bytes in the backup if it was already at risk, with no copy if it was not.
  When nothing was at risk and `ws` backed nothing up, the hook is not silenced and takes its
  own look as mise applies, which leaves the shorter window between the hook and the write.
- **A render nobody can see.** Where mise shows no diff ws can apply, the comparison across
  the checks uses what can be seen: mise's output and the template file's bytes. A variable
  that changes under such a template while the prompt waits is not detected; the question
  says a yes covers whatever mise writes there, and the live file is backed up first.
- The config root compared with the home is the first entry's, as in the Python. A status
  whose later entries come from another root is not refused; those entries are still
  modelled and judged like any other.
- Two entries that name one live path are one line in the comparison of what was shown with
  what is found after the answer; each is still backed up.
- A caller's own `WS_BACKED_UP=1` in the environment of `ws apply` is passed on to mise as
  it came, as in the Python. `ws apply` does not act on it itself.

**Independent review, and what it changed.** A reviewer with no part in writing this was
given the branch and asked to break the properties above, with real mise in scratch homes.
It found three defects by running them, all three carried over from the Python:

1. *A template mise shows no text diff for was read as "the mode alone".* For a live file
   that is not valid UTF-8, mise 2026.12.0 prints `content differs` / `binary content
   differs`, no hunk, and exits 0. "No hunk" was taken to mean the content is the live
   file's, so the file was never shown, asked about or backed up by `ws`; beside another
   file that was asked about, `WS_BACKED_UP=1` then silenced the hook too and the edit was
   lost without a copy. Fixed: a diff with no hunk means "the mode alone" only when mise
   says `permissions differ` and nothing else; any other wording, or none, leaves the file
   at risk, shown as "no diff to show". The same fix is made in the Python
   (`dotfiles.render`), which is what `wsa` runs today. Tests:
   `a_template_mise_shows_no_text_diff_for_still_asks` (five wordings, in both suites),
   `every_file_at_risk_is_backed_up_before_mise_is_told_so`,
   `a_diff_with_no_hunk_is_the_mode_alone_only_when_mise_says_so`,
   `a_real_diff_with_a_mode_line_after_the_hunk_is_rendered`; the mode-only fixtures now use
   mise's real words.
2. *A directory where the repo has a file, or a file where it has a directory (or one of
   its parents), was "missing", so never at risk.* mise refuses such a thing unless forced;
   with `--force-dotfiles` it replaces it whole. Fixed in the model, so for `ws apply` and
   for the hook alike: it is a model that cannot be built, and the apply stops
   (`something_of_the_wrong_kind_in_the_way_stops_it`, three shapes, both commands). Not
   fixed in the Python: its hook fails open by design until stage 8.
3. *`ws apply -C <dir>` (or `--cd`, `-E`, `--env`) made mise apply another config than the
   one checked.* mise takes those after a subcommand. Now refused, exit 1
   (`an_argument_that_changes_the_config_mise_applies_is_refused`). This is a change to
   "every argument passes through": those four, before a `--`, no longer do.

Also from the review: control characters in a shown diff are written in caret notation
(`^[`, `^M`), so a file's content cannot move the cursor or erase the lines a person is
asked to judge; and the files are read once more after the backup (above). Left as they
are, with the reason in the list above: the first-entry config root, and two entries naming
one live path. The fixes for 1 to 3 were written before their tests; the review's own runs
are the evidence that the tests' scenarios failed before.

**Owner's review before merge: four points, and what was done.**

1. *The look after the backup read only the files just copied.* A managed file that was safe
   and became at risk while the copies were written had no copy, and `WS_BACKED_UP=1` then
   silenced the hook. Now the whole check runs a third time after the backup and is compared
   with the second: `a_file_put_at_risk_while_the_backup_is_written_stops_it` (a second,
   in-sync file edited at that moment), `a_save_while_the_backup_is_written_stops_it`. mise's
   status and each render are asked three times (`the_recheck_goes_through_mises_render`).
2. *Two unknown renders compared equal.* Each is now compared by what can be seen of it, and
   the question states the scope of a yes:
   `a_yes_about_a_render_nobody_can_see_says_so_and_still_notices_what_it_can` (unchanged
   applies; the template file changed stops; mise's reason changed stops). The Python prints
   the same scope line; its comparison is unchanged.
3. *Backports to the Python, which `wsa` and the hook run today.* A live path of the wrong
   kind: `ws apply` refuses (exit 1, not "couldn't check, so apply") and the pre-dotfiles
   hook stops the apply (exit 3; `WS_BACKED_UP=1` is the existing way past):
   `test_something_of_the_wrong_kind_in_the_way_refuses` (three shapes, with
   `--force-dotfiles`), `test_something_of_the_wrong_kind_in_the_way_stops_the_apply`. The
   argument rules: the same function in both, `test_arguments_that_change_what_mise_applies_
   are_refused`, and `arguments_are_refused_and_passed_on_alike` compares the two word for
   word on 26 argument lists. By hand against real mise: both implementations refuse a
   directory in a file's place under `--force-dotfiles`, and its content is still there.
4. *The argument rules against the pinned mise.* Read from `mise bootstrap --help`
   (2026.12.0) and tried with `--dry-run` in a scratch home:
   - mise has no abbreviated long options (`--en`, `--forc` are errors);
   - `-C dir`, `-Cdir`, `-C=dir`, `--cd dir`, `--cd=dir`, `-E x`, `-Ex`, `--env=x` are all
     taken after the subcommand, and short options share a dash (`-nC dir`, `-nE x`);
   - **a bare word is a subcommand**: `wsa status` ran `mise bootstrap status`, and
     `unapply`, `remote`, `pull` are reachable the same way;
   - after `--` mise accepts nothing.

   Refused: `-C`/`--cd`, `-E`/`--env` (in any of those spellings), `--from`, `--from-dir`,
   `--config-dir`, `--adopt`, `--replace-history`, `--take-remote-all` (another repository or
   config), `--update` (fast-forwards the checkout, then applies the new commit),
   `--prompt-vars` (asks for template variables at apply time), and any bare word that is
   not the value of `--only`, `--skip`, `-j` or `--jobs`. Everything else passes as given,
   including options this list does not know. No option of `mise bootstrap` turns hooks off;
   `--dry-run` prints them instead of running them and applies nothing. `--self-update` is
   passed on: it changes mise, not the config.

Deviations from the plan, stage 5:

- No `similar` dependency: the display diff is about 120 lines in `diffs.rs`, a longest
  common subsequence with the common start and end set aside.
- No `ui.rs` yet. The one prompt lives in `apply.rs`; `pager` and `editor_argv` have no
  caller before stage 6 and arrive with it.
- The Python's two changed tests are not skipped under `WS_BIN`: `test_apply.py` calls the
  Python in process and never reaches the binary, so they still test the Python as it is.
- The test helpers for a scratch host moved from `tests/baseline.rs` to
  `tests/support/host.rs`, shared by both files.

For stage 8, when `wsa` first reaches this code: the README's recovery section must name
`WS_NO_BACKUP=1`, and `CLAUDE.md`'s line that a check which cannot run "warns and applies"
changes with it.

## Stage 6: `reconcile` (release 0.1.5)

Entry: stage 5's release verified. `ws-v0.1.4` is published, immutable, built from `45c360f`,
and `gh attestation verify` passes for both assets. The pin job rewrote draft PR #175 to
0.1.4. On it: `pinned-binary-linux` (AlmaLinux 8 and 9) and `pinned-binary-windows` pass, the
full-toolbelt `linux` and `windows` jobs pass, and `production-pin` fails by design.

What is native now: `reconcile`, whole: the listing, `--json`, `--record`, `--apply`,
`--merge`, `--yes`, `--backups`, and the fzf picker. No command is split by argument. The
binary names it in `WS_NATIVE`, so the Python hands it back and an older binary that does
not name it is still served by the Python's own. What the Python still owns, exactly:
`actions`, `backup`, `bench`, `complete`, `debug`, `health`, `help`, `open`, `resume`, `runs`,
`services`, the palette and `_preview` (`the_forward_list_is_exactly_this`). The picker's
previews are shown by `ws _preview`, which is forwarded.

Reused, not rewritten: the store, the model, `apply_unified` and `render`, the display diff,
`merge3`, and backup sets. New: `dotfiles/reconcile.rs` (plans, execution, the command line),
`dotfiles/session.rs` (the picker), `ui.rs` (fzf, prompts, the editor; `ws apply`'s prompt
moved there).

**Verified** (Linux, WSL host):

| Priority | How it is held | Where |
|---|---|---|
| CLI, flags, listing, JSON, exit codes | 10 scenarios, each through both implementations: `--list`, `--json`, no flags without a terminal, `--backups`, and `--record`/`--apply`/`--merge` with and without `--yes`, plus mixed and multi-path forms and 9 command-line error shapes. Exit status, both streams, the store, every file under the home and the checkout, and what mise was asked are equal | `listing_and_json_match_the_python`, `each_action_matches_the_python`, `command_line_errors_match_the_python`, `backups_are_listed_alike_after_an_action` |
| The picker | The Python suite's pty tests against the binary with the real fzf: record from the list with alt-r, the preview's text, into and out of the action menu with Esc. A cancelled picker changes nothing and is given only ids and a preview command | `test_fzf.py` (through `WS_BIN`), `cancelled_picker_changes_nothing` |
| Real mise | `test_mise.py::RealMise` against the binary: mise 2026.12.0, a copy file, a template and a directory entry; listing, a template record refused, one file of a directory recorded, a template applied by mise | Python suite with `WS_BIN` |
| record, apply, merge | Each by name from the Python's tests | `directory_entry_is_per_file`, `apply_one_file_in_a_directory`, `removed_from_repo_and_deleted_locally`, `merge_both_sides`, `template_merge_keeps_the_template`, `template_rendered_from_mises_diff` |
| Live files and repo sources protected | Every file a plan writes or deletes, on either side, is copied into a backup set first, the bytes just checked. A record's overwritten source and a merge's two sides are in the set. If a copy cannot be saved, nothing is written on either side | `the_backup_is_what_was_checked`, `directory_entry_is_per_file` (the repo copy), `merge_both_sides` (both), `a_backup_that_fails_writes_nothing` (trees compared before and after) |
| Revalidation before executing | Every file the item was read from, by content and mode: rewritten, deleted, re-moded, created. Added to what the Python checked: a template's render is asked of mise again (so a variable counts), and a merge's baseline is read again | `a_file_changed_between_planning_and_execution`, `every_file_a_plan_reads_is_checked` (5 changes), `a_file_created_while_the_prompt_waits`, `a_template_changed_before_mise_applies_it`, `a_template_whose_render_changed_before_mise_applies_it`, `an_edit_during_the_confirmation_is_caught`, `the_baseline_changing_before_a_merge_stops_it` |
| No baseline, binary, unknown renders, conflicts | No baseline: nothing recommended, merge refused. Binary on a side: merge not offered. A render mise cannot show: `can't render`, with mise's reason, merge refused. A conflict: never written without a terminal, even with `--yes`; with one, only what the person saved in the editor, and only once no marker is left | `file_entry_classes_and_the_listing`, `without_a_baseline_a_merge_is_refused_and_binary_content_is_never_merged`, `unrenderable_template_is_said_not_guessed`, `merge_conflict_never_writes_markers_unattended`, `a_conflict_is_written_only_as_a_person_resolved_it` |
| Never a render over a `.tera` | `plan` refuses the record, `execute` refuses any plan that writes a template's source, and three template states times three actions leave the `.tera` byte for byte | `never_copies_a_render_over_a_tera`, `template_merge_keeps_the_template` |
| Directory entries and excludes | One file at a time, by ws; never `mise dot add`; never a file only the live directory has; excluded names and directories left alone | `never_dot_adds_a_directory_or_anything_else`, `never_imports_a_file_only_the_live_directory_has`, `directory_entry_is_per_file` |
| Cancelling, no terminal | No, an empty line and the end of input change nothing; without a terminal and without `--yes` nothing changes; with neither flags nor a terminal it only lists | `no_and_no_terminal_change_nothing`, `cancelled_picker_changes_nothing` |
| Backups listed, restore commands | The listing equals the Python's; a printed restore command, run, puts the content and the mode back; an older set without modes lists without a `chmod` | `backups_are_listed_alike_after_an_action`, `store_and_backups_are_private`, `a_readable_store_is_tightened` |
| A model that cannot be built | Nothing is listed and nothing changes; an older binary refuses | `a_model_that_cannot_be_built_changes_nothing`, `an_older_binary_refuses` |

`crates/ws/tests/reconcile.rs` has 51 tests. The Python suite passes both ways (149 tests; 4
skipped without PowerShell, a fifth through the binary as before).

Also in this stage, the follow-up from stage 5's approval: `ws apply` refuses `--self-update`
(both implementations, same tests as the other refused options).

**Deliberate differences from the Python:**

- Before a template is applied or merged, mise is asked for its render once more and the
  plan is refused if it moved. The Python checked the template file but not its variables.
- Before a merge, the baseline is read from disk again.
- A backup that cannot be saved prints one line and writes nothing; the Python ended with a
  traceback (also having written nothing).
- A write that fails after another succeeded names the file that failed and the files
  already written, and prints the restore commands.
- One path argument names one file: the path meaning first, a baseline key or target only
  when no path matches. The Python acted on every match.
- A live path or a source that is a symbolic link is never replaced by a file: the plan is
  refused. The Python renamed a file over the link.
- A template entry whose source is a directory is a model that cannot be built.
- A model that cannot be built (a status ws cannot read, an unreadable file, a live path of
  the wrong kind) stops reconcile with the reason. The Python listed what it could.
- Control characters in a shown diff are in caret notation, as in `ws apply`.
- On Windows an editor command is split on spaces with quotes grouping; the Python kept the
  quote characters in the word.

**Not verified, or known and left as it was:**

- Windows: the tests run in CI there; the picker, the pty tests, the editor tests and the
  comparison with the Python are Unix-only. Nothing was run on a Windows host by hand.
- **The race that remains.** The last look is the second check, made after the backups are
  written and immediately before the first write. From there nothing looks again: for ws's
  own writes that is the writes themselves; for an entry mise applies it is mise's start-up
  and its own work. Neither was measured. A file saved in that window is overwritten, with
  the bytes of the last check in the backup. No lock or transaction is attempted.
- ws's own apply of one file in a directory entry gives the live file the source's mode
  (0750 becomes 0644 when the source is 0644), as `copy` does and as the Python did; the
  plan does not say so.
- A path that begins with `-` and contains a space, or looks like a negative number, is
  refused as a usage error (exit 2) where argparse took it as a path.
- Whether mise 2026.12.0 keeps its own recoverable copy when it applies a line or block
  edit was not looked into: ws takes its own backup first instead (below).
- `ws _preview` is forwarded to the Python for each preview fzf shows (about 140 ms each on
  this host, as measured for forwarding in stage 1).

**Independent review, and what it changed.** A reviewer with no part in writing this was
given the branch and asked to break every action that writes under the home or the
checkout, running the binary in scratch homes. No critical defect; four important ones,
three of them carried over from the Python:

1. *`--record` on a directory deleted repo sources that were never deployed here* (the
   listing offered only apply for them; the command line did not consult that). A record
   now deletes a source only for a file deleted here since the last deploy. Also in the
   Python. `record_never_deletes_a_source_that_was_never_deployed` (both suites).
2. *A save made while mise re-rendered a template was overwritten with only older bytes
   kept.* New with this port's extra render check: the files were read before it. They are
   now read last, after the render and the index. `a_save_while_mise_renders_is_caught`
   (a mise that saves over the live file during its second run).
3. *A merge was written from whatever a failed editor left behind*, with `--yes` skipping
   the last question. An editor that ends in failure now aborts the merge. Also in the
   Python. `an_editor_that_fails_aborts_the_merge` (both suites).
4. *In a CRLF file a separator left behind passed the marker check.* A marker followed by a
   carriage return is a marker. Also in the Python.
   `a_half_resolved_conflict_in_a_crlf_file_is_not_written`.

And smaller ones, fixed: a baseline key with `..` or an empty name no longer names a file
(`a_baseline_key_never_leads_outside_its_entry`, both suites), and `execute` refuses any
write outside the entry and any repo-side write for a template entry
(`execute_refuses_to_write_a_templates_source_or_outside_the_entry`); one path, one file
(`one_path_names_one_file`); links are not replaced (`a_live_symlink_is_never_replaced_by_
a_file`); a partial failure names what was written (`a_second_write_that_fails_says_what_
was_already_written`); a baseline that could not be saved is said; the Windows restore
command uses single quotes, where PowerShell expands nothing; the merge-resolution scratch
directory no longer shares a name pattern with `merge3`'s. Left as they were, listed above:
the mode a directory file gets, the two argparse shapes, the picker's line/block edits.
These fixes were written before their tests; the review's own runs are the evidence the
scenarios failed before.

**Owner's review before merge: three points, and what was done.**

1. *The plan was checked before the backups and not after.* `execute` now runs the whole
   stale-plan check a second time once every backup is written and before anything is
   modified or deleted: the files by content and mode, mise's render, the baseline, and for
   an entry mise applies, mise's status. A change in that time writes nothing, and the
   copies already taken are reported. `a_live_file_saved_while_the_backup_is_written_stops_
   it`, `a_repo_source_saved_while_the_backup_is_written_stops_it` (record and apply).
2. *What mise is asked to apply had less protection than ws's own writes.*
   - `mise dot apply -- <target>` applies whatever the config says the target is at that
     moment. Both checks now ask mise's status again and require the target to be exactly
     one entry, of the same kind, from the same source as the plan's; a status that cannot
     be read is a refusal. `an_entry_mise_would_now_apply_differently_is_not_applied`
     (another source, another kind, no longer declared, a failing status).
   - A live path that is a symbolic link is refused for these too, with the same message:
     `mise_is_never_asked_to_replace_a_link`.
   - The other guards already held: the source's content and mode are fingerprinted (so a
     source replaced by a directory is a change), and a live path of the wrong kind is a
     model that cannot be built.
3. *The picker's line and block edits ran mise with no backup.* Before `mise dot apply --
   <path>` the file as it is goes into a `reconcile-edit` backup set; if it cannot be saved
   or read, mise is not run. The edit must also still be listed by mise as it was shown.
   The restore command is printed afterwards. `a_line_edit_from_the_picker_is_backed_up_
   before_mise_changes_the_file`, `a_line_edit_whose_backup_fails_is_not_applied`,
   `a_line_edit_that_is_no_longer_what_was_shown_is_not_applied`. These are the first tests
   that drive the Rust picker's own id handling (a stand-in fzf that returns an id).

The comparison with the Python now compares what mise was asked to *do*; how often it was
asked to look (`dot status`, `dot diff`) differs by design.

Deviations from the plan, stage 6: none in what was built. `reconcile::execute` takes the
plan, the store and the home; `Plan` carries the item, whose fingerprints are the plan's.

## Stage 7.1: `check-repo`, the gate, and the pointer (release 0.1.6)

Entry: stage 6's release verified. `ws-v0.1.5` is published, immutable, built from `e3fbee7`,
and `gh attestation verify` passes for both assets. The pin job rewrote draft PR #175 to
0.1.5. On it: `pinned-binary-linux` (AlmaLinux 8 and 9) and `pinned-binary-windows` pass,
the full-toolbelt `linux` and `windows` jobs pass, and `production-pin` fails by design.

No feature of the dotfile core changes in this stage. What it adds: the compatibility gate
(`ws check-repo`), the pointer (`ws activate`), and the safety items carried from earlier
stages. Nothing in the tree runs `ws activate` yet, and no hook or wrapper uses the binary:
production activation is off.

### `ws check-repo <dir>`: seven contracts

The question is "can this binary operate that tree", not "does it parse". Each contract
reads what the binary relies on, follows it where it leads, and names the file.

| Contract | What is read | Fails when |
|---|---|---|
| tool entry | `[tools]` in `config.toml`, as TOML and as the line the scripts read | the entry is not a table; has no plain MAJOR.MINOR.PATCH version (no sign, leading zero or suffix); is below the floor (0.1.0); has another `version_prefix`; lacks either platform's exact asset pattern; has any other key (`os`, `bin`, `lazy`, `min_version`…); is not on the one line `scripts/ws-pin.sh` writes; or there is no entry and something in the tree runs the binary |
| subcommands in use | every `ws` command in `tasks/*`, in each config's task `run`/`run_windows` and bootstrap hooks, in the action catalogue's `ws = [...]`, in the shell files' aliases and one-line wrappers, and anywhere a shell file runs the binary by a path | the subcommand is neither native nor forwarded by this binary; `reconcile` is given an option or a stray word it would refuse; `baseline` an action it lacks or an extra argument; `apply` an argument it would refuse (its own `refused_argument`); `activate` an argument; or a task runs the binary with no subcommand |
| forwarding target | `scripts/ws/ws.py`, `wslib/cli.py`, `wslib/core.py` (comment lines set aside) | one is missing or empty; the tree's Python lacks a command this binary forwards (its `SUBCOMMANDS`, parsed), or `_preview`; or it does not hand native commands back |
| hook wiring | `[bootstrap.hooks]` of `config.linux.toml` and `config.windows.toml` (and of `config.toml`, which loads on both), each read as its OS runs it | `pre-dotfiles` or `post-dotfiles` is not declared; the post hook does not lead, through the tasks it runs, to a `ws baseline record` that is certain to be reached; the pre hook line is not one of the forms this binary knows, or its task is not that form's task exactly (below); a config has a table, a setting or an environment variable this binary does not know to leave the hooks alone |
| update entry | `tasks/update`, `[tasks.update-windows]` | either is missing, runs nothing, or (the script) is not executable |
| dotfile entries | `[dotfiles]` of all three configs | a whole-file entry is not `copy` or `template`, has no source, has an `exclude` that is not a list of strings, or is both a whole-file entry and an edit (line and block edits are mise's own and are otherwise passed over); or any entry, of any kind and in the per-host config too, writes what mise reads on a host (below) |
| state format | the line `VERSION = N` in the tree's `wslib/baseline.py` and `pub const VERSION: i64 = N;` in `crates/ws/src/dotfiles/store.rs` | it is not the version this binary writes, is stated more than once, is not stated, or neither file is in the tree |

A config that cannot be read at all is its own finding. Exit 0 with none, 1 with any, 2 for
misuse; `--json` lists `{contract, path, message}`.

**How command text is read** (`crates/ws/src/shell.rs`). Not by looking for words. A small
reader cuts the text into simple commands, knowing quoting, comments (whole-line and
trailing), line continuations, here-documents, separators, `$( )` and backticks, and block
structure (`{ }`, `if`/`then`/`fi`, `do`/`done`, `case`, function bodies), with enough of
cmd, PowerShell and Nushell that their one-line forms read the same way. The command of a
simple command is found after any `NAME=value`, `exec`, `command`, `env`, `sudo`,
`timeout N`, `mise exec --`. It is allowed to miss a command and never to invent one: what
it cannot read is not found, and the contract that needed it fails.

A `ws` command is then one of two forms: the binary as the command itself by a literal name
or path (`"$HOME/.local/bin/ws" baseline record`, `ws.cmd …`), or the Python script as the
first argument of an interpreter (`"$py" ".../ws.py" baseline snapshot`). So `grep ws.py`,
`cp …/ws.py`, `python -m py_compile …/ws.py`, `mise which ws`, `ws="…/ws"`, an `echo` of a
command, a `case` arm named `ws)`, and prose in a here-document are not commands; and
`if ! env X=1 "…/ws" frobnicate`, `x="$(command ws frobnicate)"`, `sh -c 'ws frobnicate'`
are. In a shell file the bare word `ws` is that file's own function, so only an alias or a
one-line wrapper with written arguments is held to the command list there, and the binary
only where it is named by a path.

**The pre-apply hook is compared, not judged.** It is the one place where a mistake costs
a person their file, and shell text cannot be judged in general: two attempts at recognising
"shapes that pass a failure on" were each shown by the reviewer to accept scripts that
swallow it (14 in the first, 36 in the second). So the binary carries the forms it knows
(`PRE_FORMS` in `checkrepo.rs`), and the hook line and its task are compared with them.
For a task that is a script, the whole file is compared, byte for byte: the interpreter
line, every directive, every comment, every blank line. That is the third rule this gate
has had for a script and the only one a reviewer has not broken: comparing commands missed
the interpreter line and `#MISE` directives; comparing those too missed `# MISE`, which
mise also reads. What mise takes from a script is not ours to list, so nothing in it is
left to judgement. (Carriage returns are set aside only on Windows, where git may add them
and the script is not run.) The script must be executable, and no config may have a
`[tasks.<name>]` table for it, with a `run` or without: mise lays such a table's `env`,
`sources` and `shell` over the script. For a task declared in a config (the
Windows form), its `run_windows` exactly, `run = "true"`, and no key beside `description`
and `hide`. Anything else fails, as does a task defined both ways, or a script that is not
executable. The forms:

- today's, through the Python: `mise run --skip-tools dotfiles-snapshot` with the body of
  `tasks/dotfiles-snapshot` as it is, and on Windows `mise run --skip-tools
  dotfiles-snapshot-win` with its `run_windows` as it is;
- stage 8's, on Linux: the same hook line, with the task wrapper in
  `crates/ws/tests/fixtures/hooks/dotfiles-snapshot` (below).

The pointer is never the hook. An earlier draft of this stage offered the binary run through
`~/.local/bin/ws` as the native form; the owner rejected it, rightly: a bootstrap must
resolve the pinned binary whether or not an activation has happened, and must not be decided
by an older release the pointer still names. Those forms are gone, and a tree that uses one
fails the gate.

The cost is deliberate: a change to the pre-apply hook or its task takes two steps, a
release of this program that knows the new form and then the tree. That is the design's own
rule for a change that needs new program behaviour (section 7).

**What surrounds the hooks** is part of the contract too, because mise reads more than the
three configs this program reads, and what a config can say about tasks and their
environment is open-ended. So these are lists of what is allowed, not of what is refused:

- config files: the three, and the two per-host ones, `config.local.toml` and
  `miserc.toml` (which may hold only `env` and `auto_env`). A `conf.d/*.toml`,
  `mise.toml`, `mise.<x>.toml`, `.mise*.toml` or `config.<other>.toml` in the tree is
  refused;
- top-level tables: `min_version`, `settings`, `vars`, `tools`, `env`, `dotfiles`, `tasks`,
  `bootstrap` (so `[hooks]`, `[task_config]`, `[alias]` and whatever a later mise adds are
  refused); the per-host config may not have `tasks` or `bootstrap`;
- `[settings]`: `locked`;
- `[env]`: one plain table (never `[[env]]`) holding only `JCODE_NO_AUTO_UPDATE`,
  `JCODE_NO_TELEMETRY`, `GRAFT_NO_STATUSLINE`, `DO_NOT_TRACK`, each a plain value.

These are exactly what the tree has today. The cost is the two-step rule again, and wider
than before: **a new environment variable, mise setting or top-level table in a config
needs a ws release that allows it first.** That is a real constraint on ordinary config
edits and is the owner's to accept or relax (see the readiness assessment).

The post-apply hook is read, not compared: it must lead, through the tasks it runs, to a
`ws baseline record` at the top level of the text, not behind `||` or `&&`, with no
unconditional `exit`, `exec` or `return` before it and no `trap`. That is reading, not
proof, and it is enough there: a record that does not happen costs a baseline recorded
late, never a file.

**The stage 8 task wrapper** (the plan's architecture, kept). The pre-apply task finds the
binary this checkout pins through mise every time (`mise where`), installs it if it is not
there (`mise install` of that one tool), and runs `ws baseline snapshot` from that
directory. Anything but success is exit 3: the binary missing, not installable, not
startable, killed, or exiting with any other status. It names bash by its path
(`#!/bin/bash`), not through PATH, where a tool's own `bash` would be found first. The post-apply wrapper finds it the
same way and never fails. Both are files in the tree now (`tests/fixtures/hooks/`), held
the forms the binary knows because the binary embeds those very files
(`the_hook_forms_are_files_compared_whole`), so stage 8 copies them into `tasks/` byte for
byte, with no release of its own for Linux.

Under the real, pinned mise 2026.12.0 (`crates/ws/tests/native_hook.rs`; CI installs mise
for it and fails rather than skips without it): a real `mise bootstrap --only dotfiles` in a
scratch home that pins `ws` with a lock entry and declares the hooks.

| Case | Outcome |
|---|---|
| the pinned binary exits 0 | the apply happens; both hooks ran the pinned binary, in order |
| it exits 3, 1 or 2; it is killed; it is terminated | the bootstrap fails, the file is not overwritten, the post hook does not run |
| the binary is missing from its install directory; it is there and not executable | the same |
| the pinned release is not installed and cannot be installed | the same |
| `~/.local/bin/ws` names an older ws that would say "go ahead", the pinned one says stop | stops: the pointer was never run |
| no pointer at all | the pinned binary runs all the same |
| this build standing as the pinned release, a local edit with no baseline | backed up, applied, baseline recorded |
| the same with the backup directory unwritable | `PRE-APPLY BACKUP FAILED`, the bootstrap fails, the edit is intact |

| a second bootstrap after a successful one | the snapshot runs again, and a failure then stops it |

The test can fail: with `|| exit 3` changed to `|| true` in the wrapper, the bootstrap goes
ahead and the test says so.

And the other way round, `what_the_gate_refuses_really_does_defeat_the_hook`: eleven changes
that leave the wrapper's commands untouched, each of which lets the real mise overwrite the
file though the pinned ws says stop (an interpreter line `#!/bin/true`; `#MISE sources=`,
which makes mise skip the task as up to date; the same written `# MISE`; a
`[tasks.dotfiles-snapshot]` table with no `run`, whose keys mise lays over the script;
`task.skip` in `[settings]`; the same in a `conf.d` file; `[env] _.path` putting another
`mise` first; `[env] BASH_ENV`, a file bash runs before the script; the same under
`[[env]]`; a `[dotfiles]` entry that copies a config with `task.skip` into
`~/.config/mise/conf.d`; one that copies another script over the pre-apply task). Each is
a tree the gate refuses. If a later mise stops being defeated by one, that test says so.

By hand, once, from a cold start with the real release: a scratch home pinning `ws` 0.1.5
with its real lock entry and nothing installed. `mise bootstrap --only dotfiles` ran the
wrapper, which installed 0.1.5 through mise under `locked = true` (0.8 s), ran its real
snapshot (the local edit was backed up), the apply went ahead, and the post hook recorded
the baseline.

**Windows had no stage 8 form at 0.1.6** (it has one in 0.1.7: see the last section). Its hook is a cmd one-liner today, and the wrapper has
to find the pinned binary through mise, fail closed, and cope with a profile path outside
ASCII. That wants a short PowerShell task rather than cmd, and it has not been written or
tried on a Windows host. The owner has approved a compatibility release before stage 8 for
it; until then the Windows hooks stay as they are (through the Python), which the gate
accepts.

**Both forms of the repository.** A tree in today's form (nothing pinned, everything through
the Python) passes; so does one in the form it is heading for (pinned; the Linux hook tasks
the stage 8 wrappers; a shell wrapper calling the binary by path).

**One pin parser.** `version::pinned` now reads `config.toml` as TOML, as mise does, so the
guards (`baseline`, `apply`, `reconcile`, `check-repo`, `activate`) see a pin however it is
spelt; `check-repo` separately holds the tree to the one line the install-check scripts
read as text. Before this, a pin written in another valid spelling disarmed the guards.

**Older binaries, newer checkouts.** A released binary older than the tree's pin refuses
before reading anything and names the recovery command (`mise -C ~ run update`). A binary
newer than the pin, or a development build, runs the check.

**The gate in CI.** The install check that already runs on every PR (`scripts/ws-install-
check.sh` and `.ps1`, jobs `pinned-binary-*`) installs the binary a tree pins and runs its
`check-repo` on that tree. Until now that was a placeholder that accepted everything. From
the release of 0.1.6 it is these contracts. **Exercised** on the pin PR for 0.1.6 (#175 at
`e120b43`, 2026-12-05): `ws check-repo: ws 0.1.6 can operate /root/.config/mise` on
AlmaLinux 8 and 9, and the Windows cold-install check (which fails when `check-repo` does)
passed, with the full-toolbelt `linux` and `windows` jobs installing 0.1.6 on the same PR.

Tests: `crates/ws/tests/checkrepo.rs` (13) and the unit tests of the reader and the gate
(17). `a_tree_in_todays_form_passes`, `a_tree_in_the_native_form_passes`,
`each_broken_contract_is_named` (140 trees, each broken in one way; each must report exactly
that contract, at that path, in those words; among them the stage 8 wrapper one step away
from its form, the pointer used as the hook on each OS, an interpreter line, a directive
(in either spelling) or one word of a comment changed, a table laid over the script from
each config, a key added to the Windows task, and each table, setting and environment
variable around the hooks that is not on its list), `what_is_not_a_call_is_not_checked`,
`the_real_checkout_passes`, `the_real_checkout_with_a_pin_passes` (the tree the pin PR
proposes, and the same tree with a wrong pin failing),
`a_call_is_found_in_either_form_wherever_it_is_the_command` (16 positions),
`what_only_mentions_ws_is_not_a_call` (13 mentions),
`a_shell_files_own_ws_calls_are_found_wherever_they_are_written`,
`a_record_call_counts_only_where_the_text_reaches_it`, `redirections_are_not_arguments`,
and the reader's own (`what_looks_like_a_here_document_or_ends_one_early_is_read_right`,
`a_quote_left_open_carries_on_to_the_next_line`, `depth_follows_blocks`).

What the gate does not read, by decision: the bodies of the forwarded commands' own Python
modules (the Python suite's job); completions and scripts outside `tasks/`; and a `ws`
command reached only through a variable or built at run time, which cannot be read and is
therefore refused where a contract needs it and unseen where none does.

Found while writing it: this host's live checkout, which is several stages behind `main`,
fails the forwarding-target contract against a current binary ("does not hand native
commands back"). That is the contract working: a binary must not be put in front of a
checkout that old.

### `ws activate`: the pointer

| Property | How it is held | Test |
|---|---|---|
| Only the pinned release | A development build, a checkout that pins nothing, and a version that is not exactly the pin's text (older, newer, `+0.2.0`, `00.2.0`, `0.2.0-rc1`) are refused; the refusal names `mise -C ~ run update` | `activate_refuses_when_not_the_pin`, `only_the_pinned_release_is_activated` |
| Atomic | The new link is made under a temporary name and renamed over the old one; eight activations at once all succeed and leave one whole link and nothing beside it | `activate_is_atomic_and_idempotent` |
| One at a time, on both OSes | The whole of an activation, the link and the files alike, holds one lock beside the record. Two different binaries activated together cannot leave a pointer the record does not name: 40 rounds of two processes at once (Linux and Windows CI), 60 rounds of two threads on the file form (every platform), and either can be activated afterwards | `two_binaries_activated_at_once_never_leave_a_pointer_nobody_owns`, `two_file_activations_at_once_leave_a_pointer_the_record_names` |
| A bounded wait | Another activation holding the lock is waited for (30 s) and then given up on, with nothing changed and a message; shown with a shorter wait through the library on both forms and through the program on both OSes | `an_activation_gives_up_when_another_holds_the_lock_too_long`, `an_activation_gives_up_when_the_lock_is_held_too_long` |
| Neither Windows file over somebody else's | `ws.path` is ours only when the path it holds is one the record names, or is already this binary; `ws.cmd` only when it is byte for byte the launcher. A foreign `ws.cmd`, a foreign `ws.path` (another path, a note, an empty file, two lines), our launcher beside a foreign path file, and a directory in either's place are each refused, with both files exactly as they were and nothing claimed in the record | `neither_file_of_the_pointer_is_written_over_somebody_elses` (8 cases), and on Windows CI through the program |
| An interrupted activation | A first activation that died between its two files (the path file there, the launcher not) is finished by the next; so is a move stopped before or after its rename; a leftover temporary file is cleared | `an_interrupted_activation_is_finished_by_the_next` |
| Leftovers | A temporary link from a killed run is cleared under the lock; a record that cannot be read is said, not taken as empty | `what_a_killed_activation_left_behind_is_cleared_or_said` |
| Idempotent | When the pointer already names this binary nothing is written (the link's time does not move) | same |
| Never over somebody else's file | A regular file, a directory, or a link to anything `ws` did not record putting there is left alone, with the way forward said; nothing is claimed in the record either | `activate_refuses_a_foreign_file` |
| Moves only its own | A link is replaced only when its target is one `ws activate` recorded (`<state>/ws-pointer`); with the record lost, a link that already names this binary is accepted and one that names another is refused | `activate_moves_its_own_pointer_and_only_its_own` |
| Windows form | `ws.path` (one line) and `ws.cmd`, written by rename, the path file first; a `ws.cmd` with other content, or a directory in a file's place, is refused; a path outside ASCII is refused (the launcher would misread it); the launcher clears `WS_EXE`, keeps `!` literal, passes arguments and the exit status, and fails with a message when `ws.path` is gone | `the_file_pointer_is_written_once_and_moves_with_the_version`, `a_launcher_that_is_not_ours_is_left_alone` (every platform); `a_path_the_launcher_would_misread_is_refused`; `activate_writes_the_path_file_and_the_launcher` (Windows CI: the launcher runs the binary, with arguments, with its exit status, and with `ws.path` removed) |

Process death and power loss, stated once for the pointer and unchanged for the store: a
rename is all or nothing, so whenever the process dies the pointer is the old one or the new
one, whole. After a power cut the directory entry may still be the old one, as if the
activation had not happened; it is never a mixture. Nothing promises the newest write
survives a power cut.

### Carried items, settled here

- **Windows backup destinations** (qualification from stage 3). On a filesystem that
  compares names without case, two destinations that differ only in case are one place. A
  second file arriving there is refused unless it is the same file under another spelling
  (asked of the filesystem, never assumed: a directory can be case-sensitive), in which
  case it shares the copy it already has. `two_spellings_of_one_place_never_lose_a_copy`
  (the decision, on every platform), `on_windows_one_file_under_two_spellings_is_one_copy`
  (Windows CI).
- **What a path is, not only what it holds.** A fingerprint now includes whether the path
  is a symbolic link, so a file swapped for a link to the same content, or for a directory,
  between the checks is a change: `a_path_that_becomes_another_kind_of_thing_while_the_
  backup_is_written_stops_it` (four swaps, live and source).
- **The picker's line and block edits** are looked at again after their backup, the file by
  fingerprint and the edit by mise's status, before mise is run:
  `a_line_edit_is_checked_again_after_its_backup`.
- **Crash safety and power loss** (qualification from stage 3): the statement in
  `core/fs.rs` stands as written and is repeated for the pointer above. Each file is
  written whole or not at all when a process dies. The index, the blobs and directory
  entries are not made consistent as a group against power loss; the one ordering kept is
  that a blob is flushed before the index that names it. No test claims more.

All suites: Rust 319 tests across the workspace; Python 149 both ways; 87 checks of the pin
scripts.

**The compatibility workflow no longer skips quietly** (`scripts/ws-pinned.sh`, called by
both `pinned-binary-*` jobs). "Not pinned: nothing to check" is an answer only until the
first production pin. The pin line as `ws-pin.sh` writes it is `pinned`. The tool named in
any config any other way (indented, single-quoted, no spaces, a bare version string, a
`[tools."…"]` table, an extra key first, or in another config file) is an error, not a
skip. No pin at all is an error once production is approved, in the tree or on the branch
being merged into, so removing the pin and the approval in one change is caught too; and a
base commit that cannot be had fails the step instead of counting as "not approved". Before
approval, no pin is `unpinned` and the jobs skip, as today. The tool named under another
backend, in another case, or in `conf.d` is an error whether production is approved or not.
The base lookup is in the script (`--base-commit`), so it is tested too. A key or table name
written with a TOML `\u` escape, which could spell the tool's name without its letters, is
an error as well. 37 new checks in `scripts/test-ws-pin.sh`.

**The approval transition** (found by the owner before stage 7.2). As first written, the
script refused any unpinned tree once `PRODUCTION=1`, and the approved sequence merges the
approval before the first pin: the approval's own pull request could not have passed. Now
the base is asked two things, whether it approved production and whether its config named
the tool:

| This tree | The base | Answer |
|---|---|---|
| pinned | any | `pinned` |
| no pin | names the tool | error: the pin was removed (approved or not, whatever spelling it had) |
| no pin | approved, no pin | error: the pin was removed earlier, or the first pin has not merged yet |
| no pin, approved | not approved, no pin | `unpinned`, with a line saying this is the approval |
| no pin, approved | not given | error |
| no pin, not approved | not approved, no pin | `unpinned` |

So the approval merges; the first pin, on that base, is `pinned`; and removing an
established pin is an error with the approval kept, removed with it, or re-added by the
same change. The cost: between the approval merging and the pin merging, every other pull
request's compatibility job fails. 15 new checks, each from a real two-commit history.

**The release of 0.1.6 stopped at its own test job**, after the merge of stage 7.1: the
real-mise tests need mise, and only `ws-ci.yml` had been given it, not the test job in
`ws-release.yml`. Nothing was built or published. Fixed there, and
`every_job_that_runs_the_tests_installs_mise` now holds both workflows to it.

What it cannot cover: on a pull request the workflow runs the pull request's own copy of
this script, of the install checks and of the workflow file. A change to `scripts/ws-*` or
`.github/workflows/ws-*` is for review, CODEOWNERS or branch protection to catch.

**The final independent review** (a third reviewer pass, of the exact forms and the amended
activation, with real mise). It found one thing that should block the merge, and it was
right: the comparison discarded every line starting with `#`, so `#!/bin/true` as the first
line, or `#MISE sources=[…]`, or `#MISE env={PATH=…}`, passed the gate while the real mise
skipped or replaced the snapshot and overwrote the file. Fixed as described above (the
interpreter line and directives are compared). Also from it, fixed: a task declared in a
config was compared by its command only (`shell = "true -c"` beside the exact text
passed); `task.skip`, a `conf.d` file and `[env] _.path` were not read; Unicode whitespace
was trimmed where the shell would not treat it as space; `ws-pinned.sh` looped for ever on
a missing value and took any non-`true` value as "not approved". Found sound, by running:
the wrapper script (13 ways of failing or not starting, all stop), the activation rewrite
(every crash point of the file form recoverable, no foreign file replaceable), and the
gate after production.

**The confirmation pass** (the same reviewer, on those fixes). Still blocking, with four
variants, each run against the real mise: `# MISE sources=…` with a space, which mise
honours and the gate took for a comment; a `[tasks.dotfiles-snapshot]` table with no `run`,
which mise lays over the script and the gate did not count as a definition; `[env]
BASH_ENV`, not on the list of refused variables; and `[[env]]`, an array the gate did not
read. Each was a list of bad things that was one short, the same fault a third time. So the
lists were turned round: the script is compared whole, and tables, settings and environment
variables are allowed by name (above). All four are in `each_broken_contract_is_named` and,
as real defeats, in `what_the_gate_refuses_really_does_defeat_the_hook`. (The first
version of the file list refused `miserc.toml`, which every host has; running the gate on
this host's live checkout showed it, and `the_per_host_config_is_ordinary` now holds both
per-host files.) Also asked of the
real mise while fixing it, and found harmless: an alias of the task's name (in a script or
a config), a sibling `dotfiles-snapshot.sh`, and a task of that name under `mise-tasks/` or
`.mise/tasks/` do not take the task's place. A config outside the checkout does (see "Not
verified").

**The second confirmation pass** (the same reviewer, on that). All five confirmed refused.
Two new routes, both deliberate rather than a slip, both run against the real mise, both
closed:

1. *A `[dotfiles]` entry may write what mise reads.* An entry targeting
   `~/.config/mise/conf.d/x.toml`, `~/.config/mise/tasks/dotfiles-snapshot` or `~/mise.toml`
   passed; the first apply ran the right hook and then wrote the file, and every later
   apply skipped the snapshot. Now an entry of any kind (a copy, a template, a line or a
   block), in any config, is refused when its target is, or is under, what mise reads on a
   host: `~/.config/mise`, the `mise.toml` family beside and above it, `~/.mise`,
   `~/.tool-versions`, mise's data, state and cache directories (and `AppData/Local/mise`),
   and `~/.local/bin/mise`. Names are compared without case and either separator; a `..`
   in a target, or a target not written `~/…`, is refused; and a directory entry above one
   of those paths (`~/.local/bin` is one today) is refused only when its source would put
   something there. That is a list of mise's paths, kept in `MISE_READS`; it is the one
   list of refused things left, because where mise looks on a host is mise's to define.
2. *A tool that ships a `bash`.* `mise run` puts every installed tool's directory on a
   task's PATH, `--skip-tools` or not, and the wrapper began `#!/usr/bin/env bash`. The
   stage 8 wrappers now begin `#!/bin/bash` (there on EL8, EL9 and WSL), and the old first
   line is a tree the gate refuses. **Left as it is:** the bare `mise` inside the wrapper
   is found the same way, and mise gives a task no path to itself (measured: no such
   variable). A `[tools]` entry whose package ships an executable named `mise` could
   answer for it. Every tool here is a pin with a locked checksum, reviewed when added; a
   tool that impersonates mise is outside what a check of the tree's own text can settle.

Not attacked in that pass, by the reviewer's own account: `.tool-versions`, `.env` and
nested config directories inside the tree (same-named task scripts there were shown not to
take the task's place in the pass before); other `[bootstrap.*]` tables and hooks, which
run the tree's own code in a full bootstrap and are trusted as any task in the tree is;
`[vars]` and `min_version`, by reading only.

**Independent review, and what it changed.** A reviewer with no part in writing this was
given the first version of the gate and of `ws activate` and asked to break both, running
the binary. Nothing critical; its judgement was that the gate recognised today's exact
spelling rather than checking meaning, and it showed so by running:

1. *The pre-apply hook's "can stop an apply" was one substring test.* Fourteen trees that
   swallowed the status or never reached the call passed. The first answer was a set of
   plain shapes; the second pass (below) broke that too, and the answer now is the exact
   forms above.
2. *The two OSes' task commands were read as one text.* A Windows task whose `run_windows`
   did nothing passed on the strength of its Linux `run`. Now each hook is read as its OS
   runs it.
3. *Two pin parsers disagreed.* A pin in another valid TOML spelling was invisible to the
   guards, and `activate` could read a decoy. Now there is one parser (TOML), the gate
   holds the tree to the canonical line as well, rejects unexpected keys, and both the gate
   and `activate` compare versions as plain text.
4. *Commands were found only at the start of a line.* `command ws …`, `env X=1 ws …`,
   `if ! ws …`, `"$(ws …)"`, `sh -c "ws …"` and a wrapper running the binary by path were
   all missed. The reader now finds the command in each.
5. *Ordinary edits failed falsely*: `grep ws.py`, `cp …/ws.py`, a `case` arm `ws)`, a
   continued line, prose in a here-document. None is a command to the reader now.
6. *Two different binaries activated at once could leave a pointer no later activation
   would replace* (16 times in 300 rounds). An activation now holds a lock throughout.
7. *The Windows launcher*: `WS_EXE` inherited from the caller when `ws.path` was missing;
   `!` eaten under delayed expansion; the launcher written before the path file on a first
   activation; a non-ASCII path misread. The first three are fixed; the fourth is refused.

**A second pass by the same reviewer**, on the reworked version, re-ran everything from the
first. Subcommands, pins and the activation race were confirmed fixed (0 of 300 rounds left
a pointer nobody owns). The pre-apply shapes were broken again: 36 task scripts that the
gate accepted exit 0 under bash when the snapshot fails. That is what moved the pre-apply
hook from shapes to exact forms. Also from the second pass, fixed:

- a task defined both as a script and in a config (mise runs the declared one; the gate
  read the script) is a finding;
- redirections on a `ws` command (`>&2`, `2>/dev/null`) were read as arguments and refused;
- wrapper bodies on several lines were no longer read, so the tree's own `ws help` and
  `ws status --json` were held to nothing; the whole shell file is read now;
- the reader: a quote left open carries on to the next line; a here-document ends only at
  its exact delimiter; `$(( … ))` and `<<<` are not here-documents; a brace straight after
  `()` opens a body; a one-line `case` is still a case; cmd's `if 1==0` is not an
  assignment;
- a config that does not parse no longer hides a canonical pin from the guards;
- the activation lock gives up after 30 seconds with a message instead of waiting for ever,
  and only a temporary link with this program's own name (a process id) is cleared.

Left as it is, from the second pass: a `}` that is an argument (`awk "{print}" }`) closes a
block for the reader; text after an unbalanced quote in a file of another language can be
missed (a miss, never an invention); `private_dir` makes a deliberately read-only state
directory writable again; the lock's 30-second limit has no test. A third pass was not run:
the contract whose failure costs a file no longer rests on reading shell.

Smaller ones fixed with them: a binary whose file is gone is not activated; the record is
not grown by a failed attempt; a line break in the binary's path is refused for the link as
it was for the file; `check-repo -h` prints usage; an `update` task that runs nothing, a
state version behind a look-alike line, and a tree with no state version at all are
findings. Every case above is in the tests named in this section.

**Not verified:**

- **Outside the checkout, by nature.** `~/mise.toml` or `~/.config/mise.toml` on a host
  (measured: a `[tasks.dotfiles-snapshot]` there replaces the script), a system config, and
  the environment of the shell that starts the bootstrap (`BASH_ENV`, `MISE_TASK_SKIP`)
  can each change what the hook runs. They are that host's own state, not the tree's, and a
  check of the tree cannot see them.
- `ws activate` from a real mise install directory on any host; from a Windows host by
  hand; with `~/.local/bin` on a different filesystem from the binary (a symbolic link does
  not care, but it was not tried).
- **Required before stage 8 activates on Windows** (the owner's requirement): a Windows
  account whose profile path has characters outside ASCII. mise's install directory is
  under `%LOCALAPPDATA%`, so today `ws activate` refuses there rather than write a path
  `ws.cmd` would misread. The intended answer is a Unicode-safe one, not a restriction on
  profiles: the Windows hook wrapper and launcher in PowerShell, which reads the path as
  text. To be written and tried on Windows with the Windows wrapper form.
- The Windows form of the stage 8 hook wrapper (above).
- `mise install` of the pinned tool from inside the hook was run once by hand on this WSL
  host, not on EL8 or behind a proxy.
- `ws.cmd` found through `PATH` by a quoted name (`"ws" args`) in cmd resolves `%~dp0`
  wrongly (a known cmd defect); and a batch file must `call` it. Both are for stage 8 to
  write its Windows hooks around. By reading, not run.
- That the activated binary lies inside mise's install directory is not checked.
- Whether mise can report one file under two spellings on Windows. The backup set no
  longer depends on the answer.

Deviations from the plan, stage 7.1:

- The failing trees are built in the test from one passing tree, each broken in one way,
  rather than kept as directories under `crates/ws/tests/checkrepo/`.
- `ws-compat.yml` is unchanged: the step that runs the pinned binary's `check-repo` on the
  PR's tree was already there from phase 0, inside the install-check scripts.
- `WS_POINTER_DIR` overrides where the pointer is written (tests; a host whose bin
  directory is elsewhere).

## Qualifications raised before production activation: where each stands

- **What is and is not atomic** (stage 3): settled as a statement, under "Carried items" in
  stage 7.1. No code changed.
- **Windows path equivalence for backup destinations** (stage 3): settled in code, stage 7.1.
- **`--self-update` through `ws apply`** (stage 5): refused since stage 6.
- **A clean full-toolbelt install on the pin PR that is merged**: open. The `linux` and
  `windows` jobs passed on the pin PRs for 0.1.3, 0.1.4 and 0.1.5 (an earlier run for 0.1.2
  failed on an HTTP 502 for an unrelated tool). The requirement is on the pin PR that is
  actually merged.
- **Real-host checks by the owner** (EL8 with a directory account, Windows, with what
  endpoint security says): open, part of stage 7.2.

## Known, to resolve before stage 9

- On Windows the forwarder waits for the Python instead of replacing itself; Ctrl-C at a
  Python prompt can return the shell prompt slightly before the Python has finished.

## Stage 7.2: the first production pin (0.1.6), 2026-12-05

The dark launch: the binary is pinned and installed everywhere; nothing runs it. Hooks,
wrappers and the Python are as they were, and no pointer exists.

**The sequence, as it happened.**

| Step | What | Result |
|---|---|---|
| Approval | #190: `PRODUCTION=1`, the tool in the bumper's `EXCLUDE` | merged as `8c4fe3b`. Its own compatibility jobs answered `unpinned` with "this change approves production pins… The first pin follows": the approval transition, live, on all three |
| Promotion | the pin job, started by hand (`workflow_dispatch`) | `release to propose: 0.1.6; pin branch: 0.1.6; PR: 175 (draft: true); production: true -> promote`. Draft removed, title `chore(ws): pin ws-v0.1.6`, the branch not rewritten |
| Checks | on #175 after the promotion | **`production-pin` failed** on the run the promotion started: see below. After the branch was brought up to date with main (`gh pr update-branch`, head `dcd9c8e`), every check passed on base `8c4fe3b`: `production-pin`; `ws check-repo: ws 0.1.6 can operate` on AlmaLinux 8 and 9; the Windows cold install (which fails when `check-repo` does); the three install checks; full-toolbelt `linux` and `windows`; invariants, templates, windows-http, dependency-environments |
| The pin | #175 | merged as `762ce8b`: one line in `config.toml`, the lock entries (checksums equal to the release's asset digests, `provenance = "github-attestations"`), the generated tools block. The release is still immutable |
| Main after it | `ws-compat` on `762ce8b` | pass: `pinned (base: 8c4fe3b…)`, the released binary's `check-repo` on AlmaLinux 8 and 9, the Windows cold install |

**What the live promotion found.** `production-pin` read the flag from the tree the job was
checked out at, which on a pull request is GitHub's merge of the PR with its base as last
computed. The promotion marked the PR ready about a minute after the approval merged, and
that merge was older than the approval: `PRODUCTION=0`, failed. Tested logic had said
`promote` correctly; what was wrong was where the check looked. Fixed without a release:
the check now asks the base branch's tip, fetched when the job runs
(`scripts/ws-production-approved.sh`, 7 checks in `scripts/test-ws-pin.sh`, and
`production_pin_asks_the_base_not_the_merge`). That also means a pin PR cannot approve
itself. **Not done, and why:** having the pin job bring the branch up to date before it
marks the PR ready, so that every other check also runs on the current base. That step
lives in `ws-release.yml`, which is a release input: changing it means a new executable
release for a workflow change. It is to go in with the next release there is a reason for
(the compatibility release before stage 8). Until then a promotion after an approval needs
`gh pr update-branch <pin PR>` by hand, as here; a pin PR opened for a new release is
rebuilt on main by the job and does not. (Done in 0.1.7, another way: an approval makes
the job rewrite the branch. Last section.)

**A test the pin itself broke.** `the_real_checkout_with_a_pin_passes` copies the real
checkout and adds a pin to it. With the pin merged the copy already has one, the added
line is a duplicate key, and the test fails on both platforms. It is the test's assumption
that is wrong, not the gate: the released binary accepts the pinned tree in CI and here.
Nothing ran the Rust suite on the pin's merge (its paths are not the pin's), so `main` has
carried this since `762ce8b`, and any pull request that touches the Rust workflow's paths
shows it. The fix is two lines in `crates/ws/tests/`, which is a release input: it goes in
with the next release (the compatibility release before stage 8), together with the pin
job's branch update. Until then `ws-ci` was red on that one test wherever it ran. (Repaired in 0.1.7, last section.)

**WSL host, in scratch form** (AlmaLinux 9.8 under WSL2, glibc 2.34, a local account,
mise 2026.12.0). A copy of `main` at the pin, with this host's `miserc.toml` and
`config.local.toml`, in a scratch home with its own mise data, cache and state:

| Check | Result |
|---|---|
| `mise install github:ArrushC/workstation` (that tool only, `locked = true`) | `ws-0.1.6-x86_64-unknown-linux-musl.tar.gz`, 0.5 s |
| `mise where` | `<data>/installs/github-arrush-c-workstation/0.1.6` |
| `ws --version` | `ws 0.1.6 (c4e46ba264fc)`; a static-pie ELF |
| `ws check-repo <the checkout>` | `ws 0.1.6 can operate …`, exit 0 |
| `ws status --json`, scratch home | exit 0; 47 files, all `missing` (nothing deployed there) |
| `ws reconcile --list`, scratch home | exit 0; 117 lines, each `new … (in the repo, never deployed here)` |
| `ws baseline status`, scratch home | `0 file(s) recorded` |

And the same released binary against this host's real home, with only `WS_STATE_DIR`
pointed at a scratch directory (the live checkout here is still several stages behind
`main` and was not updated: that is the owner's `ws update`):

| Check | Result |
|---|---|
| `ws status --json` | exit 0; 47 files, all `applied` |
| `ws reconcile --list` | exit 0; `Nothing …` |
| `ws baseline status` | 109 files recorded, in the scratch state: listing records what already agrees, which is why the state directory is a scratch one for this |
| The real state directory and the live checkout | byte-for-byte and status-for-status unchanged before and after |
| `~/.local/bin/ws` | does not exist: nothing activated |

**The native hosts, by the owner** (2026-12-06, after an ordinary `ws update` on each; the
read-only commands of the stage 7.2 hand-over, with `WS_STATE_DIR` a scratch directory):

| | Linux host | Windows host |
|---|---|---|
| Platform | Red Hat Enterprise Linux 8.10, glibc 2.28, a directory-backed account | Windows 11 Business, PowerShell 7.7.0 |
| Installed, through the pin | `ws 0.1.6 (c4e46ba264fc)` | `ws 0.1.6 (c4e46ba264fc)` |
| `ws check-repo ~/.config/mise` | passed, exit 0 | passed, exit 0 |
| `ws status --json` | 47 files, all `applied`, exit 0 | 47 files, all `applied`, exit 0 |
| `ws reconcile --list` | nothing to do | nothing to do |
| `ws baseline status` (scratch state) | 109 files recorded | 120 files recorded |
| The pointer | `~/.local/bin/ws` absent | `ws.cmd` absent |
| The hooks | the Python snapshot hook still in place | not reported |

The owner accepted these as stage 7.2's native-host verification. **Endpoint security was
not recorded on either host, so nothing is claimed about it**: the binary installed and
ran, and what the endpoint software made of it is not known.

**Not verified:** an ordinary `ws update` on the WSL host by the agent (agents do not
bootstrap the real home); endpoint-security behaviour on any host.

## The compatibility release before stage 8 (0.1.7)

Nothing in it switches a hook, activates a pointer or changes a wrapper. It gives the
binary the Windows forms stage 8 needs, and repairs what the first pin showed.

### The Windows pre-apply hook wrapper

The same architecture as Linux: the task finds the binary this checkout pins through mise
every time, never through the pointer, installs it when it is absent, and anything but
success stops the apply.

- The task, declared in `config.windows.toml` as today's is:
  `run_windows = 'pwsh -NoProfile -ExecutionPolicy Bypass -File "{{ xdg_config_home }}/mise/scripts/ws-dotfiles-snapshot.ps1" || exit /b 3'`.
  mise runs that through cmd, so PowerShell not starting at all is exit 3 too.
- The script (`tests/fixtures/hooks/ws-dotfiles-snapshot.ps1`, embedded in the binary as the
  form; stage 8 copies it to `scripts/`) asks `mise where` through a pipe it opens itself and
  reads as UTF-8, so the install directory is read right whatever the console's code page
  is; runs `<dir>\ws.exe baseline snapshot`; exits 3 on any status but 0, on any exception
  (mise missing, the binary missing or not a program), and when the tool cannot be installed.
- The post-apply twin (`ws-dotfiles-baseline.ps1`, `|| exit /b 0`) never fails a bootstrap.
- The gate knows the form as it knows the Linux one: the hook line, the task's
  `run_windows` exactly with no other key, and the script whole (line ends aside, which
  PowerShell does not mind and a Windows checkout changes). Each OS is judged alone, so
  stage 8 may switch one before the other (`a_tree_with_one_os_in_the_native_form_passes`).
  Nine more broken trees (149 in all): a byte of the script or of a comment changed, the
  script missing, `|| exit /b 3` weakened or removed, another script named, a key added to
  the task, the post script changed or missing.

Under the real, pinned mise 2026.12.0 on Windows (`crates/ws/tests/native_hook_windows.rs`,
on GitHub's `windows-latest`; CI installs mise there now and the tests fail rather than
skip without it). Every path in these tests has a space and characters outside ASCII in it
(`ws hook déjà 用户 …`), mise's install directory included.

| Case | Outcome |
|---|---|
| the pinned binary exits 0 | the apply happens; both hooks ran the pinned binary, in order, with exactly `baseline snapshot` and `baseline record` |
| it exits 3, 1 or 2; it ends with the status of a killed program (`0xC000013A`); it exits with a status above 255 | the bootstrap fails, the file is not overwritten, the post hook does not run |
| the binary is missing from its install directory; a file is there that is not a program | the same |
| the pinned release is not installed and cannot be installed | the same |
| PowerShell is not on `PATH` | the same (cmd's `|| exit /b 3`); with it back, the same host goes through |
| the pointer directory, first on `PATH`, holds a `ws.exe` that would let the apply through; the pinned one says stop | stops, and it was the pinned one that was asked |
| no pointer at all | the pinned binary runs all the same |
| a second bootstrap after a successful one | the snapshot runs again, and a failure then stops it |
| this build standing as the pinned release, a local edit with no baseline | backed up, applied, baseline recorded |
| the same with the backup directory unwritable | `PRE-APPLY BACKUP FAILED`, the bootstrap fails, the edit is intact |

Found while making those tests run, and worth knowing: mise on Windows takes the home
directory from the system, not from `USERPROFILE`. The first run rendered
`{{ xdg_config_home }}` as the runner's real profile, where the script was not, and the
task **failed closed** (exit 3) rather than passing. The tests give mise the scratch
directory explicitly (`XDG_CONFIG_HOME`, a dotfile target written out in full).

The two scripts were also run on Linux under PowerShell 7.7.0 against the real mise, in a
directory named `ps hook déjà 用户`: success passes; exit 3, exit 1, a killed program, a
file that is not executable, a missing binary, a tool that cannot be installed and no mise
on `PATH` are each exit 3; the post script is exit 0 in all of them. PSScriptAnalyzer is
clean on both (they are in `scripts/check-ps.ps1`'s list).

### The Windows pointer: a copy, not a path

The owner's requirement was a pointer that works whatever the profile directory is called.
Up to 0.1.6 the Windows pointer was a file holding the binary's path (`ws.path`) and a
batch launcher (`ws.cmd`) that read it in the console's code page; `ws activate` refused a
path outside ASCII rather than write one the launcher would misread. Now it is a copy of
the binary at `%LOCALAPPDATA%\workstation\bin\ws.exe`.

- **No path is stored, so none can be misread.** Spaces and characters outside ASCII in
  the profile or install directory are like any others; arguments and the exit status are
  the program's own; cmd, PowerShell and any other caller start it the same way. It is how
  `ccline` and `herdr-core` are already put in place on Windows.
- **Whose it is, is its content.** The record (`<state>/ws-pointer`) holds the SHA-256 of
  each copy this program put there. A `ws.exe` is replaced only when its content is in the
  record or is already this binary's; anything else is refused and left exactly as it was.
- **Written whole.** The copy is written under a temporary name, flushed, read back and
  compared with what was read from the binary, then renamed into place.
- **A copy that is running** cannot be replaced on Windows, but can be renamed: it is moved
  aside, the new one moved in, and the old one cleared once it has stopped. If the new one
  cannot be moved in, the old one is put back.
- **This decision departs from the design as first written**, which had the two files, and
  it is recorded in the design (5.3). The alternative that keeps a path file is to have
  each shell read it as UTF-8 and drop the batch launcher; it leaves no single thing every
  caller can start, and it is more code in four places. The cost of the copy: the file is
  the size of the binary, and an activation writes a new program file, which an endpoint
  scanner may inspect (it waits out a scanner holding the new file for up to a second, as
  the launcher writer does).

| Property | Test |
|---|---|
| Written once, moves with the version, nothing left beside it; the record holds a hash and no path | `the_copy_is_written_once_and_moves_with_the_version` |
| Every directory name in these tests has spaces and characters outside ASCII | all of them; on Windows `activate_puts_a_copy_that_runs_from_any_directory_name` |
| Runs from such a directory, started directly, by cmd and by PowerShell; an argument with a space, `!`, `%` and non-ASCII characters arrives whole; exit statuses 0, 1 and 2 are passed on | the same (Windows CI) |
| Never over somebody else's: another program of that name, an empty file, a directory, a link, a copy of ours changed by hand since; a file that only looks like one of our temporaries stays | `the_copy_is_never_written_over_somebody_elses`; through the program on Windows, `activate_leaves_a_foreign_copy_alone_and_finishes_an_interrupted_one` |
| An interrupted activation: stopped before the rename, after it, between the two renames of the running-copy case, before anything was in place; the record lost | `an_interrupted_activation_is_finished_by_the_next`; on Windows through the program, the same test as above |
| A copy that cannot be replaced in place is moved aside; if the new one cannot be moved in the old one is put back; if nothing can be moved nothing changes | `a_copy_that_cannot_be_replaced_in_place_is_moved_aside` |
| The same with a copy that really is running, on Windows | `a_running_copy_is_moved_aside_for_the_new_one` (Windows CI) |
| Two at once, 60 rounds of two threads and 40 of two processes; a bounded wait for the lock | `two_copy_activations_at_once_leave_a_pointer_the_record_names`, `two_binaries_activated_at_once_never_leave_a_pointer_nobody_owns`, `an_activation_gives_up_when_another_holds_the_lock_too_long`, `an_activation_gives_up_when_the_lock_is_held_too_long` |
| A binary that is missing or empty is not activated | `a_binary_that_is_missing_or_empty_is_not_activated` |

The Linux pointer (the link) is unchanged.

### What the first pin showed, repaired

- **`the_real_checkout_with_a_pin_passes`** assumed an unpinned checkout. It now makes both
  trees from whichever the checkout is: with the pin taken out (which must pass for as long
  as nothing in the tree runs the binary, and after that may only complain of the missing
  tool entry) and with this build's version pinned (which must pass), and then the wrong
  pin, which must be one finding.
- **Why the pin's merge did not run the Rust suite.** `ws-ci.yml` ran for the crates, the
  workflows and `scripts/ws/`. The suite also reads the checkout it is in: the three
  configs, `tasks/`, the shell files, the Windows profiles. A pin changes `config.toml`
  and nothing on that list, so nothing ran. The workflow now runs for those parts of the
  checkout as well, on pull requests and on `main`. None of them is a release input, so a
  pin, a task or a dotfile still cannot start a release
  (`ci_runs_when_what_the_real_checkout_tests_read_changes` holds both halves). CI also
  runs every test binary now, not only up to the first that fails.
- **An approval no longer marks a pin PR ready as it stands.** `scripts/ws-pin-state.sh`
  answers `rewrite` where it answered `promote`: the branch is written again on `main` as
  it is (the step every new release already takes), then marked ready and retitled, so
  every check runs on that base. There is no `promote` any more (checked over every
  combination of its inputs), and `the_pin_job_readies_only_a_branch_it_has_rewritten`
  holds the workflow to it. **Tested logic, not a live run**: production is approved
  already, so this path runs again only if the approval is withdrawn and given back.
- `production-pin` asks the base branch (above), which stands.

**Independent review of the Windows wrapper and the pointer** (a reviewer with no part in
writing them, running the scripts under PowerShell against real mise and the pointer's
code in a copy of the crate; no Windows host). Verdict: nothing blocking. It found no way
for the wrapper to pass without the snapshot running and succeeding, and no way for the
copy to replace a foreign file or leave a mixture. It read in mise's source that an inline
`run_windows` goes to cmd whole (`cmd /s /c "<text>"`), so the quoted script path arrives
as written, and it ran the wrapper from a directory named with spaces, `déjà 用户`, `'`,
`&`, `%`, `^`, `!` and parentheses: every failure was exit 3, a multi-line or empty answer
from `mise where` included, and megabytes on mise's output did not stall it. Acted on:

- *Should fix:* the temporary file was created with a plain create, which writes through a
  link. A link planted under the exact temporary name would have had its target
  overwritten and then become `ws.exe`. It is now removed first and the file created new
  (`the_copy_is_never_written_over_somebody_elses`, the planted-link case).
- The read-back of the copy waits out a scanner as the rename does; an old copy left aside
  is cleared by a later activation that has nothing else to do; the Windows hook tests
  assert the pinned binary was the thing asked in each failing case; the Windows pointer
  tests compare the record with the copy's own hash; `put`'s "could not be put back"
  branch and an unreadable record have tests.

Left as notes: the post-apply task's `|| exit /b 0` with PowerShell missing is not
exercised on Windows (the pre hook stops first), so it rests on cmd; the running-copy test
shows an activation succeeds while the copy runs, not which of the two ways it took; a
`pwsh` that resolved to a batch shim instead of a program is a cmd grey area (mise's is a
program).

Suites at this point: Rust 324 on Linux and 280 on Windows in CI; Python 149 both ways; 132
checks of the pin scripts; PSScriptAnalyzer over 25 scripts.

**Not verified:**

- Anything of this on a real Windows host: the wrapper and the copy have run on GitHub's
  Windows runner and nowhere else. In particular not under endpoint security, which may
  hold or inspect a program file written into `%LOCALAPPDATA%\workstation\bin`.
- A profile directory whose name has cmd's own special characters (`%`, `&`, `^`) in it.
  The task's command puts the script's path in double quotes; a `%NAME%` that happens to be
  a variable would be expanded by cmd. Such a host would fail closed (the script is not
  found), not pass.
- The pin job's rewrite on approval, live (above).

### 0.1.7 released and pinned (2026-12-06)

| | |
|---|---|
| Release | `ws-v0.1.7`, published 2026-12-06, immutable; both assets attested to `ws-release.yml` on `refs/heads/main` at `2dac2d5` (the tag's commit, the merge of #191); the binary says `ws 0.1.7 (2dac2d5d0d28)` |
| Pin PR #192 | opened ready (production is approved); three files: the pin line, the lock entries (checksums equal to the release's asset digests), the generated tools block |
| On #192 | the released binary's `check-repo`: `ws 0.1.7 can operate` on AlmaLinux 8 and 9, and the Windows cold install (which fails when `check-repo` does); the three install checks; full-toolbelt `linux` and `windows`; `production-pin`, read from the base branch; and, for the first time on a pin PR, the Rust suite on Ubuntu and Windows (the widened trigger), with `the_real_checkout_with_a_pin_passes` and the six Windows real-mise hook tests passing |
| Merged | `fa95987`; on `main` after it: lint, `ws-compat`, `ws-ci` and the disk budget all pass |

## Stage 8: the dotfile hooks run the pinned binary; activation

What changes on a host: the two dotfile hooks run the `ws` the checkout pins instead of the
Python, and the tools phase ends by refreshing the pointer. The shells' `ws` still runs the
Python; nothing uses the pointer yet.

**The tree.** `tasks/dotfiles-snapshot`, `tasks/dotfiles-baseline`,
`scripts/ws-dotfiles-snapshot.ps1` and `scripts/ws-dotfiles-baseline.ps1` are byte-for-byte
copies of the forms 0.1.6 and 0.1.7 embed (`check_ws_hooks` holds them so in lint); the two
`-win` tasks' `run_windows` are the fixed text. New: `tasks/ws-activate` and
`scripts/ws-activate.ps1` on each OS's `post-tools` hook. The released 0.1.7's own
`check-repo` accepts the tree, locally and in the three `pinned-binary-*` jobs.

**Order, measured** (`mise bootstrap plan`, by the reviewer in a scratch home): packages,
files, pre-dotfiles, dotfiles, post-dotfiles, pre-tools, tools, post-tools, final. The
dotfiles phase is before the tools phase. So on the first update after a new pin the
pre-apply task is what installs the pinned `ws` (that one tool), which is what it was shown
to do; no launcher or update entry installs it first. **A ruling against the plan's
letter:** the plan had the launchers and update entries install the tool before `mise
bootstrap`. They are unchanged: the task installs it itself, under the real mise, and a
second install site in four launchers would add nothing but a place to drift.

**With the real release, on three platforms** (`ws-install-check.{sh,ps1} hooks`, in CI's
throwaway AlmaLinux 8 and 9 containers and on a Windows runner, with 0.1.7 installed through
the pin by `mise` alone; and on this WSL host in a scratch home). The tree's own tasks, run
as a bootstrap hook runs them:

| Step | Linux (EL8, EL9, WSL scratch) | Windows runner |
|---|---|---|
| A local edit with no baseline | backed up; the task passes | the same |
| The backup made impossible | `PRE-APPLY BACKUP FAILED`, the task fails, the edit intact | the same |
| The same with `WS_NO_BACKUP=1`; with `WS_BACKED_UP=1` | passes | the same |
| The pinned binary removed from its install directory | the pre-apply task fails; the post-apply task still passes | the same |
| The post-apply task | passes; the baseline is recorded | the same |
| Activation | `~/.local/bin/ws` is a link to mise's install and runs the pinned version | `%LOCALAPPDATA%\workstation\bin\ws.exe` has the SHA-256 of mise's `ws.exe`, runs the pinned version, and no temporary file of the activation is left beside it |
| Again | "already active" | the same |
| Somebody's own file there | left exactly as it was; the task says `ws activate: FAILED` and does not fail | the same |
| The pointer removed | put back | the same |

That is the first time the released binary's activation, and the copy pointer, have run
outside this program's own tests, and the first time on a Windows machine that is not the
build's.

**Through a real `mise bootstrap --only dotfiles`** (the reviewer, scratch home, the real
0.1.7): a clean apply records the baseline; two local edits are backed up, then overwritten,
and `ws reconcile --backups` lists the restore commands; an unwritable backup store stops it
with the edit intact; `WS_NO_BACKUP=1` on that proceeds and says so; a missing binary stops
it before any dotfile is written; with only an older version installed the task installs
0.1.7 under `locked = true` and carries on.

**The upgrade matrix** (`scripts/test-upgrade-matrix.sh`, in lint). From nine revisions
(where the "re-run the pulled copy" contract began, the last one before the ws program,
stages 1, 2, 4, 6 and 7.1, and the two pins) the revision's own `tasks/update` is run in a
scratch home against a scratch origin whose tip is this tree, with the real git and a mise
that records what it is asked. For each: `mise run update` is dispatched once, `mise
bootstrap` is reached exactly once, by the pulled copy, with the checkout at the tip;
nothing is asked of mise twice; the tip's hook tasks are in place. 81 checks. It fails when
it should: a second `mise bootstrap` added to `tasks/update` fails two checks per revision.
**Linux only**: `update.ps1` is not run across history (it is unchanged by this stage).
The owner requires representative Windows upgrade-path verification before stage 9, without
destructive testing on a real workstation: old revisions' `update.ps1` on a Windows runner
against stand-ins, as this matrix does for `tasks/update`. Not done yet.

**The Python suite** (151, both ways): the test that held the old rule ("only 3 stops the
bootstrap") is replaced by three: the pre-apply task stops on anything but success (exit 1,
2, 4, a killed program, a missing binary, a failed install) and never names the pointer;
the post-apply task never fails and installs nothing; the activation task starts the
pinned binary's `activate`, never fails, and installs nothing.

**Independent review.** Its two blocking findings were the two CI had already shown on the
first push (below). Its others were all in the README's recovery text, and are fixed:
`WS_NO_BACKUP=1` was offered as the way past every stop, but it is read by `ws`, so it
cannot help when the pinned `ws` cannot be installed; a damaged install (the directory
there, the program gone) fails with the shell's own error, and `mise install` says "already
installed", so the README now gives `mise install --force`; a PowerShell `Move-Item` put
the person's file in the current directory; the PowerShell one-liner to refresh the pointer
read mise's output in the console's code page, so the README now gives the task instead.
Found sound: no state in which a dotfile is overwritten without a backup, no bootstrap that
newly fails for a reason other than a check that could not run, `sudo = "no"` and WSL hosts,
the activation scripts on every failure path, the Windows additions as PowerShell 5.1.

**Two defects of this stage's first push, and a release it did not mean to need.**

1. The upgrade matrix named its revisions by short id, which a shallow clone cannot fetch.
   Full ids now.
2. `the_real_checkout_with_a_pin_passes` (in `crates/ws/tests`) copies a list of the
   checkout's files, and the list lacked the two scripts the Windows hook tasks run from
   this stage on; the gate rightly called the copy incomplete. The fix is three lines of a
   test, but the test is under `crates/ws`, which is a release input, so the version is
   0.1.8: **merging this stage publishes a release whose only change from 0.1.7 is that
   test**, and opens its pin PR. The hooks do not wait for it: the tree's forms are the ones
   0.1.7, the pinned release, knows. This is not the repository-only change the stage was
   meant to be; the alternative is the same fix as its own release first, and then this.

**Not verified:**

- Anything on a real host: the hooks through the binary and the pointer have run in CI
  containers, on CI's Windows runner and in a scratch home here. The owner's acceptance on
  the EL8 host, the WSL host and the Windows host is the stage's own next step.
- Endpoint security, on any host, at any step: the install, the copy being written into
  the pointer directory, its first run. If it blocks the copy, `ws activate` reports it,
  and its own message says what state the pointer is in; nothing here retries or works
  around it.
- An update with no network after a new pin has been pulled: the pre-apply task cannot
  install the pinned `ws` and stops the apply, and no override gets past that (stated in
  the README). The exposure is an update whose `git pull` worked and whose download did not.
- `update.ps1` across history (above).

**After the owner's review of the stage 8 PR** (before the merge):

- The activation wrappers said the pointer "is as it was" after any failure. That is not
  always so: on Windows a running copy is replaced in two moves, and if the second fails and
  the old copy cannot be put back, `ws.exe` is missing (`ws activate` says so and where the
  old one is). The wrappers now say only `ws activate: FAILED`, that the bootstrap carries
  on, and where to look; the state is left to `ws activate`'s own message. README likewise.
- The native-host acceptance first proposed edited a real dotfile and copied the repo's
  version back over it, which would have discarded a local modification already there. It
  is replaced by one that reads and does not write (in the readiness assessment): what
  needs a mutation or an injected failure is shown in scratch and CI, where it already is.

### Stage 8 on the native hosts (the owner, 2026-12-06, with 0.1.7 pinned)

After an ordinary update on each, with the read-only acceptance of the readiness assessment:

| | Linux host (RHEL 8.10) | Windows host (Windows 11, PowerShell 7) |
|---|---|---|
| The update | exit 0 | exit 0 |
| Installed, and active | `ws 0.1.7 (2dac2d5d0d28)`, both | `ws 0.1.7 (2dac2d5d0d28)`, both |
| `check-repo` | exit 0 | exit 0 |
| Pre-apply hook, in the update | 109 managed files checked, nothing to back up | 120 managed files checked, nothing to back up |
| Post-apply hook | baseline updated | baseline updated |
| The pre-apply task again, scratch state | exit 0 | exit 0 |
| The pointer | created by the update; a link that resolves to the exact mise-installed executable | created by the update; a copy whose SHA-256 is the mise-installed executable's |
| `ws activate` again | already active, exit 0 | already active, exit 0 |
| The shell's `ws` | the Python wrapper, still | not reported |
| The pointer directory | not reported | `ws.exe`, and three launchers that are not ws's: `textual.cmd`, `typer.cmd`, `wpy.cmd` |

The owner accepted these as stage 8's native-host verification. Two things they change here:

- **The pointer directory on Windows is shared.** The acceptance, and CI's `hooks` case, had
  expected `ws.exe` to be the only file there. That was wrong: the dependency environments'
  launchers live in the same directory. The criterion is now "no temporary file of the
  activation is left" (`.ws.exe.ws-*`), and the `hooks` case puts a launcher of that kind
  beside the copy and checks it is untouched after every activation. `ws activate` only ever
  touches `ws.exe` and its own two temporary names, which the hosts' result bears out.
- **Endpoint security**: both binaries were installed and ran on both hosts, the copy
  included. No observation of what endpoint software did was supplied, so nothing is
  claimed beyond that: it is not verified that it inspected, delayed or would block any
  step.

### 0.1.8 released and pinned (2026-12-06)

| | |
|---|---|
| Release | `ws-v0.1.8`, published 2026-12-06, immutable; both assets attested to `ws-release.yml` on `refs/heads/main` at `a4a2bb4` (the tag's commit, the merge of stage 8); `ws 0.1.8 (a4a2bb410e42)`. Its one change from 0.1.7 is a test |
| Pin PR #194 | three files: the pin line, the lock entries (checksums equal to the release's digests), the tools block |
| On #194 | `ws 0.1.8 can operate` on AlmaLinux 8 and 9; the install checks on EL8, EL9 and Windows; the stage 8 `hooks` case on all three with 0.1.8; full-toolbelt `linux` and `windows`; the Rust suite on Ubuntu and Windows; `production-pin` |
| Merged | `688301a`; on `main` after it: lint, `ws-compat`, `ws-ci`, the disk budget pass |

**The version transition, on the WSL host in a scratch home** that had 0.1.7 installed and
its pointer active: with the checkout moved to the 0.1.8 pin and nothing else done, the
pinned release was not installed; the pre-apply task installed 0.1.8 itself (0.5 s, under
`locked = true`) and ran it (109 files checked, exit 0); the pointer was still 0.1.7 until
the activation task ran, which moved it; `ws activate` again said already active, exit 0;
the link resolves to mise's 0.1.8; the record names that path alone; 0.1.7 stays installed
beside it. So a host between the pull and the tools phase runs the hooks on the new release
and the pointer on the old one, and neither depends on the other.

### The Windows upgrade path across history

`scripts/test-upgrade-matrix.ps1`, in CI's `windows-http` job (a throwaway runner; every
path under a temporary directory). From eight revisions (where `update.ps1` first re-ran
its pulled copy, where the maintenance pass was added, the last one before the ws program,
stages 1 and 7.1, the two pins, stage 8) the revision's own `scripts/update.ps1` is run
against a scratch origin whose tip is this tree, under PowerShell 7 and under Windows
PowerShell 5.1, with the real git and two stand-ins that record how they are called: `mise`,
and the tip's `bootstrap.ps1` (whose maintenance pass would change the machine). For each:
the update succeeds; `mise bootstrap --only dotfiles,tools --yes` is reached exactly once,
with the checkout at the tip; the maintenance pass is called exactly once, after it; nothing
is asked twice; the tip's hook script is in place. It also runs on Linux under pwsh, which
is how it is tried before a push (72 checks there; twice that on Windows, for the two
shells).

What it is not: the real `mise bootstrap` on Windows from an old revision, or the real
maintenance pass. Those ran on the owner's Windows host in the stage 8 update (exit 0), from
the revision that host was at.

## Stage 9.1a: the Windows forwarder (release 0.1.9)

Stage 9.1 makes the shells' `ws` start the binary, so every forwarded command (the palette,
`ws open`, `ws help`, completion) goes through the binary's hand-over to the Python. On
Unix that is `exec`: the binary becomes the Python and nothing is left to get wrong. Windows
has no exec, so it is start-and-wait, and as released up to 0.1.8 the wait had two faults,
deferred from stage 7 until the wrappers were about to depend on it:

- The console sends Ctrl-C to every process attached to it. `ws.exe` died of it at once, so
  the shell was back at its prompt while the Python was still answering.
- A `ws.exe` that was killed left the Python it had started running.

**The fix** (`core/process.rs`, Windows only): while it waits, the forwarder answers Ctrl-C
and Ctrl-Break with "handled" and does nothing, by a handler of its own that a child does
not inherit, so the child decides and the forwarder leaves with the child's exit status.
The child is put in a job the system ends when the forwarder's handle closes, so a killed
`ws.exe` takes the child with it; when the child ends by itself that rule is taken off
first, so what a command started on purpose (a terminal tab, a service) stays. The same
hand-over carries `ws update` and the other mise pass-throughs.

**Shown on a Windows runner** (`crates/ws/tests/forward_windows.rs`), tests first:

| Test | Before the fix (the tests alone, CI) | After |
|---|---|---|
| `a_console_interrupt_is_the_childs_to_answer`: a child that takes half a second to tidy up after Ctrl-Break and exits 7 | failed: `ws.exe` gone with `0xC000013A` before the child had answered | passes: `ws.exe` is still there when the child finishes, and exits 7 |
| `a_child_does_not_outlive_a_killed_ws` | failed: "the Python was left running after ws.exe was killed" | passes: the child is gone within the limit |
| `what_a_finished_command_left_running_stays`: a child that starts a detached process and exits 0 | passed | passes: the detached process is still running after `ws.exe` has exited |

**After the owner's review** (before the merge). As first written, the rule was taken off
the job after the wait whether or not the wait had succeeded, and neither the handler's
registration nor the release was checked. Now:

- The rule comes off only when the wait has confirmed the child's exit. A wait that fails
  leaves it on, and the tie is dropped with it on, so the child ends with `ws.exe` instead
  of running on unwatched; the message says which (`a_wait_that_fails_does_not_release_the_
  child`, with a real child, on the Windows runner). Where there was no tie, the message
  says the child may still be running.
- Registering the handler and taking the rule off are both checked, and a failure of
  either is said on stderr (`the_handler_registers`,
  `releasing_reports_whether_the_rule_came_off`, `a_confirmed_exit_releases_what_was_left_
  running`).

**Best effort, by design, and documented in the code:** the child is started and then put
in the job, so in the moment between a kill of `ws.exe` leaves it running, and anything it
has already started is outside the job (closing that would take a launcher that starts the
child suspended, which is not worth what it guards); and where the terminal runs `ws.exe`
inside a job that allows none inside it, no tie is made, the wait and the interrupts still
work, and a killed `ws.exe` leaves its child as every release before 0.1.9 did.

**Not verified:** Ctrl-C itself, which stays a mandatory step of the Windows acceptance:
the Ctrl-Break tests are evidence for the handler, not a substitute for a person pressing
Ctrl-C at a real console. A test can send Ctrl-Break to one process group; Ctrl-C
goes to everything on the console, the test and cargo included, and is switched off in a
new group. The handler answers the two events in the same line of code, so the difference
is the console's, and pressing Ctrl-C at a forwarded command's prompt is a step of stage
9.1's native-host acceptance. Also not verified: a terminal that runs `ws.exe` inside a job
of its own that forbids nesting (the tie is then not made, and the wait still works).

**Per-call cost, measured for the wrappers' sake.** Today each shell's `ws` asks `mise which
python3` on every call (67 ms here) and then starts the Python. Through the pointer a native
command starts neither mise nor the Python; a forwarded one asks mise once inside the
binary, as the wrapper does today. Nothing in 0.1.9 changes that lookup.

## Stage 9.1: the shells' `ws` starts the binary; the bridge for shells already open

Repository-only, on top of 0.1.9 (stage 9.1a): nothing under `crates/ws` changes here. No
Python implementation is deleted; that is stage 9.2.

**Compatibility, established first.** Before any wrapper was changed, the released 0.1.8's
`check-repo` was run on a tree with the zsh and bash wrappers switched: it accepts a wrapper
that runs the pointer by its absolute path. The real-checkout test's copy list already holds
every file this stage changes that the gate reads (the two rc files, the two Windows
profiles, `scripts/ws`). So the wrapper switch needs no release; the only release stage 9.1
needs is 0.1.9, for the Windows forwarder. The finished tree passes 0.1.8's gate and the
0.1.9 build's.

**The wrappers.** In zsh, bash, Nushell and PowerShell, `ws` starts
`~/.local/bin/ws` (`%LOCALAPPDATA%\workstation\bin\ws.exe`) by that path: no PATH lookup,
no shim, no `mise which`, no interpreter in between. They keep what only a shell can do: the
handed-back `cd`, the command put on the prompt, the exit status. With no pointer they print
one line naming the update and return 127; nothing falls back to the Python. The two
completion files and both Windows completers ask the same path. `python-cli` stays for the
`py` alias only.

Per call, measured here: the old wrapper asked `mise which python3` (67 ms) and started the
Python for every command. Now a native command starts neither; a forwarded one asks mise
once, inside the binary, as before.

**The bridge.** `ws.py` run by something other than the binary (a shell opened before this
update still has the old function in memory) sends every ported command (`core.PORTED`,
held equal to the binary's `NATIVE` by `check_ws` and by a test) to the pointer, and fails
with the update command and 127 when there is none. It never runs its own copy of one.
Started by the binary, it hands back exactly what that binary listed, as before. Hand-offs
are counted on both sides and stop at eight. The Python's own copies are reachable only with
`WS_PYTHON_COPY=1`, which the tests of those copies and the differential comparison set,
and which is ignored under a binary.

| What | Test |
|---|---|
| New wrapper: `cd` with spaces, prompt insert (zsh buffer; bash editable line under a pty), exit status, `wsa` is `ws apply` with its arguments | `test_zsh`, `test_bash_cd_and_status`, `test_bash_insert_is_an_editable_line`, `test_wsa_is_ws_apply` (as before, now through the pointer) |
| It starts the pointer by its path and asks mise nothing | `test_the_wrapper_starts_the_pointer_and_asks_mise_nothing`; PowerShell `test_the_wrapper_starts_the_copy_by_its_path_and_asks_mise_nothing`; Nushell in `test-config-nu.sh` |
| No pointer: one line, 127, the Python not run; a dangling link the same | `test_a_missing_pointer_says_the_command_and_returns_127`; PowerShell `test_a_missing_copy_says_the_command_and_returns_127`; Nushell (127, and the def stops there) |
| A project directory with its own mise config and its own `ws` on PATH changes nothing | `test_ws_from_a_project_directory_uses_the_pointer` |
| A shell already open follows the pointer when it moves | `test_a_shell_opened_before_an_upgrade_uses_the_new_binary` |
| `ssh host ws …` with no rc file finds `ws` on PATH (it is the pointer) | `test_ssh_without_a_login_shell_finds_ws` |
| Completion asks the pointer | `test_completion_asks_the_pointer`; PowerShell `test_completion`; Nushell `ws-complete` |
| Old wrapper (`tests/old_wrappers`, the functions as they were at `c33afb2`): a ported command runs in the binary, once; its exit status and its `cd` come back through the Python unchanged | `test_an_old_wrapper_runs_a_ported_command_in_the_binary`; PowerShell `test_the_old_function_still_reaches_the_binary` |
| Every ported command, by name, goes to the binary and none to its Python copy; the list is the binary's | `test_every_ported_command_goes_to_the_binary_and_none_to_its_python_copy` |
| Old wrapper: a forwarded command stays in the Python, with or without a binary | `test_an_old_wrapper_runs_a_forwarded_command_in_python` |
| Old wrapper with no binary: the update command, 127 | `test_an_old_wrapper_with_no_binary_says_the_command` |
| Old completion function still completes | `test_an_old_completion_function_still_completes` |
| A pointer that comes back to the Python is stopped at eight hand-offs (exit 70) | `test_a_pointer_that_comes_back_to_the_python_is_stopped` |
| Started by a binary, the Python sends back only what that binary listed | `test_the_binary_that_started_the_python_gets_only_what_it_listed` |
| With the real binary as the pointer: a native command runs once, in the binary, through new and old wrappers; a forwarded one reaches the Python | `RealBinary` (two tests, zsh and bash) |
| A pointer older than the checkout's pin does not read the checkout, names the update, and `ws update` still runs | `test_a_pointer_older_than_the_checkout_refuses_and_update_still_runs` |

The palette's `ws` actions end in the same `cli.main`, so they take the same road; the
palette suite runs both ways as before.

**Independent review** (both changes; the suites run both ways, the wrappers and the
bridge tried by hand in scratch homes, the Windows code type-checked and read against the
Win32 documentation). Nothing blocking: no input found for which a ported command runs the
Python's own copy, no loop the counter does not stop, the real chain never deeper than
three, arguments and statuses intact through zsh and bash, the FFI layout and signatures
right. Acted on:

- *Nothing held the order "0.1.9 pinned, then the wrappers".* `check_ws` now fails while
  `config.toml` pins less than 0.1.9 and the wrappers start the binary, so the wrapper PR
  cannot be green before the pin is on its base. (It is red on that one check until then,
  on purpose; the commit that added the check was made past the pre-commit lint for that
  reason.)
- A Windows copy that is there and cannot be started (blocked, damaged) left PowerShell's
  `$LASTEXITCODE` at the previous command's value; it is 127 now, as in zsh and bash.
- zsh's completion offered one empty candidate when there was nothing to offer; none now,
  and `_ws` is run in a test, not only read.

Left as notes: under `set -e` a failing `ws` leaves its `ws-out.*` temporary file, as the
old wrapper did; the job has no breakaway permission, so a descendant that asks to leave it
is refused while the command runs; closing the terminal mid-command ends what the command
had started so far.

Suites: Python 168 without the binary and 171 through it (PowerShell included, under pwsh
7.7 on Linux); Rust 324 on Linux; `check_ws` rewritten for the new rule.

**Not verified:**

- Nushell here: this host has no `nu`; `scripts/test-config-nu.sh` runs in CI's templates job.
- Anything in a real interactive shell on a real host, old or new: stage 9.1's acceptance.
- Windows: the wrappers against the real copy, Ctrl-C at a forwarded command's prompt, and
  what endpoint security does when every `ws` is the copy.
- **Handed to phase 2:** the bridge is `ws.py`. When the last forwarded command is ported
  and the Python goes, a shell still open from before stage 9.1 loses `ws`; phase 2's plan
  must carry a reload notice.

### 0.1.9 released and pinned; the wrapper tree on top of it (2026-12-06)

| | |
|---|---|
| Release | `ws-v0.1.9`, published 2026-12-06, immutable; both assets attested to `ws-release.yml` on `refs/heads/main` at `96e53bf` (the tag's commit, the merge of #196); `ws 0.1.9 (96e53bfd8796)` |
| Pin PR #198 | the pin line, the lock entries (checksums equal to the release's digests), the tools block; `ws 0.1.9 can operate` on AlmaLinux 8 and 9; install checks and the stage 8 `hooks` case on EL8, EL9 and Windows; full-toolbelt `linux` and `windows`; the Rust suite on both; `production-pin` |
| Merged | `50fb9b1`; on `main` after it: lint, `ws-compat`, `ws-ci`, the disk budget pass |

The wrapper change, rebased on that:

- The **released** 0.1.9's `check-repo` accepts the tree, and the deployment-order check
  passes (the pin is 0.1.9).
- Rust: 324. Python: 172 by itself; 172 through the development build; and 172 with the
  **released 0.1.9 binary** standing as the program and as the pointer, which is the old
  and new wrappers, the bridge, completion, the palette suite and the outdated-pointer
  case against the binary hosts will actually have.

### The pointer's version transition on the native hosts (the owner, 2026-12-06)

The item left open at stage 8. Each host went straight from 0.1.7 to 0.1.9; the owner
accepted that, with no need to pass through 0.1.8.

| | Linux host (RHEL 8.10) | Windows host (Windows 11, PowerShell 7) |
|---|---|---|
| Active before | `ws 0.1.7 (2dac2d5d0d28)` | `ws 0.1.7 (2dac2d5d0d28)` |
| An ordinary update | exit 0 | exit 0 |
| Pre-apply hook | 109 managed files checked, nothing to back up | 120 managed files checked, nothing to back up |
| Activation, by the update | moved the pointer | replaced the copy |
| Installed, and active, after | `ws 0.1.9 (96e53bfd8796)`, both | `ws 0.1.9 (96e53bfd8796)`, both |
| The pointer | a link that resolves to the exact mise-installed executable | a copy whose SHA-256 is the mise-installed executable's |
| `check-repo` | exit 0 | exit 0 |

This is the first replacement of an active pointer on real hosts: the link on Linux, and on
Windows a copy written over an older copy. Whether the old copy was running at the time was
not recorded, so the moved-aside path is still shown on a CI runner only. **Endpoint
security:** both executables installed and ran; no observation of what endpoint software did
was supplied, and none is claimed.

### Stage 9.1 deployed: what was verified where (2026-12-06)

Done by the agent from the WSL host, with the owner's authorisation: directly on WSL, over
the existing SSH configuration to the RHEL host, and through WSL interoperability to
PowerShell 7 and Nushell on the Windows host (confirmed first to run as the Windows account
with Windows profile paths, not WSL's configuration). No software installed, no
configuration changed, no privilege asked for.

**What the three hosts allowed.**

- **RHEL 8.10 and Windows 11 had already been updated** to the stage 9.1 revision when the
  agent reached them (each checkout's reflog shows the pull, `50fb9b1` to `afb1ac4`, minutes
  earlier). No shell of the agent's could predate the update there. Shells that did survive
  it exist on both (the owner's open terminals); the agent did not type into them. The
  old-shell rows for those hosts are the owner's to fill.
- **The WSL host's real checkout was left alone at first**: it was 27 commits behind with an
  uncommitted change of the owner's to `.gitignore`, and the agent took the pull to be
  blocked by it. So the first survived-shell evidence came from a scratch home on the WSL
  host (the method below).
- **Then the WSL host was deployed for real**, with the owner's authorisation (the section
  after the table), and the same evidence was repeated on the actual host. The table's WSL
  column is that run; where the scratch home showed something the real host did not need
  to, it says so.

**Method for the surviving shells (WSL, isolated).** A scratch home whose checkout was at
`50fb9b1` (0.1.9 pinned, the old wrappers), its dotfiles applied by a real `mise bootstrap
--only dotfiles` with the real released 0.1.9 (installed by the pre-apply hook itself), its
pointer activated. A real `zsh -i` and a real `bash -i` were started there, each reading
commands from a named pipe, having loaded that home's old rc file; their `ws` bodies named
`ws.py`. They were left running. The real update entry was then run in that home (`mise run
update -- --only dotfiles`: the pull to `afb1ac4`, the pulled copy re-run, miserc, the
bootstrap; exit 0; the pre-apply hook's line present). The same two processes were then
given the acceptance, and two new shells were opened. These are shells that survived an
update, not new shells given an old function; they have no terminal, and the home is not a
real one.

**Results.** A = verified on the actual host; I = verified in the isolated scratch home on
the WSL host; T = verified by the automated tests in CI (real zsh, bash, PowerShell and
Nushell, with stand-ins or the real binary); – = not verified.

| Requirement | WSL | RHEL 8.10 | Windows 11 |
|---|---|---|---|
| Revision before and after the update | A: `c14b3dd` (before the ws program existed) to `afb1ac4`, in one update | A: `50fb9b1` to `afb1ac4` (the owner's pull, from the reflog); the agent's own run was already at `afb1ac4` | A: the same |
| The update's exit status | A: 0 | A: 0 (the agent's run) | A: 0 (the agent's run) |
| Pre-apply hook ran | A: it installed 0.1.9 itself (the host had never had it), then 109 files checked, nothing to back up | A: 109 files checked | A: 120 files checked |
| Installed and active: `ws 0.1.9 (96e53bfd8796)` | A | A | A |
| The pointer is the mise-installed executable | A: created by this update; the link resolves to it | A: the link resolves to it | A: the copy has its SHA-256; nothing of an activation left beside it |
| `check-repo` | A: exit 0 | A: exit 0 | A: exit 0 |
| Activation idempotent | A: already active, exit 0 | A: already active, exit 0 | A: already active, exit 0 |
| **Old shell**: body still names `ws.py` | A: a zsh and a bash started on the real home before the update and still running after it (also I, in the scratch home) | – (the owner's terminals) | – (the owner's terminals) |
| Old shell: `ws status --json`, `ws reconcile --list`, through the bridge to the binary | A: exit 0 each | T; – on the host | T (PowerShell); – on the host |
| Old shell: `ws help`, `ws complete`, `ws open --cd` (forwarded; the directory handed back) | A | T; – on the host | T; – on the host |
| Old shell: a usage error's status (2) and an argument with spaces, through the Python and back | A | T | T |
| **New shell**: body names the pointer's path and no `ws.py` | A: zsh, bash (login, interactive) | A: zsh, bash (login, interactive) | A: PowerShell 7 with the profile; Nushell (its `ws` names no `ws.py` and calls `ws-bin`) |
| New shell: `ws status --json`, `ws reconcile --list` | A: exit 0; 47 entries, all applied; nothing to reconcile (109 files) | A: exit 0; 47 entries, all applied; nothing to reconcile (109 files) | A: PowerShell and Nushell; 47 entries, all applied; nothing to reconcile (120 files) |
| New shell: `ws help`, `ws complete re` | A | A | A |
| New shell: `ws open --cd`, the shell changes directory | A | A | A: PowerShell and Nushell |
| New shell: a usage error is exit 2; an argument with spaces arrives whole | A | A | A (Nushell: the def ends with 2) |
| `wsa`, run only after status and reconcile succeeded, the status parsed, every entry was applied and there was nothing to reconcile | A: run in the two old shells and the two new ones, exit 0 | A: run in new zsh and bash, exit 0 | A: run in new PowerShell, exit 0 |
| Tab completion in a real interactive shell | A: zsh and bash on a pty offer `reconcile`, `record`, `resume` | A: zsh and bash on a pty offer `reconcile`, `record`, `resume` | A: PowerShell's registered completer answers; the key itself was not pressed |
| A picker cancelled (the palette, opened and closed with Esc) | A: zsh and bash on a pty; the prompt returns, exit 0, no `ws.py` left | A: zsh and bash on a pty; the prompt returns, exit 0, no `ws.py` left | – |
| Ctrl-C at the palette | A: zsh and bash on a pty; the prompt returns once, nothing stray, no `ws.py` left | A: zsh and bash on a pty; the prompt returns once, nothing stray, no `ws.py` left. (On Linux the binary has become the Python by then: the easy case) | **– : mandatory, and the owner's.** Not attempted: a key sent from WSL or to a non-interactive PowerShell is not a native console's Ctrl-C |
| Endpoint security | not observable | not observable from a session: every command ran and none was refused; whether any was inspected is not known | the same: the update, the copy and every `ws` ran without a refusal the agent could see; nothing more is claimed |

`ws reconcile`'s own picker was not opened on any host: there was nothing to reconcile, so
nothing to pick. The palette is the same fzf path.

Noticed and left alone: on Windows `TabExpansion2 'ws re'` returns every subcommand,
`reconcile` first, where `ws complete re` returns the three that match. It is how the
completer is handed its words when run this way, and the same code as before this stage but
for the program it starts; whether the key press filters is for a real console to say.

**The WSL host, deployed for real.** Why its pull refused, precisely: not because upstream
touches `.gitignore` (it does not, and nothing it adds collides with the untracked `.ignore`
or the ignored `graft/`), but because this account's git has `pull.rebase = true`, and a
rebasing pull refuses to start with any unstaged change in the tree, wherever it is. (The
agent had first said the pull would overwrite the file. That was a misreading of a diff
summary, and it was wrong.) What was done:

1. An independent copy of both files, the patch and their SHA-256 outside the checkout.
2. A real `zsh -i` and `bash -i` started on the real home, old `ws` in both, kept running.
3. `git stash push -- .gitignore`: that one path and nothing else. `.ignore` stayed where
   it was, untracked.
4. The update, without the system steps (`--skip packages,files`: sudo asks for a password
   here and none was asked for): exit 0, `c14b3dd` to `afb1ac4`. A host that had never had
   the ws program went from the last revision before it to stage 9.1 in one update: the
   old `tasks/update` pulled and re-ran the pulled copy; the pre-apply hook installed 0.1.9
   itself and ran it; activation made the pointer.
5. `git stash pop`: clean. Both files' SHA-256 equal the copies taken in step 1, and the
   tree's status is what it was (` M .gitignore`, `?? .ignore`).
6. The acceptance in the two shells that had been running since before the update, in two
   new ones, and on a pty.

The acceptance run in each shell is kept as `docs/superpowers/acceptance/stage9.1-accept.sh`
(sourced into zsh or bash) and `stage9.1-accept.ps1`: `wsa` is inside a condition there,
not under a comment, and each leaves the caller's directory and settings as it found them.

### Stage 9.1 accepted (the owner, 2026-12-06)

The owner accepted the WSL deployment, the preservation of the local changes there, the
corrected acceptance scripts and the host results reported above, and confirmed that the
manual checks left to them passed:

- Ctrl-C at a native Windows console, during a forwarded command;
- the shells that were open before the update (the old `ws` function still in memory);
- interactive completion.

That confirmation is recorded as given. No command output, exit status, process id or
endpoint-security observation accompanied it, and none is added here. Endpoint protection on
the corporate hosts stays as it was qualified before: both executables installed and ran;
nobody reported watching what the protection did.

**Stage 9.1 is complete.**

**Outstanding, and not part of the migration:** the WSL update was run with
`--skip packages,files`, because sudo asks for a password there and none was asked for. The
system steps (the dnf batch, `/etc/wsl.conf`) have therefore not been applied on that host
since `c14b3dd`. That is a provisioning task for the owner (an ordinary `mise -C ~ run update`
at a terminal where sudo can ask), separate from the acceptance of the Rust migration. The
live checkout there is also behind `main` by the documentation commits since #197.

## Stage 9.2: the ported commands' Python is deleted (release 0.1.10, tests only)

### The audit, before anything was deleted

**What imports what.** Every Python file under `scripts/ws` was parsed (imports inside
functions included) for the six modules to be deleted: `apply`, `reconcile`, `baseline`,
`dotfiles`, `diffs`, `commands`. Outside those six and their own tests, the importers were
exactly the ones the plan listed, all in `cli.py`: the `baseline` function (the hook), the
`edit/diff/status/record/update` branch, the `reconcile` and `apply` branches, and
`snapshot_words`. One dynamic import exists (`import_module(f".{cmd}")` in `cli.py`); it is
given `runs`, `bench`, `resume` or `backup`, never a deleted name. `resume.py` imports
`cli._open_parser`, which stays. Nothing in `palette.py`, `workspace.py`, `runs.py`,
`catalog.py` or `ui.py` imported a deleted module: palette `ws` actions call `cli.main`, health
fixes and the dotfile-target picker call mise and `dispatch`, and the fzf preview callbacks
re-enter through `core.self_argv` (the binary, when one started the Python).

This is now a test, `test_nothing_that_remains_needs_what_is_deleted`
(`scripts/ws/tests/test_commands.py`): the six files are absent, no remaining Python file
imports one, and the one dynamic import is the four-name one.

**What the audit of the Python did not see, and CI did.** Two shell-level fixtures stood a
script at the pointer that handed *every* command to `ws.py` "as a binary that owns none of
them would", and so had been served by the Python copies: the PowerShell fixture in
`test_commands.py` and `scripts/test-config-nu.sh`. The first was found locally (pwsh on
PATH); the second only by CI's templates job, because Nushell is not installed where the
change was made. Both now start the real binary when the suite is given one (`WS_BIN`) and
skip, counted, the checks of the dotfile commands when it is not. `ws-ci.yml` runs both
suites through the binary it builds and fails if either skips anything.

**A mistake made here, and its repair.** The first version of the PowerShell fixture linked
the pointer path to `WS_BIN`. A later test in that class writes its own stand-in at that
path, and through the link it overwrote the binary: the development build and a scratch copy
of the 0.1.9 release. Both were test artefacts and were restored (rebuilt; re-extracted from
the release archive). The installed binary of this host was never involved (its size and
time were checked). The fixture now writes a script that starts the binary; the rule is in
`docs/claude/verification.md`.

### Every deleted Python test, and the Rust test that holds its guarantee

76 Python tests were deleted. 63 have a Rust test of the same name (less `test_`); the other
13 are named below with the reason. Four guarantees were held only by the Python or by the
comparison of the two implementations; their Rust tests were written, and passed, before the
Python was removed (marked **added in this stage**). Paths are under `crates/ws/`.

| Deleted Python test (`scripts/ws/tests/`) | Rust test | Note |
|---|---|---|
| `test_apply.py` `Apply.test_a_repo_only_change_applies_without_asking` | `tests/apply.rs` `a_repo_only_change_applies_without_asking` |  |
| `test_apply.py` `Apply.test_a_local_only_edit_is_shown_and_refused_without_a_terminal` | `tests/apply.rs` `a_local_only_edit_is_shown_and_refused_without_a_terminal` |  |
| `test_apply.py` `Apply.test_both_sides_changed_asks` | `tests/apply.rs` `both_sides_changed_asks` |  |
| `test_apply.py` `Apply.test_a_missing_baseline_asks` | `tests/apply.rs` `a_missing_baseline_asks` |  |
| `test_apply.py` `Apply.test_a_corrupt_baseline_asks` | `tests/apply.rs` `a_corrupt_baseline_asks` |  |
| `test_apply.py` `Apply.test_a_mode_only_difference_applies_without_asking` | `tests/apply.rs` `a_mode_only_difference_applies_without_asking` |  |
| `test_apply.py` `Apply.test_a_missing_source_doesnt_ask` | `tests/apply.rs` `a_missing_source_doesnt_ask` |  |
| `test_apply.py` `Apply.test_a_template_differing_only_in_mode_applies` | `tests/apply.rs` `a_template_differing_only_in_mode_applies` |  |
| `test_apply.py` `Apply.test_a_template_mise_shows_no_text_diff_for_still_asks` | `tests/apply.rs` `a_template_mise_shows_no_text_diff_for_still_asks` |  |
| `test_apply.py` `Apply.test_something_of_the_wrong_kind_in_the_way_refuses` | `tests/apply.rs` `something_of_the_wrong_kind_in_the_way_stops_it` |  |
| `test_apply.py` `Apply.test_arguments_that_change_what_mise_applies_are_refused` | `tests/apply.rs` `an_argument_that_changes_what_mise_applies_is_refused`, `arguments_reach_mise_as_given` |  |
| `test_apply.py` `Apply.test_a_template_that_cant_be_rendered_still_asks` | `tests/apply.rs` `a_template_that_cant_be_rendered_still_asks` |  |
| `test_apply.py` `Apply.test_it_asks_and_does_what_it_is_told` | `tests/apply.rs` `it_asks_and_does_what_it_is_told` |  |
| `test_apply.py` `Apply.test_without_a_prompt_the_hook_backs_up` | `tests/apply.rs` `without_a_prompt_the_hook_backs_up` |  |
| `test_apply.py` `Apply.test_an_edit_while_the_prompt_waits_stops_the_apply` | `tests/apply.rs` `an_edit_while_the_prompt_waits_stops_the_apply` |  |
| `test_apply.py` `Apply.test_a_file_put_at_risk_while_the_prompt_waits_stops_it` | `tests/apply.rs` `a_file_put_at_risk_while_the_prompt_waits_stops_it` |  |
| `test_apply.py` `Apply.test_a_template_render_changed_while_the_prompt_waits_stops_it` | `tests/apply.rs` `a_template_render_changed_while_the_prompt_waits_stops_it` |  |
| `test_apply.py` `Apply.test_a_recheck_that_cant_run_stops_it` | `tests/apply.rs` `a_recheck_that_cant_run_stops_it` |  |
| `test_apply.py` `Apply.test_a_backup_that_fails_stops_it` | `tests/apply.rs` `a_backup_that_fails_stops_it` |  |
| `test_apply.py` `Apply.test_a_wrong_config_root_always_refuses` | `tests/apply.rs` `a_wrong_config_root_always_refuses` |  |
| `test_apply.py` `Apply.test_no_config_root_skips_only_that_check` | `tests/apply.rs` `no_config_root_skips_only_that_check` |  |
| `test_apply.py` `Apply.test_a_status_that_fails_applies_with_a_warning_and_mises_exit_code` | `tests/apply.rs` `a_status_that_fails_stops_unless_overridden` | changed on purpose (design 5.4): it stops; `WS_NO_BACKUP=1` gives the old outcome, mise's status included |
| `test_apply.py` `Apply.test_an_unreadable_file_is_a_check_that_couldnt_run` | `tests/apply.rs` `an_unreadable_file_is_a_check_that_couldnt_run` |  |
| `test_backups.py` `SnapshotHook.test_nothing_to_back_up_goes_ahead` | `tests/baseline.rs` `nothing_to_back_up_goes_ahead` |  |
| `test_backups.py` `SnapshotHook.test_a_local_edit_is_backed_up` | `tests/baseline.rs` `a_local_edit_is_backed_up` |  |
| `test_backups.py` `SnapshotHook.test_a_local_edit_that_cant_be_backed_up_stops_the_apply` | `tests/baseline.rs` `a_local_edit_that_cant_be_backed_up_stops_the_apply` |  |
| `test_backups.py` `SnapshotHook.test_something_of_the_wrong_kind_in_the_way_stops_the_apply` | `tests/baseline.rs` `something_of_the_wrong_kind_in_the_way_stops_the_apply` | **added in this stage** |
| `test_backups.py` `SnapshotHook.test_a_check_that_cant_run_goes_ahead_and_says_so` | `tests/baseline.rs` `a_check_that_cant_run_stops_the_apply`, `the_override_goes_ahead_and_says_so_every_time` | changed on purpose (design 5.4): it stops |
| `test_backups.py` `SnapshotHook.test_a_caller_that_backed_up_skips_it` | `tests/baseline.rs` `a_caller_that_backed_up_skips_it` |  |
| `test_backups.py` `BackupSets.test_sets_made_at_once_never_collide` | `tests/store_processes.rs` `sets_made_at_once_never_collide` | **added in this stage** (eight processes); in one process: src/dotfiles/backup.rs sets_made_in_the_same_second_never_collide |
| `test_dotfiles.py` `Diffs.test_apply_unified_round_trips` | `src/dotfiles/diffs.rs` `apply_unified_round_trips` | **added in this stage** (400 generated edits) |
| `test_dotfiles.py` `Diffs.test_mise_style_missing_file_and_mismatch` | `src/dotfiles/diffs.rs` `mise_style_missing_file_and_mismatch` |  |
| `test_dotfiles.py` `Diffs.test_header_like_content` | `src/dotfiles/diffs.rs` `header_like_content` |  |
| `test_dotfiles.py` `Diffs.test_incomplete_patches_are_refused` | `src/dotfiles/diffs.rs` `incomplete_patches_are_refused` |  |
| `test_dotfiles.py` `Diffs.test_crlf_lines_survive` | `src/dotfiles/diffs.rs` `crlf_lines_survive` |  |
| `test_dotfiles.py` `Diffs.test_merge3` | `src/dotfiles/diffs.rs` `merge3_merges_and_counts_conflicts` |  |
| `test_dotfiles.py` `Model.test_file_entry_classes` | `src/dotfiles/model.rs` `file_entry_classes` |  |
| `test_dotfiles.py` `Model.test_directory_entry_is_per_file` | `tests/reconcile.rs` `directory_entry_is_per_file` | also src/dotfiles/model.rs |
| `test_dotfiles.py` `Model.test_apply_one_file_in_a_directory` | `tests/reconcile.rs` `apply_one_file_in_a_directory` |  |
| `test_dotfiles.py` `Model.test_removed_from_repo_and_deleted_locally` | `tests/reconcile.rs` `removed_from_repo_and_deleted_locally` | also src/dotfiles/model.rs |
| `test_dotfiles.py` `Model.test_record_never_deletes_a_source_that_was_never_deployed` | `tests/reconcile.rs` `record_never_deletes_a_source_that_was_never_deployed` |  |
| `test_dotfiles.py` `Model.test_a_baseline_key_never_leads_outside_its_entry` | `tests/reconcile.rs` `a_baseline_key_never_leads_outside_its_entry` |  |
| `test_dotfiles.py` `Model.test_conflict_markers_are_seen_in_a_crlf_file` | `src/dotfiles/diffs.rs` `merge3_merges_and_counts_conflicts` | the same three assertions; as a program: tests/reconcile.rs a_half_resolved_conflict_in_a_crlf_file_is_not_written |
| `test_dotfiles.py` `Model.test_an_editor_that_fails_aborts_the_merge` | `tests/reconcile.rs` `an_editor_that_fails_aborts_the_merge` |  |
| `test_dotfiles.py` `Model.test_merge_both_sides` | `tests/reconcile.rs` `merge_both_sides` |  |
| `test_dotfiles.py` `Model.test_merge_conflict_never_writes_markers_unattended` | `tests/reconcile.rs` `merge_conflict_never_writes_markers_unattended` |  |
| `test_dotfiles.py` `Model.test_a_file_changed_between_planning_and_execution` | `tests/reconcile.rs` `a_file_changed_between_planning_and_execution` |  |
| `test_dotfiles.py` `Model.test_every_file_a_plan_reads_is_checked` | `tests/reconcile.rs` `every_file_a_plan_reads_is_checked` |  |
| `test_dotfiles.py` `Model.test_a_file_created_while_the_prompt_waits` | `tests/reconcile.rs` `a_file_created_while_the_prompt_waits` |  |
| `test_dotfiles.py` `Model.test_a_template_changed_before_mise_applies_it` | `tests/reconcile.rs` `a_template_changed_before_mise_applies_it` |  |
| `test_dotfiles.py` `Model.test_an_edit_during_the_confirmation_is_caught` | `tests/reconcile.rs` `an_edit_during_the_confirmation_is_caught` |  |
| `test_dotfiles.py` `Model.test_the_backup_is_what_was_checked` | `tests/reconcile.rs` `the_backup_is_what_was_checked` |  |
| `test_dotfiles.py` `Model.test_template_rendered_from_mises_diff` | `tests/reconcile.rs` `template_rendered_from_mises_diff` |  |
| `test_dotfiles.py` `Model.test_template_merge_keeps_the_template` | `tests/reconcile.rs` `template_merge_keeps_the_template` |  |
| `test_dotfiles.py` `Model.test_unrenderable_template_is_said_not_guessed` | `tests/reconcile.rs` `unrenderable_template_is_said_not_guessed` |  |
| `test_dotfiles.py` `Model.test_snapshot_backs_up_only_what_an_apply_would_lose` | `tests/baseline.rs` `snapshot_backs_up_only_what_an_apply_would_lose` |  |
| `test_dotfiles.py` `Model.test_snapshot_without_a_baseline_says_so_once` | `tests/baseline.rs` `snapshot_without_a_baseline_says_so_once` |  |
| `test_dotfiles.py` `Model.test_record_hook_skips_unrendered_templates_and_forgets_dropped_entries` | `src/dotfiles/model.rs` `templates_are_judged_by_state_when_not_rendered`, `record_forgets_entries_no_longer_declared_and_files_gone_from_both_sides` |  |
| `test_dotfiles.py` `Model.test_store_for_another_home_is_read_only` | `src/dotfiles/store.rs` `store_for_another_home_is_read_only` |  |
| `test_dotfiles.py` `Model.test_store_and_backups_are_private` | `tests/reconcile.rs` `store_and_backups_are_private` | also src/dotfiles/backup.rs |
| `test_dotfiles.py` `Model.test_a_readable_store_is_tightened` | `tests/reconcile.rs` `a_readable_store_is_tightened` | also src/dotfiles/store.rs |
| `test_dotfiles.py` `Model.test_cancelled_picker_changes_nothing` | `tests/reconcile.rs` `cancelled_picker_changes_nothing` |  |
| `test_store.py` `Damage.test_a_damaged_index_is_reported_kept_and_replaced` | `src/dotfiles/store.rs` `a_damaged_index_is_reported_kept_and_replaced` |  |
| `test_store.py` `Damage.test_every_shape_ws_cant_use_counts_as_damaged` | `src/dotfiles/store.rs` `every_shape_ws_cant_use_counts_as_damaged` |  |
| `test_store.py` `Damage.test_another_format_version_is_read_only` | `src/dotfiles/store.rs` `another_format_version_is_read_only` |  |
| `test_store.py` `Damage.test_a_newer_format_written_meanwhile_is_not_overwritten` | `src/dotfiles/store.rs` `a_newer_format_written_meanwhile_is_not_overwritten` |  |
| `test_store.py` `Damage.test_an_unreadable_index_is_read_only` | `src/dotfiles/store.rs` `an_unreadable_index_is_read_only` |  |
| `test_store.py` `Damage.test_a_missing_or_altered_blob_is_no_baseline` | `src/dotfiles/store.rs` `a_missing_or_altered_blob_is_no_baseline` |  |
| `test_store.py` `Concurrency.test_two_stores_keep_each_others_updates` | `src/dotfiles/store.rs` `two_stores_keep_each_others_updates` |  |
| `test_store.py` `Concurrency.test_one_stores_cleanup_spares_anothers_unsaved_blob` | `src/dotfiles/store.rs` `one_stores_cleanup_spares_anothers_unsaved_blob` |  |
| `test_store.py` `Concurrency.test_no_lock_is_held_between_load_and_save` | `src/dotfiles/store.rs` `no_lock_is_held_between_load_and_save` |  |
| `test_store.py` `Concurrency.test_a_held_lock_makes_save_wait_then_give_up_keeping_the_changes` | `src/dotfiles/store.rs` `a_held_lock_makes_save_wait_then_give_up_keeping_the_changes` |  |
| `test_store.py` `Concurrency.test_processes_saving_at_once_lose_nothing` | `tests/store_processes.rs` `processes_saving_at_once_lose_nothing` | **added in this stage** (four processes, forty saves each) |
| `test_commands.py` `Commands.test_mise_delegation_from_another_directory` | `tests/cli.rs` `mise_delegation_from_another_directory` |  |
| `test_commands.py` `Commands.test_windows_update_is_a_mise_task` | `tests/cli.rs` `update_runs_this_hosts_mise_task` | expects `run update-windows` on Windows; Windows CI runs it |
| `test_commands.py` `NativeDispatch.test_started_directly_python_keeps_its_own_implementation` | `scripts/ws/tests/test_commands.py` `test_started_directly_a_native_command_goes_to_the_pointer` | replaced: there is no implementation to keep |

The Python tests kept from those files: the three task tests (`tasks/dotfiles-snapshot`,
`dotfiles-baseline`, `ws-activate`), now `test_hook_tasks.py`.

**The comparisons of the two implementations** (`tests/differential.rs`,
`tests/store_interop.rs`, the `against_python` modules of `tests/{apply,baseline,reconcile}.rs`)
are deleted with the implementation they compared. What they held beyond "the two agree":

| Was held by | Now held by |
|---|---|
| `store_interop.rs`: each implementation waits for the other's lock, gives up keeping its changes, mixed writers lose nothing | `tests/store_processes.rs`: the same four situations between processes of the one implementation left |
| `store_interop.rs`: backup sets from both never collide | `tests/store_processes.rs` `sets_made_at_once_never_collide` |
| `store_interop.rs`: the index is written as Python's `json.dumps(indent=1)` writes it; an index only Python can read is left alone | `src/dotfiles/store.rs` `index_is_written_as_python_writes_it`, `strings_are_escaped_as_python_escapes_them`, `an_index_python_reads_and_this_cannot_is_left_alone` (unchanged: a rollback to an older checkout still reads this index) |
| `baseline.rs` `apply_unified_agrees_with_python_on_a_corpus` | `src/dotfiles/diffs.rs` `apply_unified_round_trips` |

A check that the new process tests can fail: with the store's lock made a no-op, three of the
four fail (`updates were lost`); the lock was put back and the file compared with the original.

### What changed

- **Deleted:** `wslib/{apply,reconcile,baseline,dotfiles,diffs,commands}.py` (1,833 lines),
  `test_apply.py`, `test_dotfiles.py`, `test_store.py`, the hook and backup-set tests of
  `test_backups.py`, the two Rust comparison files and three comparison modules, the
  `WS_PYTHON_COPY` switch everywhere, and four helpers nothing else used
  (`core.home_key`, `core.fingerprint`, `core.is_executable`, `ui.pause`).
- **`cli.py`:** one hand-off. A command the binary owns goes to the binary that started the
  Python, or (a shell still running `ws.py` itself) to the pointer. A binary that did not
  list a ported command is told it is too old (127, naming the update): there is no copy to
  serve it. In practice that branch is unreachable with any released binary (every one since
  0.1.5 lists all eight, and the pointer exists only from 0.1.6).
- **Kept:** the bridge for shells opened before stage 9.1 (`core.PORTED`, `core.native`,
  `tests/old_wrappers/`), and everything the forward list needs.
- **The gate (`ws check-repo`) is unchanged.** Its state-format contract was written to read
  the index version "from the Python while it is there" and from `store.rs`; with
  `baseline.py` gone it reads `store.rs` alone. Its forwarding-target contract still finds
  `SUBCOMMANDS`, `"_preview"` and `BINARY_NATIVE` in `cli.py`.

### Does the released 0.1.9 accept the cleaned tree? Yes

Established before the deletion was committed, then by CI:

| Check | Result |
|---|---|
| `ws check-repo` of the cleaned tree by the released 0.1.9 (WSL) | "ws 0.1.9 can operate", exit 0 |
| The same on the RHEL 8.10 host and the Windows 11 host, by each host's installed 0.1.9, on a temporary copy of the tree | exit 0 on both |
| CI `pinned-binary-linux` (AlmaLinux 8 and 9) and `pinned-binary-windows`: cold install of the pinned 0.1.9, its gate, the hooks | pass |
| The whole Python suite through the released 0.1.9 (WSL; zsh, bash, fzf, pwsh and mise present) | 99 tests, 0 skipped, pass |
| `scripts/test-config-nu.sh` through the released 0.1.9 (the pinned nu 0.113.1) | 38 checks pass |

So the tree change needs no new executable to be deployed. A release is still required, by
the release rule and not by compatibility: files under `crates/ws` changed (tests and
comments only; no line of the program's own code), and that raises the version to 0.1.10.
The rule was followed, not adjusted: this PR carries the bump, merging it publishes 0.1.10,
and the pin follows in its own PR. 0.1.10 behaves as 0.1.9 does.

### Regression results

On WSL, at the final commit:

| Suite | Result |
|---|---|
| Rust, Linux: `cargo test --workspace --locked` | 305 pass (lib 112, apply 50, baseline 24, checkrepo 16, cli 22, native_hook 6, reconcile 49, store_processes 4, wsdev 16 + 6) |
| `cargo fmt --check`; `cargo clippy --all-targets -D warnings`, Linux and `x86_64-pc-windows-msvc` | clean |
| Python suite, no binary (as lint runs it) | 99 run, 12 skipped for want of a binary (and 8 more where pwsh is absent), pass |
| Python suite through the development binary | 99, 0 skipped, pass |
| Python suite through the released 0.1.9 | 99, 0 skipped, pass |
| `test-config-nu.sh`: no binary / development binary / released 0.1.9 | 27 / 38 / 38 pass |
| `mise run lint` (123 checks; upgrade matrix 81, pin scripts 132) | pass |

CI on the pull request (#200), at its head: the Rust suite on Linux and Windows, the two
suites through the built binary on Linux (99 tests and 38 checks, nothing skipped), the
pinned 0.1.9 installed cold on AlmaLinux 8, AlmaLinux 9 and Windows with its gate and hooks,
the version rule, and lint's invariants, templates and Windows jobs: all pass.

The counts fell from 324 Rust and 172 Python tests because the comparisons and the tests of
deleted code went; the table above is where each guarantee is now.

**Behaviour, by hand, with the real 0.1.9 against the cleaned tree** (a scratch home on WSL
with a real mise and a full apply; then the RHEL and Windows hosts read-only, with `WS_REPO`
pointing at a temporary copy of the tree and `WS_STATE_DIR` at a copy of the state):

| What | WSL scratch home | RHEL 8.10 | Windows 11 |
|---|---|---|---|
| Native: `status --json`, `reconcile --list`, `baseline status` | exit 0, same output as before | exit 0 | exit 0 |
| Exit status passed on: `baseline nonsense`, `reconcile --nonsense` | 2, 2 | 2 | 2 |
| Forwarded: `help`, `actions --json`, `complete re`, `complete reconcile --`, `complete edit` | as before | as before | as before |
| New wrapper: `open --cd` changes the shell's directory | yes (zsh) | not run | not run |
| Old wrapper (the pre-9.1 function): native, forwarded, `open --cd`, exit status | zsh and bash: all reach the binary; 2 passed on | `ws.py` by itself: reaches the binary; 2 passed on | the same |
| Pointer missing: new wrapper / old wrapper | 127 with the update named / 127 from `ws.py`, and `help` still works | not run | not run |
| Palette dispatch, pickers and fzf preview callbacks (pty, real fzf) | the suite's `Pickers`, through 0.1.9: pass | not run | not run |

On the real hosts nothing was deployed and nothing written outside a temporary directory,
which was removed. Not verified on them for this stage: the wrappers in a live interactive
shell against the cleaned tree (they get it with the next ordinary update).

One thing noticed and left alone, unrelated to this change: `ws actions --json | head -c 30`
on the RHEL host's Python 3.13 prints "Exception ignored on flushing sys.stdout:
BrokenPipeError". The forwarded Python catches the error but not the flush at exit.

### Independent review

A reviewer with no part in the change read the commit against the questions: does anything
still depend on what was deleted, is the dispatch right on every path, was coverage lost, are
the new tests sound, will the CI step work, are the docs true. Findings, and what was done:

| Finding | Action |
|---|---|
| `test-config-nu.sh` still relied on the Python copies (important) | already found by CI; fixed as described above |
| (After the owner's review, 2026-12-07) The step's skip checks were bare `! grep` lines, which errexit does not act on: an unexpected skip in the Python suite would have left the step green | The step's body is now `scripts/ws-suites.sh`: each suite must exit 0, print no skip, and print its result line, with an explicit failure branch for each. `scripts/test-ws-suites.sh` (lint) runs it with stand-in suites: a skip in the Python suite, a skip in the Nushell suite, Nushell absent, a failing suite piped into `tee`, a suite that says nothing, each exit 1; both whole, exit 0; and the workflow holds no `! command` line |
| The new CI step had no `pipefail`: a failing suite piped into `tee` would have been green (important) | `shell: bash` (which sets it). It had in fact been green over a failure: with the fix, the five pty tests of the pickers showed as timing out on the runner, where the distribution's fzf is older than the options the pickers use and draws nothing. Those tests had never run in CI (lint installs no fzf). The step now installs fzf at the version `config.toml` pins, and the run that followed shows fzf 0.75.0, "Ran 99 tests (0 skipped)" and "38 passed, 0 failed" |
| `apt-get install` with no index refresh to fall back on | the same fallback as `lint.yml` |
| `docs/claude/verification.md` and `test-ws.sh`'s header described the Python copies | rewritten |
| One assertion in a new test could not fail | removed |

It found no remaining dependency, no dispatch defect and no lost coverage, and confirmed
that the one fixture which links to the real binary (`RealBinary`) never writes through the
link.

### Performance: the stage 6 Python against the released 0.1.9

**Method.** hyperfine 2.0.0, no intermediate shell (`-N`), 5 warm-up runs, 40 measured (30 on
Windows), output discarded. "Python" is the tree at the stage 6 commit `e3fbee7` (the six
modules are byte-identical from there to their deletion), run by mise's interpreter given by
path. "As the old shell function ran it" adds what `python-cli` did on every call: start
mise to ask where Python is, then start it. "Rust" is the released 0.1.9 at the pointer.
Each pair ran on the same host, minutes apart, on the same home, state and mise (2026.12.0),
and each pair's output was compared first: identical bytes and exit status for every command
but `apply`, whose two streams interleave differently (same text, same exit 1).

- **WSL:** a scratch home (109 managed files, a full apply, a baseline for each). Python 3.14.8, 14 logical CPUs.
- **RHEL 8.10:** the real home, read-only, with `WS_STATE_DIR` on a copy of the state (109 files). The interpreter mise gave there is 3.13.11; 4 CPUs.
- **Windows 11:** the real home, read-only, the same way (120 files). Python 3.14.8, 14 logical CPUs.

Not measured on the two real hosts: `apply` (refusing needs an edited file in the home; on
WSL one was made in the scratch home and removed) and shell start-up. On Windows the old
function was PowerShell's, so "as the old function ran it" was not measured as one command
there; its extra cost is the `mise which` row.

Milliseconds, mean ± standard deviation.

**WSL**

| Command | Python alone | Python as the old shell function ran it | Rust (0.1.9) | Rust vs Python alone | Rust vs old function |
|---|---|---|---|---|---|
| `status --json` | 106.9 ± 10.6 | 167.0 ± 15.4 | 66.7 ± 9.4 | 1.60x | 2.50x |
| `reconcile --list` | 142.9 ± 14.5 | 210.4 ± 17.3 | 83.2 ± 16.0 | 1.72x | 2.53x |
| `baseline status` | 48.1 ± 2.3 | 106.8 ± 2.5 | 1.3 ± 0.4 | 35.70x | 79.28x |
| `baseline snapshot (nothing to back up)` | 134.7 ± 7.9 | 191.9 ± 10.4 | 67.1 ± 2.3 | 2.01x | 2.86x |
| `apply (refused: no terminal)` | 144.3 ± 11.7 | 219.7 ± 11.6 | 82.1 ± 13.3 | 1.76x | 2.68x |
| `help (forwarded)` | 53.9 ± 8.2 | 113.5 ± 9.6 | 110.2 ± 5.5 | 0.49x | 1.03x |
| `complete op (forwarded)` | 41.2 ± 3.4 | 98.5 ± 3.7 | 97.3 ± 3.5 | 0.42x | 1.01x |
| `complete reconcile -- (forwarded)` | 44.4 ± 3.8 | 106.9 ± 6.9 | 98.4 ± 5.0 | 0.45x | 1.09x |

| Part | ms |
|---|---|
| `ws --version` (the binary starting) | 0.4 ± 0.1 |
| `python -c pass` (the interpreter starting) | 8.6 ± 0.5 |
| `python -c 'import wslib.cli'` (interpreter + ws's own imports) | 37.3 ± 6.6 |
| `mise --version` (mise starting) | 9.9 ± 0.6 |
| `mise -C ~ which python3` | 56.0 ± 4.8 |
| `mise -C ~ dot status --json` | 57.8 ± 5.3 |
| `zsh -i -c exit`, run 1: old rc / new rc | 492.6 ± 35.6 / 489.2 ± 27.9 |
| `zsh -i -c exit`, run 2: old rc / new rc | 474.2 ± 16.1 / 475.8 ± 15.9 |
| `bash -i -c exit`, run 1: old rc / new rc | 339.8 ± 22.0 / 320.0 ± 20.5 |
| `bash -i -c exit`, run 2: old rc / new rc | 314.8 ± 11.9 / 318.4 ± 15.4 |

**RHEL 8.10**

| Command | Python alone | Python as the old shell function ran it | Rust (0.1.9) | Rust vs Python alone | Rust vs old function |
|---|---|---|---|---|---|
| `status --json` | 226.0 ± 22.9 | 358.6 ± 32.2 | 120.4 ± 19.1 | 1.88x | 2.98x |
| `reconcile --list` | 365.3 ± 34.1 | 506.4 ± 42.9 | 196.4 ± 25.6 | 1.86x | 2.58x |
| `baseline status` | 136.6 ± 15.5 | 265.0 ± 21.0 | 4.3 ± 0.9 | 32.01x | 62.09x |
| `baseline snapshot (nothing to back up)` | 349.9 ± 23.3 | 470.6 ± 29.4 | 178.0 ± 20.0 | 1.97x | 2.64x |
| `help (forwarded)` | 145.2 ± 13.3 | 280.0 ± 14.9 | 265.6 ± 17.4 | 0.55x | 1.05x |
| `complete op (forwarded)` | 93.7 ± 9.8 | 222.9 ± 15.1 | 220.5 ± 23.3 | 0.43x | 1.01x |
| `complete reconcile -- (forwarded)` | 89.9 ± 9.9 | 223.7 ± 22.1 | 222.9 ± 22.5 | 0.40x | 1.00x |

| Part | ms |
|---|---|
| `ws --version` (the binary starting) | 0.7 ± 0.4 |
| `python -c pass` (the interpreter starting) | 54.6 ± 8.4 |
| `python -c 'import wslib.cli'` (interpreter + ws's own imports) | 69.6 ± 8.8 |
| `mise --version` (mise starting) | 24.7 ± 7.5 |
| `mise -C ~ which python3` | 123.9 ± 16.9 |
| `mise -C ~ dot status --json` | 123.4 ± 19.2 |

**Windows 11**

| Command | Python alone | Python as the old shell function ran it | Rust (0.1.9) | Rust vs Python alone | Rust vs old function |
|---|---|---|---|---|---|
| `status --json` | 374.4 ± 22.9 | n/a | 311.1 ± 23.9 | 1.20x | not measured as one |
| `reconcile --list` | 469.3 ± 29.2 | n/a | 402.9 ± 32.8 | 1.16x | not measured as one |
| `baseline status` | 111.2 ± 8.4 | n/a | 18.8 ± 3.1 | 5.93x | not measured as one |
| `baseline snapshot (nothing to back up)` | 466.9 ± 34.9 | n/a | 391.0 ± 32.4 | 1.19x | not measured as one |
| `help (forwarded)` | 114.7 ± 9.1 | n/a | 222.7 ± 10.0 | 0.52x | not measured as one |
| `complete op (forwarded)` | 94.0 ± 5.7 | n/a | 210.5 ± 11.1 | 0.45x | not measured as one |
| `complete reconcile -- (forwarded)` | 94.2 ± 7.1 | n/a | 203.5 ± 9.1 | 0.46x | not measured as one |

| Part | ms |
|---|---|
| `ws --version` (the binary starting) | 16.6 ± 2.1 |
| `python -c pass` (the interpreter starting) | 34.9 ± 3.3 |
| `python -c 'import wslib.cli'` (interpreter + ws's own imports) | 69.2 ± 6.1 |
| `mise --version` (mise starting) | 40.2 ± 3.8 |
| `mise -C ~ which python3` | 93.6 ± 10.7 |
| `mise -C ~ dot status --json` | 278.8 ± 25.5 |

**mise starts.** Counted with a logging stand-in ahead of mise on PATH: `status --json`,
`reconcile --list`, `baseline snapshot` and `apply` start mise once in both implementations
(`dot status --json`); `baseline status` starts it in neither. The binary starts mise once
(`which python3`) for each forwarded command, exactly as the old shell function did.

**Where the time went**, from the parts (WSL figures; the other hosts in brackets where
they differ in kind):

- **mise is most of what is left.** `mise dot status --json` alone is 58 ms of the 67 ms a
  native `status --json` takes: about 9 ms is ws. On Windows it is 279 of 311 ms, which is
  why the native commands there are only 1.2 times faster than the Python alone. This share
  is the same in both implementations and no part of this migration changed it.
- **No longer asking mise where Python is:** about 56 ms per command (124 on RHEL, 94 on
  Windows). This is the difference between the two Python columns, it applies to every
  native command, and it is the largest single saving on Linux.
- **No interpreter and no imports:** about 37 ms (70 on RHEL and Windows) to start Python
  and import ws's own modules, against 0.4 ms for the binary to start (0.7 on RHEL; 17 on
  Windows, where starting any process costs that).
- **The work itself in Rust rather than Python:** what remains after those. For
  `status --json`: Python alone 107 − 58 (mise) − 37 (start and imports) leaves about 12 ms,
  against about 9 ms in Rust: small either way. `baseline status`, which runs nothing else,
  is the clean case: 48 ms to 1.3 ms.
- **Forwarded commands on Linux cost what they did.** On WSL and RHEL, through the binary,
  `help` and completion take the same time as through the old shell function (within
  noise): one `mise which`, one Python. They are about twice the Python alone, as they were
  before. Completion at the prompt is therefore unchanged there: about 100 ms on WSL, 220
  on RHEL.
- **Forwarded commands on Windows: slower than direct Python, measured; against the old
  wrapper, not measured.** The Windows table compares the binary's forwarding with Python
  started directly, and on that comparison forwarding is 1.9 to 2.2 times slower (`help`
  115 to 223 ms, `complete op` 94 to 211 ms). That is not a comparison with what a Windows
  shell did before: the old PowerShell and Nushell functions also asked mise for Python on
  every call, and that whole path was never timed. Nothing here says whether forwarded
  commands on Windows became faster, slower or stayed the same. See "Windows forwarded
  commands, measured again" below for the nearest thing to it and why it does not settle it.
- **Shell start-up is unchanged**, as expected: the rc files differ only in the text of the
  `ws` function; nothing runs at start-up. Two interleaved runs each of zsh and bash agree
  within their own spread.

Nothing here is an estimate of a change that was not made. Removing the per-call
`mise which` from forwarded commands, or the `mise dot status` from native ones, would be
optimisation beyond this migration and was not attempted.

**Windows forwarded commands, measured again (2026-12-07).** A second session on the same
host, to put a figure beside the old path. All three columns were run the same way this time
(hyperfine through `cmd`, which it calibrates and subtracts; 5 warm-ups, 30 runs, two rounds),
so they compare with each other and not with the table above; the host was also slower that
day (direct Python `help` 151 ms against 115).

- *Python direct:* the stage 6 `ws.py` by the interpreter's path.
- *A stand-in for the old wrapper:* a `.cmd` file that asks `mise -C %USERPROFILE% which
  python` and runs `ws.py` with the answer, which is what the old PowerShell function did
  per call. Its output was compared with the binary's first (identical). It is not the old
  function: `for /f` starts one more `cmd.exe` to run the lookup, which PowerShell did not,
  and PowerShell's own work around the call (a temporary file, reading it back) is absent.
- *Rust:* the released 0.1.9 at the pointer.

| Command (ms, mean ± sd; round 1, round 2) | Python direct | Stand-in for the old wrapper | Rust forwarding |
|---|---|---|---|
| `help` | 152 ± 15, 151 ± 13 | 375 ± 27, 378 ± 38 | 321 ± 26, 314 ± 23 |
| `complete op` | 147 ± 53, 130 ± 9 | 342 ± 34, 361 ± 25 | 305 ± 28, 291 ± 19 |
| `complete reconcile --` | 130 ± 10, 128 ± 12 | 381 ± 46, 361 ± 30 | 297 ± 17, 289 ± 15 |
| `mise -C ~ which python` alone | 125 ± 8 | | |

What this supports: forwarding is about 2.1 to 2.3 times slower than Python started
directly (again), and faster than this stand-in by 10 to 20 per cent. What it does not
support: a statement about the real old wrapper. The stand-in carries a process start the
old function did not have, of unknown cost on this host (where starting `ws.exe` alone takes
about 17 ms), so the old function was faster than the stand-in by some amount that was not
measured. The honest position is unchanged: on Windows the forwarded commands are slower
than direct Python by a measured factor of about two, and their change against the old
shell path is unmeasured.

### 0.1.10 released and pinned; the cleaned tree deployed (2026-12-07)

**The owner's corrections before the merge**, both made in #200: the CI step's skip checks
became explicit failure branches in `scripts/ws-suites.sh`, held by `scripts/test-ws-suites.sh`
(above, in the review table); and the statements about Windows forwarded commands were
rewritten to say what was measured (above, under Performance). The second Windows session was
accepted as supplementary, with the limitation stated there.

**The release.** #200 merged as `93854eb`. `ws-release.yml` published `ws-v0.1.10` from that
commit: not a draft, not a prerelease, and the API reports it immutable. Both assets pass
`gh attestation verify` against `ws-release.yml` in this repository. The Linux binary reports
`ws 0.1.10 (93854ebd02b7)` and is 1,704,792 bytes, the size of 0.1.9 (no program code
changed). The asset checksums are the ones the pin wrote into `mise.lock`. The pin, #201,
changed `config.toml`, `mise.lock` and the generated tool list; its `pinned-binary` jobs
installed 0.1.10 cold on AlmaLinux 8, AlmaLinux 9 and Windows and ran its gate and hooks.
It merged as `3561140` on the owner's word. On `main` at that commit: lint, ws-ci, ws-compat
and disk-budget all pass.

**Three kinds of evidence, kept apart.**

*A. On the hosts themselves* (the real home of each; the existing SSH and WSL interop; no
elevation asked for; the system steps skipped on WSL and RHEL with `--skip packages,files`):

| | WSL (AlmaLinux 9) | RHEL 8.10 | Windows 11 |
|---|---|---|---|
| Ordinary update, `afb1ac4` to `3561140` | exit 0. Only `.gitignore` stashed first (this account's `pull.rebase` refuses any unstaged change) and put back after: both local files' SHA-256 equal the independent backup, status ` M .gitignore`, `?? .ignore` as before | exit 0 (tree clean before and after) | exit 0 (tree clean before and after) |
| Pre-apply hook in that update | installed 0.1.10 itself, then "nothing to back up (109 managed file(s) checked…)" | the same line, 109 files (read from a second run: see below) | installed 0.1.10 itself, then the same line, 120 files |
| Post-apply hook, activation | "dotfile baselines updated (1)"; "active: … now names ws 0.1.10" | activation moved the pointer in the first run; the second says "already active: … names ws 0.1.10" | "dotfile baselines updated (1)"; "active: … now names ws 0.1.10" |
| Active executable | `ws 0.1.10 (93854ebd02b7)`; the link names mise's 0.1.10 install; its SHA-256 equals the release asset's binary | the same version, link and SHA-256 | the same version; the active copy's SHA-256 equals mise's installed `ws.exe`; the other launchers in that directory untouched |
| `ws check-repo` of the live checkout by the active binary | "ws 0.1.10 can operate", exit 0 | exit 0 | exit 0 |
| The six deleted modules in the checkout | absent | absent | absent |
| State | 3 backup sets before and after; 109 baselines | 5 before and after; 109 | 9 before and after; 120 |
| New shell (zsh, bash; PowerShell with the profile): the function names the pointer, not `ws.py` | yes, both | yes, both | yes |
| Native: `status --json`, `reconcile --list` | 0, 0, "Nothing to reconcile" | the same | the same |
| Exit status passed on: a usage error; an argument with spaces kept whole | 2; 1 with the argument named once | the same | the same |
| Forwarded: `help`, `complete re` | 0; `reconcile record resume` | the same | the same |
| Directory hand-back: `open --cd` | the shell moved | the shell moved | the session moved |
| `wsa`, run only because status and reconcile both succeeded, every entry was applied and nothing was to reconcile | run, exit 0, in both shells | run, exit 0, in both shells | run, exit 0 |
| The pre-9.1 function (the fixture, loaded into a fresh shell on the real home): native, exit status, `help`, `complete`, `open --cd` | zsh and bash: all through `ws.py` to the binary; 2 passed on; the shell moved | zsh: the same | PowerShell: the same; no `ws.py` process left |
| Interactive, on a pty | zsh and bash: `ws re<Tab>` offers `reconcile record resume`; the palette opens and Esc returns the prompt with exit 0 | not run | not run |

Three things about table A, as they happened:

- **RHEL's first update printed nothing after the pull.** The pulled copy of the update
  re-ran itself, and from there its output did not reach the capturing session; the host's
  state showed it had finished (the tree at `3561140`, 0.1.10 installed, the pointer moved).
  The update was run a second time, with nothing to pull, to read the hooks' own lines:
  exit 0. The RHEL hook lines in the table are from that second run; that the first run's
  pre-apply hook installed 0.1.10 is inferred from the state, not read from output.
- **The palette's dispatch was not exercised on a host.** An attempt to drive it on the WSL
  pty picked the wrong action: the search words matched "record changed dotfiles", a change
  action, and the palette asked "Run it? [y/N]" before doing anything. It was not answered
  yes and nothing ran (the checkout and the state were checked afterwards). No further
  attempt was made on a real home; dispatch is covered in B.
- **A first run of the old PowerShell function tested nothing.** The fixture has no `.ps1`
  extension, so dot-sourcing it defined no function and `ws` resolved to mise's shim. It
  showed as a directory that did not change. Copied to a `.ps1` name and loaded, the
  function is the old one (its body names `ws.py`) and behaves as the table says.

Not repeated, by the owner's decision: the whole stage 9.1 suite, and Ctrl-C at a native
Windows console (the process supervision is the code of 0.1.9, unchanged). Endpoint
protection: 0.1.10 installed and ran on both corporate hosts; what the protection did was
not observed.

*B. Isolated* (a scratch home on WSL with a real mise and a full apply, and the suites'
own scratch homes; the released 0.1.10 binary):

| | Result |
|---|---|
| The Python suite and the Nushell checks at `3561140` through the released 0.1.10 (`scripts/ws-suites.sh`) | 99 tests and 38 checks, nothing skipped, pass. These include the palette on a pty with the real fzf (a change asks first and runs on yes; Esc runs nothing), the reconcile picker and its previews, the wrappers new and old, and a pointer that leads back to the Python being stopped |
| A pointer older than the checkout's pin (0.1.9 at the pointer, the tree pinning 0.1.10), new and old function | "ws: ws 0.1.9 is older than this checkout's pin 0.1.10: run mise -C ~ run update", exit 1; `ws update` still starts; `help` still works |
| No pointer, new function | "…/.local/bin/ws is missing or cannot run: mise -C ~ run update puts it back", exit 127 |
| No pointer, old function | "ws status is the ws program's now, and …/.local/bin/ws is missing: mise -C ~ run update puts it back", exit 127; `help` still works |
| Recovery by the update's own steps | the pre-apply task installed 0.1.10 and ran it; `ws-activate` reported "now names ws 0.1.10"; the next `ws reconcile --list` exit 0 |

*C. Automated CI*, at `3561140`: the Rust suite on Linux and Windows; both suites through
the built binary on Linux with nothing skipped; the pinned 0.1.10 installed cold on
AlmaLinux 8, AlmaLinux 9 and Windows with its gate and hooks; the upgrade matrices; lint.

**Still outstanding, none of it blocking:** the system steps of the update on WSL (as
before) and now also on RHEL for this update (both skipped because no elevation was asked
for; an ordinary update by the owner at a terminal applies them); the palette's dispatch
and interactive completion on RHEL and Windows against the cleaned tree were not exercised
on the hosts.
