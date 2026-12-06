# ws Phase 1: production-readiness assessment

Written at stage 7.1, before any production activation, and updated at stage 7.2 (the
first pin, 0.1.6, merged 2026-12-05: see "Where it stands" at the end). "Production" here means two steps
that have not happened: the first pin merged to `main` (stage 7.2, which puts the binary on
every host and changes nothing a person types), and the hooks, launchers and wrappers
switching to it (stages 8 and 9). This says where each thing stands. The evidence for every
"verified" line is in `2026-12-04-ws-phase1-evidence.md` under the stage named.

## What is in the binary

Native: `edit`, `diff`, `status`, `record`, `update` (handed to mise), `baseline` (the two
bootstrap hooks and the store's status), `apply`, `reconcile` with its picker, `check-repo`,
`activate`. Forwarded to the Python: `actions`, `backup`, `bench`, `complete`, `debug`,
`health`, `help`, `open`, `resume`, `runs`, `services`, the palette, `_preview`.

Released so far: 0.1.0 to 0.1.6, each built by CI, published as an immutable release with
attested assets, and installed in CI on AlmaLinux 8, AlmaLinux 9 and Windows from the pin.

## Verified

| Area | What was shown | Stage |
|---|---|---|
| Distribution | Build, immutable release, attestation, mise install under `locked = true`, a tampered asset refused, a failed publication leaving no tag and no pin change, re-run recovery | phase 0; every release since |
| Real hosts | The phase-0 binary installed and ran on a native RHEL 8.10 host with a directory (SSSD) account and on a native Windows host (PowerShell 5.1), by the owner | phase 0 |
| Version skew | The binary tells the Python which commands are its own at run time; an older binary is served by the Python; a released binary older than the checkout's pin refuses repo-processing commands and names the recovery command | 2 |
| Store compatibility | The baseline index is written byte for byte as the Python writes it; the lock excludes the Python's on Linux and Windows; mixed writers lose nothing; an index only the Python can read is left alone | 3 |
| Backups | Private (0600/0700), never two files in one copy, a manifest write that fails is an error, paths that cannot be recorded are refused | 3 |
| Pre-apply hook | Fails closed: a file that cannot be backed up, or a check that cannot run, stops the apply (exit 3); `WS_NO_BACKUP=1` is the stated way past; exit status decided before anything is printed | 4 |
| `apply` | Asks before a local edit is lost; three checks (before the question, after the answer, after the backup); backs up the bytes checked; tells mise a backup exists only when every one was saved; refuses arguments that change what mise applies; equal to the Python on 16 scenarios where nobody can be asked | 5 |
| `reconcile` | Every flag equal to the Python on ten scenarios (output, store, files, what mise was asked to do); plans rechecked before and after their backups; both sides backed up; never a render over a `.tera`, never conflict markers unattended; the real fzf and the real mise through the binary | 6 |
| Compatibility gate | Seven contracts; 140 trees each broken in one way and reported as exactly that; command text read by a real reader, not by words; the pre-apply hook never judged: its line and its task compared with the forms the binary carries, a script byte for byte as a whole file, with no config table laid over it; what surrounds the hooks held to lists of what is allowed (config files, top-level tables, `[settings]`, `[env]`); no dotfile entry may write what mise reads on a host; today's tree and the native form both pass; the real checkout passes with and without a pin | 7.1 |
| The stage 8 hook wrapper (Linux) | Finds the pinned binary through mise, never through the pointer; installs it if missing; anything but success stops the bootstrap. Shown under the real pinned mise: eight ways of failing or not starting each leave the file untouched; a stale pointer is ignored; a cold start with the real release installs it and runs; and eleven changes the gate refuses are each shown to defeat the hook for real | 7.1 |
| The gate cannot be skipped quietly | A tree that drops a pin its base had fails the compatibility jobs instead of skipping them, as does an unpinned tree on a base that approved production; the one unpinned, approved tree that passes is the approval itself, on a base with neither (so the approval can merge before the first pin); the pin in another spelling, backend, case or file, or behind a TOML escape, fails them at any time | 7.1 |
| One pin parser | Every guard reads the pin as TOML, as mise does; the gate also holds it to the line the scripts read | 7.1 |
| Pointer | Only the exact pinned release; atomic; idempotent; one activation at a time on both OSes, with a bounded wait; never over a file or link it did not write (the link on Linux; on Windows, since 0.1.7, a copy of the binary known by its hash); an interrupted activation is finished by the next | 7.1 |
| Independent review | Stages 5, 6 and 7.1 each reviewed by a reviewer with no part in writing them, running the binary; every important finding fixed with a regression test. Stage 7.1 was reviewed three times and the third confirmed twice: the second pass replaced "recognised shapes" with exact forms for the pre-apply hook; the third, of those forms and the amended activation, found the comparison ignored the interpreter line and directives; its confirmation pass found four more ways round, which is what replaced every list of refused things with whole-file comparison and lists of allowed things; the second confirmed those closed and found two deliberate routes (a dotfile entry writing into mise's own config; a tool shipping a `bash`), both closed. The activation and the wrapper were found sound by running them | 5, 6, 7.1 |

Test counts at this stage: 319 Rust tests in the workspace; 149 Python tests, run both
directly and through the binary; 87 checks of the pin scripts.

## Remaining limitations (accepted, documented, not planned to change in phase 1)

- **mise's surface is open-ended, so the gate allows by name.** Three reviews each found a
  way round a list of refused things. The gate no longer keeps such lists for the pre-apply
  hook: the task script is the known file or it is not, and a config may have only the
  tables, settings and environment variables this binary names. What remains open is
  inside what is allowed (a `[tools]` entry's own options, a `[vars]` value a template
  uses, `min_version`) and a later mise reading something new from those; none is known to
  reach a hook. `what_the_gate_refuses_really_does_defeat_the_hook` holds eleven real defeats.
- **A tool that impersonates mise.** The wrapper names bash by its path, but finds `mise`
  through the PATH mise gives a task, which has every installed tool's directory on it;
  mise offers a task no path to itself. A `[tools]` entry whose package ships an
  executable named `mise` could answer for it. Tools are pins with locked checksums,
  reviewed when added; the gate does not look inside them.
- **The tree's own code is trusted.** Other bootstrap hooks and tasks run in a full
  bootstrap and can do anything a script can. The gate holds the pre-apply hook, what
  surrounds it and where dotfiles write; it is not a sandbox for the checkout.
- **A host's own state is outside the gate.** A config outside the checkout
  (`~/mise.toml`, `~/.config/mise.toml`, a system config) or the environment of the shell
  that starts a bootstrap can replace or skip a hook's task (measured for the first two).
  The gate checks the tree; it cannot check a host.
- **A pull request runs its own gate scripts.** A change to `scripts/ws-*` or
  `.github/workflows/ws-*` can weaken the gate for that pull request; review and branch
  protection are what cover that, not the gate.
- **What the gate reads and what it does not.** The pre-apply hook is compared exactly.
  Everything else that involves command text (which `ws` commands the tree runs, whether
  the post-apply hook reaches `ws baseline record`) is read by a reader that can miss a
  command and never invents one. A `ws` command reached through a variable, or built at run
  time, is not seen. Completions and scripts outside `tasks/` are not read.

- **The last race.** After the final check, nothing looks again before the write: for
  `ws apply` that is mise's start-up and its hooks; for `reconcile` the writes themselves,
  or mise's start-up for an entry mise applies. A file saved in that window is overwritten,
  with the bytes of the last check in the backup when it was already at risk. Not measured.
- **A render nobody can see.** A template mise can show no text diff for (a live file that
  is not valid UTF-8) is asked about without a diff; a variable changing under it while the
  prompt waits is not detectable. The question says a yes covers whatever mise writes.
- **Power loss.** Each file is whole or absent when a process dies. Across a power cut the
  index, blobs and directory entries are not made consistent as a group, and the newest
  write may not survive. The one ordering kept: a blob is flushed before the index that
  names it.
- **Ctrl-C at a prompt** ends the binary by the signal (the shell sees 130), where the
  Python printed "nothing applied" and exited 1. Nothing is applied either way.
- **Unix-only tests.** The picker, pty, editor and Python-comparison tests do not run on
  Windows; the rest do, in CI.
- **Deliberate differences from the Python** are listed stage by stage in the evidence file.
  The ones a person would notice: a check that cannot run stops an apply; `ws apply`
  refuses a list of mise options and bare words; a live path of the wrong kind stops apply
  and reconcile; a symbolic link is never replaced by a file; a record never deletes a
  source that was never deployed. Most are also in the Python now.

## Deferred work (known, scheduled, none of it needed for the first pin)

| Item | When |
|---|---|
| Hooks call the binary; the task wrapper maps any non-zero to 3; `ws activate` in `post-tools` | stage 8 |
| README recovery section names `WS_NO_BACKUP=1`; `CLAUDE.md` lines that describe the Python's behaviour | stage 8 |
| Shell wrappers call the pointer; old-wrapper bridge tests; a shell opened before the switch | stage 9 |
| An older binary meeting a tree whose ported Python is gone: a clear failure and a working recovery path | before stage 9's deletion |
| Windows: the forwarder waits for the Python instead of replacing itself, so Ctrl-C at a Python prompt can return the shell slightly early | before stage 9 |
| A shell-reload notice when wrappers change | phase 2 |
| `_preview` and the palette native (each preview is a forwarded call today) | phase 2 |
| `ws update` owning the update, and writing the pointer itself | phase 4 |
| **Design follow-up (owner, at the merge of stage 7.1):** reconsider the cost of the gate's allow-lists and exact hook-file comparison, under which an unrelated config change (an `[env]` variable, a mise setting, a top-level table, a comment in the pre-apply script) needs a ws release first. Approved as they are for phase 1. The gate is a compatibility check between a binary and a checkout; it is not meant to become a general-purpose security sandbox or shell verifier | phase 4 |

## Not verified

- The live promotion of the pin PR. That the pin job answers `promote` for an unchanged
  release once production is approved is tested logic (`scripts/test-ws-pin.sh`: "same
  release, approved since"); marking the PR ready, retitling it and `production-pin`
  passing on it happen for the first time in stage 7.2, after the owner's approval.
- Any native command on a real EL8 or Windows host. Since phase 0, real-host evidence is
  only of the placeholder binary; everything since is CI (AlmaLinux 8/9 containers, a
  Windows runner) and this WSL host.
- `ws activate` from a real mise install directory, on any host.
- Anything on Windows by hand: endpoint-security behaviour with the larger binary, the
  pointer outside CI, the picker.
- How long the windows named under "the last race" are.

## Blockers

**Decided by the owner at the merge of stage 7.1:** the strict allow-lists and exact
hook-file comparison stand for phase 1, with their maintenance cost to be reconsidered in
phase 4 (see "Deferred work"). The question as it was put:

**A decision for the owner, from this stage's last review.** The gate now allows config
content by name. With 0.1.6 pinned, a PR that adds an environment variable under `[env]`,
a mise setting other than `locked`, a new top-level table, or changes one byte of
`tasks/dotfiles-snapshot` (a comment included) fails the compatibility job until a ws
release allows it. That is the design's two-step rule applied more widely than the design
foresaw. It is the only rule three review passes have not got round, and I recommend it;
the alternative is to go back to refusing known-bad names for `[env]` and `[settings]`
and accept that such a list is one short until someone finds the next. Nothing in the tree
needs a new one today.

**For stage 7.2 (merging the first pin): none.** Stage 7's acceptance, as the plan lists
it, on the pin PR for 0.1.6 (#175, head `e120b43`, a draft):

| Acceptance item | Result |
|---|---|
| Release | `ws-v0.1.6` published 2026-12-05, immutable, both assets attested to `ws-release.yml` on `refs/heads/main` at `c4e46ba` (the tag's commit); the binary says `ws 0.1.6 (c4e46ba264fc)` |
| The gate on the pin PR | The released binary's own `check-repo` on the tree that pins it: `ws 0.1.6 can operate` on AlmaLinux 8 and AlmaLinux 9; on Windows the cold-install check, which fails if `check-repo` does, passed. The first run of the real gate from a release |
| Install checks | `pinned-binary-linux (almalinux:8)`, `(almalinux:9)`, `pinned-binary-windows` (Windows PowerShell 5.1): pass |
| Full toolbelt | `linux` and `windows`: pass, each installing `github:ArrushC/workstation@0.1.6` with the rest |
| `check-repo` fails each contract's fixture, passes the real checkout | 140 broken trees; the real checkout with and without a pin |
| Differential harness and oracle | Green for every ported command (Rust 319, Python 149 both ways, on the release's own test job) |
| Forward list | As stated after stage 6 |
| `production-pin` on #175 | Fails, as designed while `PRODUCTION=0` |

(The first attempt at this release stopped at the release workflow's own test job, which
lacked mise; nothing was published. Fixed in #188, which is the commit the release is
built from.)

**Owner actions for stage 7.2, in order:**

1. Approve the first production pin, explicitly.
2. Merge the PR that then sets `PRODUCTION=1` in `scripts/ws-pin.sh` and adds
   `github:ArrushC/workstation` to the bumper's `EXCLUDE`. From this merge until step 4,
   every other pull request's compatibility job fails by design: keep the interval short
   and merge nothing else in it.
3. The pin job is started by hand (nothing was released, so nothing starts it): it should
   answer `promote`, mark #175 ready and retitle it, and `production-pin` should pass. This
   is the first live run of that transition; it is recorded when it happens.
4. Merge #175.
5. `ws update` on each host as usual, then the read-only checks (the plan's list): the
   tool installed, `<mise where>/ws --version` equal to the pin, `ws check-repo
   ~/.config/mise` passing, and with `WS_STATE_DIR` set to a scratch directory `ws status
   --json`, `ws reconcile --list` and `ws baseline status` against the real home. WSL in
   scratch form by the agent; the EL8 host and Windows by the owner, noting glibc, account
   type, PowerShell version and anything endpoint security says.

Merging the first pin changes no behaviour: nothing in the tree runs the binary until
stage 8. The step that changes behaviour is stage 8, and its own acceptance (hooks through
the binary on real hosts) is not part of this assessment.

**For stage 8, required first** (both are in 0.1.7; see the end of this file):

1. **The Windows hook wrapper.** Done in 0.1.7: a task that runs a PowerShell script which
   finds the pinned binary through mise and fails closed, tried under real mise on a
   Windows runner.
2. **Windows profile paths outside ASCII** (the owner's requirement). Done in 0.1.7: the
   pointer is a copy of the binary and stores no path.
3. Stage 8 itself must still be shown on the real hosts, the Windows one above all: nothing
   of 0.1.7 has run on a real Windows host.

## Where it stands after stage 7.2

- **Done:** production pins approved (#190); the pin PR promoted live and merged (#175,
  `762ce8b`); `main` pins the immutable, attested `ws-v0.1.6`, and the compatibility
  workflow passes on it. The released binary installs through mise and runs its gate and
  its read-only commands on the WSL host in scratch form.
- **Found by doing it:** the `production-pin` check could read a merge older than the
  approval (fixed on the check's side), and the pin itself broke a Rust test that nothing
  ran (both repaired in 0.1.7, with the CI trigger that would have run it).
- **The native hosts** (by the owner, 2026-12-06): `ws 0.1.6` installed through the pin on
  Red Hat Enterprise Linux 8.10 (glibc 2.28, a directory-backed account) and on Windows 11
  (PowerShell 7.7.0); `check-repo` passed and the read-only commands ran on both. Endpoint
  security was not recorded on either, and nothing is claimed about it.
- **Nothing runs the binary.** Hooks and wrappers are the Python's; no pointer exists.
- **Before stage 8, mandatory:** the Windows hook wrapper and the Unicode-safe pointer.
  Both are in the compatibility release, 0.1.7 (below).

## Where it stands at 0.1.7 (the compatibility release before stage 8)

Prepared; not activated. Merging it releases 0.1.7 and opens a pin PR, which is the
owner's to merge like any other.

| | State |
|---|---|
| Windows pre-apply wrapper | Written; the gate knows it; shown under real mise on a Windows runner to stop the apply in ten ways and to run from paths outside ASCII. Not run on a real Windows host |
| Windows pointer | A verified copy of the binary, known by its SHA-256: no stored path. Shown on a Windows runner from a directory with spaces and non-ASCII characters, by cmd and PowerShell, with a running copy replaced and an interrupted activation finished. Not run on a real Windows host |
| Linux wrapper and pointer | Unchanged from 0.1.6 |
| Pin job | An approval rewrites the pin branch on current `main` before the PR is marked ready. Tested logic; not run live |
| CI | The Rust suite runs when the parts of the checkout it reads change; mise is installed on Windows too |

**Decided by the owner at the merge of 0.1.7:** the Windows pointer is a verified copy of
the binary at `%LOCALAPPDATA%\workstation\bin\ws.exe`, replacing the path file and batch
launcher: no code-page dependency, no launcher in between, no shell-specific argument
forwarding. The extra disk use and the interrupted-replacement limitation (a `ws` that is
"not found" until the next activation) are accepted. The design (5.3) and the plan's
stages 8 and 9 say so; activation always starts from the exact mise-installed version.

**Remaining before stage 8 can be called ready:**

1. 0.1.7 released and pinned (the pin PR's own checks, the owner's merge).
2. The real Windows host: the wrapper and the copy have only ever run on a CI runner. Stage
   8's own acceptance is where they first meet a real profile and endpoint security.
3. Stage 8's plan items that are not the binary's: `tasks/ws-activate`, the launchers
   installing the tool before `mise bootstrap`, the README's recovery section
   (`WS_NO_BACKUP=1`), the upgrade matrix.

**Limitations that stand:** as listed above, and for Windows: a profile directory with
cmd's special characters in its name would fail closed in the hook task, not pass; an
activation writes a program file, which endpoint software may hold or inspect.

## Native-host verification still owed (stage 8's acceptance; nothing here is done)

Nothing of the pointer or of the hooks-through-the-binary has run on a real host. When
stage 8 is approved and merged, on each host after an ordinary `ws update`:

| What | Linux hosts (EL8 native, WSL) | Windows host |
|---|---|---|
| Pre-apply hook | the pre-apply line is printed by the pinned binary; with a local edit, a backup set appears and the apply proceeds; with the backup made impossible, the bootstrap stops and the edit is intact | the same, through the PowerShell task |
| Hook does not use the pointer | holds with the pointer removed beforehand | the same |
| Activation | `~/.local/bin/ws` is a link whose target is `mise where`'s binary | `%LOCALAPPDATA%\workstation\bin\ws.exe` exists; `--version` is the pin; its SHA-256 equals that of `<mise where>\ws.exe`; no temporary file of the activation (`.ws.exe.ws-*`) is left in that directory, which also holds other launchers |
| Activation starts from the mise-installed version | the `post-tools` task runs `<mise where>/ws activate` | the same with `ws.exe` |
| Idempotence and a version move | a second `ws update` reports "already active"; after the next pin, the pointer is the new version | the same; and once with a `ws.exe` from the pointer directory left running in another window during the update |
| A fresh host | on a new container, the backup check runs before any other tool is installed | a profile whose path has a space or a non-ASCII character, if one is available: otherwise this stays CI-only and is said so |
| Endpoint security | what, if anything, it said when the tool was installed and first run | what it said when the tool was installed, when the copy was written into the pointer directory, and at the copy's first run; whether any step was delayed, blocked or quarantined |

Endpoint-security behaviour has not been observed for any release so far (it was not
recorded for 0.1.6), so it is unverified on both platforms, not merely on Windows.

## Where it stands at stage 8 (the hooks run the binary)

Prepared for the owner's merge; nothing is deployed until hosts update after it.

| | State |
|---|---|
| Hooks | Both OSes' pre-apply and post-apply tasks are the approved forms, byte for byte; the released 0.1.7 accepts the tree |
| Fail closed | With the real release on EL8, EL9 and a Windows runner: a failed backup and a missing binary stop the apply; `WS_NO_BACKUP=1` and `WS_BACKED_UP=1` are honoured; the post-apply task never fails |
| Activation | From mise's install of the pin, never the pointer; never fatal; no retry. Shown with the real release on the same three platforms: created, idempotent, a foreign file left alone, a missing pointer put back |
| Upgrade path | From nine historical revisions an update reaches `mise bootstrap` exactly once, in the pulled copy (Linux) |
| Shell wrappers, forwarding, the Python | Unchanged |
| Release | 0.1.8 is published by this merge: a test fix only (see the evidence). The pinned release stays 0.1.7 until its pin PR is merged |

**For the owner to decide at the merge:** whether the 0.1.8 release rides with this stage
(as prepared) or goes first as its own change. Either way the binary on hosts is 0.1.7
when the hooks switch, and 0.1.7 knows these forms.

**Blockers:** none known in the repository. What stands between the merge and "stage 8
done" is the native-host acceptance in "Native-host verification still owed" above, with
endpoint security observed and recorded at each step, and not worked around if it objects.

## Stage 8 native-host acceptance (read-only; the owner's, after the merge)

Tied to whichever release the checkout pins when it is run: every version below is read from
`config.toml`, not written here. Nothing in it edits a dotfile, a baseline, a backup or a
setting: the hook is run with a scratch state directory, and nothing is moved or deleted.
What needs a changed file or an injected failure (a backup that cannot be made, a missing
binary, a foreign or missing pointer) is shown where it can be done safely: the `hooks` case
of `scripts/ws-install-check.{sh,ps1}` on throwaway EL8 and EL9 containers and a Windows
runner with the real release, and a scratch home on the WSL host.

Four things are recorded separately on each host:

1. **Installation**: the update's own exit status, and that the pinned version is installed.
2. **Hook execution**: the pre-apply line in the update's output, and the hook's exit status
   when run again with a scratch state directory.
3. **Pointer activation**: `ws activate`'s own exit status (not the task's, which is always
   0), and that the pointer is the pinned release.
4. **Endpoint security**: what it did at the install, at the copy being written (Windows),
   and at the pointer's first run; whether anything was delayed, blocked or quarantined. If
   it blocks activation, that is recorded as the result. It is not worked around.

The commands are in the stage 8 hand-over to the owner.

**Before stage 9, required by the owner:** representative Windows upgrade-path verification
(old revisions' `update.ps1` reaching `mise bootstrap` exactly once), on a runner or in
scratch, never destructively on a real workstation. The historical upgrade matrix covers
Linux only.

## Stage 8: final acceptance assessment

**Accepted by the owner on both native hosts with 0.1.7** (RHEL 8.10; Windows 11 with
PowerShell 7): the update exits 0, the hooks run the pinned binary, the baseline is
recorded, the pointer is created by the update and is the exact mise-installed release, and
a repeated activation is a no-op. Details in the evidence file.

| Requirement | State |
|---|---|
| The approved hook forms, exactly | Held by the released binary's gate in CI on every PR, and by `check_ws_hooks` in lint |
| The pinned executable installed and found without the pointer | Shown: CI on three platforms, a scratch home, and both native hosts (the hook ran before any pointer existed) |
| Fail closed | Shown with the real release in throwaway environments (a failed backup, a missing binary); not injected on native hosts, by decision |
| The backup overrides | `WS_NO_BACKUP=1` and `WS_BACKED_UP=1` shown with the real release on three platforms |
| Post-apply never blocks | Shown, including with the binary missing |
| Activation from the mise-installed release | Shown on three CI platforms and both native hosts |
| Pointer management | Linux link: atomic, verified on the EL8 host. Windows copy: hash-verified on the Windows host; replacement of a running copy and interrupted replacement shown on a Windows runner only |
| Upgrade path | Linux: nine revisions. Windows: eight revisions under both PowerShells, against stand-ins |
| Python wrappers and forwarding | Unchanged |
| Recovery instructions | In the README; corrected after review |

**Still unverified, and said so:** endpoint security at any step on any host (the binaries
ran; no observation was supplied); replacing a *running* Windows copy on a real host; a
Windows profile path outside ASCII on a real host; an update whose download fails after a
new pin was pulled (it stops the apply, with no override).

**Release in production:** 0.1.8 is pinned on `main` (a test-only change from 0.1.7). Hosts
move to it on their next update; the check for that is three lines per host (the hand-over).

## Stage 9.1: implementation readiness

Stage 9.1 switches the four shells' `ws` to the pointer and keeps `ws.py` as the bridge for
shells already open. Nothing of it is started.

**Ready:**

- The pointer exists on both native hosts and is the pinned release; activation keeps it
  current on every update.
- The binary owns every ported command; the Python hands them back to it (`WS_NATIVE`),
  which is what makes an old wrapper land in the binary.
- The Windows pointer is a program at a fixed path, so the PowerShell and Nushell wrappers
  call it directly: no file to read, no launcher.
- The upgrade path to the tip is tested on both OSes.

**To settle inside stage 9.1, before its PR is presented:**

1. **Whether it can be repository-only.** The released binary's gate reads the shell files
   and `wslib/cli.py`'s hand-back. The new wrappers and the choke-point change must pass
   0.1.8's `check-repo` as written, or a release that knows them comes first (the two-step
   rule). To be established at the start, with the released binary, not at the end.
2. **No test under `crates/ws` may need to change**, or the stage carries a release, as
   stage 8 did. `the_real_checkout_passes` copies the shell files it reads; a new file the
   gate comes to read would repeat stage 8's defect. Check its copy list first.
3. **Windows Ctrl-C** (deferred from stage 7): the forwarder waits for the Python instead
   of replacing itself, so Ctrl-C at a Python prompt can return the shell slightly early.
   Once the wrappers start the binary, every forwarded command goes through that path.
4. **A missing pointer**: each wrapper prints one line naming the update and returns 127,
   with no Python fallback (plan). On Windows the pointer directory is shared with other
   launchers, which changes nothing for a wrapper that names `ws.exe` by its full path.
5. **Endpoint security on the Windows copy**: from stage 9 the copy is what every `ws` the
   person types runs. It ran on the Windows host; what endpoint software does with it at
   each run is still unobserved, and stage 9's acceptance should record it.

**Blockers for starting stage 9.1:** none known. It needs the owner's explicit approval.

## Stage 9.1: where it stands, and its native-host acceptance

Two changes, in this order: **0.1.9** (the Windows forwarder), released and pinned
(`50fb9b1`); then the wrapper switch, repository-only. `check_ws` holds the order: it fails
while `config.toml` pins less than 0.1.9 and the wrappers start the binary.

**Stage 8's last open item is closed** (the owner, 2026-12-06): the pointer's version
transition on both native hosts, straight from 0.1.7 to 0.1.9, with no 0.1.8 in between,
which the owner accepted as sufficient. On each, an ordinary update exited 0, the pre-apply
hook ran (109 managed files checked on the Linux host, 120 on the Windows host, nothing to
back up), activation moved the pointer by itself, the installed and the active executable
are both `ws 0.1.9 (96e53bfd8796)`, the pointer is the exact mise-installed one (the link
resolves to it; the copy has its SHA-256), and `check-repo` exits 0. Endpoint security: both
ran; no observation was supplied, so none is claimed.

**Acceptance on each host, after the update.** Two shells per host: one left open from
before the update, one opened after. Every exit status below is `ws`'s own, taken straight
after the command with nothing piped after it.

| Check | In the shell opened before | In the new shell |
|---|---|---|
| What `ws` is: the function's own body (`declare -f ws` in bash, `functions ws` in zsh, `(Get-Command ws).Definition` in PowerShell, `view source ws` in Nushell), not what `type` says | names `ws.py` | names the pointer's path and no `ws.py` |
| `ws status --json` (native) | answers, exit 0: through the Python bridge to the binary | answers, exit 0: the binary directly |
| `ws reconcile --list` | lists, exit 0 | the same |
| `wsa` | **only if** `ws reconcile --list` showed nothing to do **and** `ws status --json` shows every managed file `applied`: then it applies nothing and exits 0. If anything is listed, `wsa` is not part of this check: those are the host's own changes to look at first | the same |
| `ws reconcile` (open the picker, cancel) | opens, cancels cleanly | the same |
| `ws help`, `ws open` (forwarded) | work | work |
| Tab completion of `ws ` | completes | completes |
| `cd` handed back (`ws open --cd <project>`) | the shell changes directory | the same |
| **Ctrl-C at a forwarded command's prompt (mandatory on Windows)**: open the palette with `ws`, press Ctrl-C | the palette closes, the prompt returns once and stays; nothing prints after it; no `python` process that was not there before the command is left (the ones already running are listed first and are not touched) | the same |
| Endpoint security | whether any `ws` run was delayed, blocked or flagged | the same; on Windows every `ws` is now the copy in `%LOCALAPPDATA%\workstation\bin` |

The Ctrl-C step is done by a person at a real Windows console. The automated tests send
Ctrl-Break to a process group on a CI runner, which exercises the same handler; they are
evidence for it and are not native-console verification, which only this step is.

If endpoint protection blocks the copy, that is the result to record. Nothing works around
it; a shell then says the pointer is missing or returns 127, and provisioning is unaffected.

## Stage 9.1: acceptance assessment

Deployed on all three hosts: the WSL host, the RHEL host and the Windows host. The evidence
file has the table of what was verified where. In short:

- **New shells, on all three real hosts: accepted on the evidence.** The function is the
  direct wrapper; native and forwarded commands, completion, the directory hand-back, exit
  statuses, arguments and a conditional `wsa` all behave; the deployment is the pinned
  0.1.9 with the pointer its exact executable.
- **Old shells that survived an update: shown on the actual WSL host** (a real zsh and bash
  started before the update and still running after it), and in a scratch home. On the
  RHEL and Windows hosts the update had already happened when the agent arrived, so there
  it rests on the automated tests until the owner checks one of the terminals still open.
- **The WSL host went from the last revision before the ws program to stage 9.1 in one
  update**, which is the upgrade matrix's first case on a real host.
- **Interactive behaviour on Linux** (completion by the Tab key, the palette cancelled with
  Esc and interrupted with Ctrl-C): shown on a pty on the WSL and RHEL hosts.

**Remaining manual checks (the owner's), and nothing else:**

1. **Windows, native Ctrl-C (mandatory).** In a real console, in a new shell and in any
   shell still open from before the update: the palette, Ctrl-C, the prompt back once, no
   Python of that command left. With it, whether Tab filters `ws re` in a real console.
2. **An old shell on the RHEL host and on the Windows host**, if one from before the
   update is still open: that its `ws` still names `ws.py`, and that it still works.
3. **Endpoint security**, where the owner can see it: whether anything was delayed,
   blocked or flagged. From the sessions the agent had, every command ran and none was
   refused; whether any was inspected is not known, and nothing more is claimed.

**Stage 9.2 is not started.** No Python implementation has been deleted.
