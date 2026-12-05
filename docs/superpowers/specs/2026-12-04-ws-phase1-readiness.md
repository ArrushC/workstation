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
| Pointer | Only the exact pinned release; atomic; idempotent; one activation at a time on both OSes, with a bounded wait; never over a file or link it did not write (the link, `ws.path` and `ws.cmd` each); an interrupted activation is finished by the next | 7.1 |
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
  launcher `ws.cmd` outside CI, the picker.
- A Windows account whose profile path has characters outside ASCII. `ws activate` refuses
  there, because `ws.cmd` would misread the path. Such a host cannot take stage 8 as
  designed.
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

**For stage 8, required first:**

1. **The Windows hook wrapper.** Linux has its stage 8 form in 0.1.6. Windows does not: it
   needs a wrapper that finds the pinned binary through mise and fails closed, written and
   tried on Windows, and then a compatibility release that knows it (approved by the owner).
   Until then the Windows hooks stay through the Python.
2. **Windows profile paths outside ASCII** (the owner's requirement). `ws activate` refuses
   such a path today. The answer is to be Unicode-safe (PowerShell reading the path as
   text), in the same release as the Windows wrapper, not a restriction on profiles.
3. On Windows, anything that runs the launcher must reach it by its full path (or `call`
   it from a batch file), and `ws activate` must be started by the binary's versioned path.

## Where it stands after stage 7.2

- **Done:** production pins approved (#190); the pin PR promoted live and merged (#175,
  `762ce8b`); `main` pins the immutable, attested `ws-v0.1.6`, and the compatibility
  workflow passes on it. The released binary installs through mise and runs its gate and
  its read-only commands on the WSL host in scratch form.
- **Found by doing it:** the `production-pin` check could read a merge older than the
  approval. Fixed on the check's side with no release. The pin job bringing the branch up
  to date before it marks a PR ready is queued for the next release, because that
  workflow is a release input.
- **Known red:** one Rust test (`the_real_checkout_with_a_pin_passes`) assumed an unpinned
  checkout and fails now that `main` is pinned. Test-only, but under `crates/ws`, so its
  fix waits for the next release too; `ws-ci` shows it on any PR that touches Rust paths.
- **Still the owner's:** `ws update` and the read-only checks on the native EL8 host and
  the Windows host, with what endpoint security says.
- **Nothing runs the binary.** Hooks and wrappers are the Python's; no pointer exists.
- **Before stage 8, mandatory:** the Windows hook wrapper and the Unicode-safe pointer, in
  a compatibility release, which is also where the pin job's branch update goes.
