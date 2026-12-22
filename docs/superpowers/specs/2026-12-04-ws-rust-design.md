# ws in Rust: design and phase plan

Date: 2026-12-04. Status: approved; phases 0 to 2 complete (stage 2.8b deferred), phase 3 in design
(section 14; `2026-12-22-ws-phase2-assessment.md`).

## 1. Intent

Turn the first-party workstation logic (Python `ws`, `tool-env.py`, the shared half of the two
bootstrap scripts, the update tasks, health, the invariants, the bumper) into one native program
that mise installs from a GitHub release, and remove the duplication and interpreter ordering
problems the current shape causes. mise stays the provisioning and tool engine.

The measure of success is a repository that is simpler to change, not the amount of Rust in it.

## 2. Goals, non-goals, anti-goals

**Goals**

- One `ws` executable for Linux (EL8, EL9, WSL) and Windows, built by GitHub Actions, published
  as a GitHub release, installed and versioned by mise like any other tool.
- `ws` works before the tools phase, so the pre-apply backup runs on a fresh host (today it is
  skipped: no Python yet).
- One implementation of each policy that exists twice today: disk check, host config, miserc,
  first-apply marker, update, Claude settings merge.
- Existing CLI contracts, exit codes, state formats and shell behaviour are kept.
- An update never activates a repository revision whose executable it could not obtain.

**Non-goals**

- No shell-configuration generator. zsh and bash share one hand-written sourced file instead.
- No rewrite of platform-native steps (dnf and sudo tasks, Windows fonts, Herdr, Kiri,
  WezTerm-nightly, `nu-init.nu`), the rc files, the mise activation gates, or the WezTerm Lua
  tests.
- No replacement of ShellCheck, shfmt, gitleaks, PSScriptAnalyzer, fzf, git or mise.
- No target for lines, crates or modules.

**Anti-goals** (a failure even if it works)

- Rust or Cargo needed to bootstrap, update or use a workstation.
- A second installer, version manager or download path for `ws` beside mise.
- A permanent pair of old and new implementations.
- A check that passes because it was silently skipped.

## 3. Constraints

- mise 2026.12.0, `locked = true`: every install needs a lock entry for its platform.
- mise applies dotfiles before tools; hooks before the tools phase run with `--skip-tools`.
- EL8 has glibc 2.28 and Python 3.6. Static musl binaries cannot resolve SSSD accounts through
  libc (the pueued incident), so `ws` never looks up a user with `getpwnam`/`getpwuid`; it uses
  the environment and, where needed, `id`/`getent` as a child process.
- Windows: a running exe cannot be replaced; Check Point scans files as they close (rename
  retry, 1 s, WinError 5/32 only); Windows PowerShell 5.1 runs the launcher's first part.
- The checkout is live config; `git pull --ff-only` must keep working; uncommitted changes are
  never discarded.
- Repo rules that stay: PR workflow, merges only on the owner's say-so, no migration code,
  agents never apply to the real `$HOME`.
- `main` has no branch protection or rulesets today; review is by convention. Automation here
  opens PRs and never merges them, so adding protection later needs no redesign.

## 4. Approaches considered

| Approach | Outcome |
|---|---|
| A. One production package `ws`; a second, unreleased maintenance package; mise installs `ws` from GitHub releases; launchers seed mise | **Chosen.** |
| B. Everything in the released binary, including `ws lint` and the bumper | Rejected: a released binary cannot enforce a check added in the same PR; checks must match the tree they check. |
| C. Six crates (`ws-cli`, `ws-core`, `ws-platform`, ...) | Rejected: boundaries without a problem to solve; modules give the same separation. Split later only if compile time or a second consumer demands it. |
| D. `ws shell-init` generating four shells | Rejected: ~110 of ~2,500 rc lines are shared data; zsh and bash share 478 identical lines that one sourced file removes. |
| E. Keep Python, only fix ordering (install Python before dotfiles) | Rejected: node and Python need dnf's packages first; the ordering problem is structural. |

## 5. Architecture

### 5.1 Layout

```
Cargo.toml            workspace
Cargo.lock            committed
crates/ws/            the released program (bin + lib modules)
crates/wsdev/         maintenance: lint, later the tool-list generator and the bumper; never released
```

`crates/ws` modules, by responsibility: `cli`, `core` (paths, processes, atomic files, locks,
errors), `mise` (typed wrappers over the mise calls ws makes), `dotfiles` (model, diff,
baseline store, reconcile, apply), `workspace`, `palette` (catalogue, fzf, help, completion),
`provision` (bootstrap, update, handover, disk check, host config, dependency environments,
Claude settings merge), `platform` (Linux, WSL, Windows), `health`.

`wsdev` may depend on `ws`'s library for shared models; never the reverse.

Likely dependencies, each to be justified when first used: `clap`, `serde`, `serde_json`,
`toml`, `toml_edit`, `sha2`, `anyhow`. File locks come from the standard library. No async
runtime, no TUI framework, no HTTP client (mise and the launchers download).

### 5.2 Who owns what

| Owner | Responsibilities |
|---|---|
| Launchers (`bootstrap.sh`, `bootstrap.ps1`) | Preflight, clone or pull, re-run the pulled copy, `--reinstall`, download and hash-check the pinned mise, `mise install` of `ws`, hand over to `ws bootstrap`. Also a `mise-only` entry that `ws update` calls when the mise pin moves. |
| mise | Tool versions, locks, installs (including `ws`), dnf and winget batches, `/etc` files, dotfile deployment, services, hooks, tasks. |
| `ws` | Everything after mise exists: host config, sudo decision, miserc, disk check, calling `mise bootstrap`, login shell, update and handover, dotfile baseline/backup/reconcile/apply, workspaces, palette, health, dependency environments, Claude settings merge, Windows terminal launcher files. |
| Native tasks and scripts | dnf/sudo steps, vcpkg, fonts, terminfo, herdr-core, Kiri, Windows font registration, Herdr app, WezTerm nightly, `nu-init.nu`. `ws` runs them through mise's hooks as today. |
| `wsdev` | Repository checks, later the tool-list generator and the version bumper. |

### 5.3 How ws is found

mise installs every version; one pointer says which is active. Nothing resolves `ws` through
mise per call, and nothing depends on the current directory or a project's mise config.

- **The active pointer.** Linux: the symlink `~/.local/bin/ws` to the binary inside mise's
  install directory. Windows (no unprivileged symlinks): a copy of that binary at
  `%LOCALAPPDATA%\workstation\bin\ws.exe`, known by its SHA-256. (Amended at 0.1.7. The
  first form, a one-line file holding the path plus a `ws.cmd` launcher, was never activated
  on a host: the launcher read the path in the console's code page, so a profile directory
  outside ASCII was misread. A copy stores no path.) `ws` writes
  the pointer atomically (the launcher writer's rename-retry code) at the end of a successful
  bootstrap, update or rollback. In phases 1 to 3 no `ws` process owns a whole
  update yet, so a `post-tools` hook (`ws activate`) writes it; it is the pinned binary,
  which always matches the checkout that pinned it. Activation always starts from the exact
  mise-installed version (the hook runs `<mise where>/ws activate`), never from the active
  link or copy, and `ws activate` refuses a binary whose version is not the pin. Phase 4 moves the write to `ws update`. This is the pattern `ccline` and `hc`
  already use (on Windows both are copies).
- **Shells.** The `ws` function in all four shells calls the pointer by absolute path, never a
  `PATH` lookup, a shim or `mise which`. So an open shell uses the new binary on its next `ws`
  call, in any directory, and a cached path cannot go stale.
- **Non-interactive SSH and scripts.** `~/.local/bin` is already on `PATH` there; `ws`
  resolves to the pointer.
- **Hooks and tasks.** Never the pointer (amended at stage 7.1, the owner's decision): a
  bootstrap or update must run the binary the checkout pins whether or not an activation has
  happened, and must not be decided by an older release the pointer still is. They take the
  pinned binary's path from mise each time (`mise where`), installing that one tool first
  when it is absent.
  This is the path on a first bootstrap too, before a pointer exists. Amended 2026-12-22 (phase
  3): a task that runs only after the tools phase may name the pinned binary with mise's own
  template instead, `{{ tools["github:ArrushC/workstation"].path }}`; the dotfile hooks, the
  activation and scripts with other work to do keep `mise where`.
- **An old binary cannot be used silently.** Between a pull and the end of provisioning the
  pointer still names the old version; every repo-processing command compares its own version
  with the checkout's pin and refuses if it is older (section 7), and `ws update` hands over.
- **Development.** `cargo run -p ws` with `WS_REPO` set to the worktree; it never writes the
  pointer.
- Native tasks that need `is_wsl`, a `config.local.toml` value or lingering call `ws`
  subcommands; `scripts/lib/bootstrap-fn.sh` and the shell copies go in phase 4.

The rc wrappers keep only what a child cannot do: `cd`, prompt insertion, completion binding.
The `WS_OUT` protocol (`cd\t<path>`, `insert\t<command>`) is unchanged.

Resolution tests: from a project directory whose own mise config pins other tools; an
interactive shell opened before an upgrade; `ssh host ws --version`; a hook before the tools
phase; a development build beside an installed one. Each asserts which binary ran.

### 5.4 Pre-apply backup: fail closed

The hook used to skip when Python was missing. With `ws` a provisioning prerequisite that
reason is gone, so an apply that cannot be backed up does not happen.

| Outcome of the pre-apply check | Message | Apply |
|---|---|---|
| Local edits backed up | `backed up N local edit(s)` | proceeds |
| Nothing the apply would overwrite | `pre-apply backup: nothing to back up` | proceeds |
| Caller already backed up (`WS_BACKED_UP=1`, set by `ws apply` and reconcile) | none | proceeds |
| A file could not be backed up | names the file | stops, exit 3 |
| The check could not run (`ws` missing or failing, `mise dot status` failing) | says what failed and how to fix it | stops, exit 3 |

- The same rule applies to `ws apply`, which today warns and applies when its check cannot run.
- Override for recovery only: `WS_NO_BACKUP=1` lets the apply proceed and prints a warning on
  every use. It is documented in the README's recovery section and nowhere set by our code.
- Exit 3 stays the one "stop the apply" code, so the Windows task's test becomes "3 or above".
- `post-dotfiles` (recording the baseline) still never fails a bootstrap.
- Effective from phase 1, when the launchers and the update task install `ws` first.
- Which code a stop uses does not change, only when a stop happens: `ws baseline snapshot`
  (the hook) exits 0 or 3; `ws apply` exits 1 for every stop or refusal, as it always has, and
  otherwise with mise's code.

## 6. Distribution

### 6.1 The tool entry

In `config.toml`, loaded on every host:

```toml
"github:ArrushC/workstation" = { version = "<pin>", version_prefix = "ws-v", platforms = {
  linux-x64   = { asset_pattern = "ws-{{version}}-x86_64-unknown-linux-musl.tar.gz" },
  windows-x64 = { asset_pattern = "ws-{{version}}-x86_64-pc-windows-msvc.zip" } } }
```

Linux is fully static musl. Windows links the C runtime statically. Each binary embeds its
version and source commit (`ws --version`); a build not made by the release workflow reports a
`-dev` version.

Trust chain: the release workflow attests each asset (GitHub artifact attestations). mise
verifies the attestation when the lock is generated in CI and records the checksum and
provenance type in `mise.lock`. A host installs by locked URL and checksum from the checkout;
it needs no `gh`, token or extra tool. Immutable releases are enabled so a published asset
cannot change.

### 6.2 Version and release policy

- The version in `crates/ws/Cargo.toml` is an ordering, not an API promise.
- **Release inputs** are everything that can change the shipped executable:
  `crates/ws/src/**` (sources and every embedded file, which must live there),
  `crates/ws/build.rs`, `crates/ws/Cargo.toml`, the workspace `Cargo.toml` (profiles and
  build settings), `Cargo.lock`, `rust-toolchain.toml`, `.cargo/config.toml`, and the
  release workflow file. `crates/ws/tests/**` (integration tests, their support programs
  and fixtures only tests read), `crates/wsdev/**`, dotfiles, configs and docs are not.
  (Refined on 2026-12-07: `2026-12-07-ws-release-policy-design.md`. Until then all of
  `crates/ws` was an input, and test-only changes caused releases 0.1.8 and 0.1.10.) The list is one constant that the check and the workflow's path filter both
  read. (A `Cargo.lock` change made only for `wsdev` still counts: a rare, harmless release.)
- **Rule:** if the release inputs differ from those at the highest published tag, the declared
  version must be greater than that tag's. The check runs in CI with tags fetched, on PRs
  (against the merge result) and on `main`. So every merged change to the program carries a
  new version and is released; nothing accumulates unpublished, and nothing else triggers a
  release.
- Two PRs that claim the same version with different code can still both merge if the second
  is not re-run after the first. That is caught, not prevented: the release workflow refuses
  to treat a published version as a duplicate when its inputs differ (6.3 step 1), and the
  check fails on `main`. The fix is a PR that bumps the version.
- The check is a `wsdev` command from phase 0 and runs in CI only until phase 6, when
  `mise run lint` moves to `wsdev` and needs Rust locally.

### 6.3 Release workflow

Trigger: push to `main` touching release inputs, plus manual dispatch. One run at a time and
never cancelled mid-run. GitHub keeps a single pending run per group, so a burst of merges can
skip an intermediate version; that is acceptable, because the pin only ever moves to the
highest published one.

1. Read the version at the triggering commit. If a published release `ws-v<version>` exists:
   when its release inputs equal this commit's, skip to step 6 (duplicate attempt); when they
   differ, fail (two changes claimed one version).
2. Format, clippy, tests on Linux and Windows.
3. Build both targets; run each binary in AlmaLinux 8 and 9 containers and on the Windows
   runner.
4. Attest the assets.
5. Create the release as a draft at the built commit (deleting a draft left by a failed run),
   upload, publish. The tag is created by publishing, so it names the commit that was built.
6. Pin job: on a fresh checkout of `main`, find the highest published `ws-v*` release. If it is
   above `main`'s pin, set the pin, regenerate both platform locks with mise, force-update the
   branch `automation/ws-pin` and open or update its PR. If not, do nothing.

Because step 6 always computes "latest published versus current main", late or out-of-order
runs cannot move the pin backwards, and a stale pin PR is replaced, not stacked.

The pin PR is opened with a GitHub App installation token (the App has Contents and Pull
requests write on this repository only; the token lives one hour), so its CI runs without an
approval click and no long-lived personal token exists. The weekly version-bump PR can use the
same App, which also ends its stale-checks problem. Nothing auto-merges.

The weekly bumper lists `ws` in `EXCLUDE`: the release workflow owns that pin.

Pin PRs touch `config.toml` and locks only, which are not release inputs, so there is no loop.
The pin branch is rewritten by each release, so nothing else is ever committed to it.

**Nothing stays behind silently.** The same workflow also runs daily. Being idempotent, that
run publishes `main`'s declared version if a failed or superseded run left it unpublished, and
opens or refreshes the pin PR if the highest release is above the pin. A failed run notifies
through GitHub as any workflow does; an unmerged pin PR is visible in the PR list and as a
`ws health` row ("pinned X, latest release Y"). Merging stays the owner's act.

**Repository rules (recommendation only; nothing is enabled without the owner).** Three rules
would strengthen the guarantees above without changing the review habit:

1. On `main`: require the lint and compatibility checks to pass on an up-to-date branch. This
   closes the "two PRs, one version" case before merge and ends stale-check merges.
2. On `main`: block force pushes and deletion.
3. On tags `ws-v*`: block update and deletion (immutable releases cover released tags; this
   covers the rest).

No approval count is required, so a sole owner still merges their own PRs. One thing to settle
before enabling rule 1: `disk-budget.yml` pushes `disk-budget.toml` straight to `main`, which
the rule would block unless that job uses the App and the App is on the bypass list. Whether
rulesets accept that bypass on this account is unverified.

The first pin: the spike merges the crate and workflow first, a release is published, and the
pin arrives as the first pin PR. `main` briefly has a release and no pin, which is harmless.

## 7. Compatibility

**The pin in a checkout names the binary that processes that checkout.** No other manifest.

- `ws check-repo <dir>` answers "can this binary operate this tree", which is more than "does
  it parse". It checks, at least:
  - the action catalogue: strict parse, every runner kind known, ids unique, every task an
    action names exists;
  - every `ws <subcommand>` that a hook, task or shell wrapper in the tree invokes exists in
    this binary with the flags used (checked against the binary's own command table);
  - every mise task and hook phase the binary relies on is declared, with the wiring it
    expects (`pre-dotfiles`, `post-dotfiles`, the update task);
  - the `ws` tool entry and its two asset patterns;
  - the inputs it consumes parse under its schemas: `config.local.toml` and miserc shapes, the
    dependency environment manifests, the Claude settings layers, `disk-budget.toml`;
  - the state-format versions it would write are the ones the tree's tests pin.
  Each later phase adds the contracts of what it ports. The list lives beside the code it
  protects, so a new contract and its check arrive in one change.
- CI gate on every PR: install the *pinned, released* binary through mise, run `check-repo`
  on the PR's tree, then run that binary's read-only commands and the baseline hooks against
  the tree in a scratch home. `main` is therefore always operable by the binary it pins.
- **Phase 0's `check-repo` accepts everything.** It exists to exercise the workflow. The gate
  is a compatibility guarantee from phase 1 on, and is described as such only from then.
- A change that needs new program behaviour lands in two steps:
  1. A PR with the Rust change and a version bump. The new binary accepts old and new data.
     CI tests it from source. Merge, release, pin PR appears.
  2. The data or config change goes in a PR opened after the pin PR has merged. Before the
     pin moves, the gate rejects it.
- Ordinary config and dotfile changes need no release and no commit equality: the embedded
  commit is for diagnostics only.
- A binary newer than the pin (a developer build) proceeds. A binary older than the pin
  refuses repo-processing commands and names the recovery command (section 8.4).
- **Local modifications.** What gets provisioned is the working tree, not the commit. So the
  update validates a *candidate tree*: the exported target with the working tree's modified
  tracked files and the per-host ignored files (`config.local.toml`, `miserc.toml`) copied
  over it. That is exactly the tree a fast-forward will leave, because git refuses the
  fast-forward when a locally modified file also changed upstream. The pin, the install and
  `check-repo` all read the candidate tree. If it fails, the update stops before activation
  and names the locally modified files involved; nothing of the user's is touched.

## 8. Update, handover, recovery

### 8.1 Sequence of `ws update`

1. Take the update locks (8.2). If held: say who holds them and stop.
2. `git fetch --prune`. Target is the upstream of the current branch. If the target is not
   `HEAD` or a descendant of it: stop with git's situation explained.
3. Build the candidate tree in a scratch directory (section 7, local modifications): the
   exported target plus the working tree's local changes. When `HEAD` already is the target,
   the checkout itself is the candidate and steps 3 and 7 do nothing; 4 to 6 still run.
4. If the target's mise pin differs from the installed mise: run the *exported* launcher's
   mise-only entry (it verifies the pinned hash; on Windows it already renames a running
   `mise.exe`). A newer mise accepts the old config, so nothing is broken if later steps stop.
5. Read the target's `ws` pin. If that version is not installed: `mise install` it against the
   exported config and lock. Failure: stop.
6. Run the target's binary: `ws check-repo <export>`. Failure: stop.
7. `git merge --ff-only <target>`. Git refuses if local edits would be overwritten; stop.
8. If the required version is not the running one: hand over (8.2) and exit with the child's
   status. The child starts at step 9; it does not fetch again.
9. Re-run `check-repo` on the real working tree (it should equal the candidate; a difference
   stops here, before anything is applied). Then miserc, sudo skip decision, disk check,
   `mise bootstrap` (all hooks, as today).
10. On success record the pair `{commit, ws version}` as `current`, moving the old `current`
    to `previous`, and point the active pointer (5.3) at this binary.

Up to and including step 7, a failure leaves the checkout and the `ws` that processes it
unchanged; rerun when the cause is fixed. Two things may have changed and are accepted resting
states: mise may be newer (its `min_version` is a floor, so a newer mise reads the old config),
and an extra `ws` version may be installed. The revision becomes active only after its
executable is installed and has accepted it.

There is no stage journal. Steps 2 to 8 are no-ops on a rerun once done, and `mise bootstrap`
is repeatable, so resuming is rerunning.

### 8.2 Locks and handover

Two lock files in the state directory, always taken in the same order:

- **session lock**: held by the process the person started.
- **worker lock**: held by whichever process is doing the work.

Together they are the **provisioning lock**. Which operations need it:

| Operation | Exclusion |
|---|---|
| `ws update`, `ws bootstrap`, `ws apply`, `ws rollback` | provisioning lock, for the whole run |
| Reconcile actions that write `$HOME` or the repo (apply, merge, record) | provisioning lock, taken when the action executes, never across a prompt; listing and browsing take none |
| Cleanup (superseded environments, `mise prune`, old `ws` versions) | provisioning lock |
| Baseline store writes | its own `baseline.lock`, as today |
| Dependency environment build | its own install lock, as today |
| Backup sets, run and bench records | none needed: each claims a unique directory |
| `ws` commands run by hooks inside `mise bootstrap` (snapshot, record, environment sync, settings merge) | none of their own: they run under the provisioning lock their ancestor holds, and say so through an inherited marker |
| `mise bootstrap`, `mise dot apply`, `mise install`, `mise prune`, `git pull`, dnf, winget run by hand | outside ws's control |

For the last row there is one cheap guard and one stated limit. The pre-apply hook, when it
runs without the marker (someone ran `mise bootstrap` directly), refuses with exit 3 if the
provisioning lock is held: a direct bootstrap cannot overwrite dotfiles under a running
update. The reverse cannot be detected: `ws update` started while a hand-run `mise bootstrap`
is already going will proceed. mise's own install locking still protects tool installs.

**Orphans.** If the worker `ws` is killed while its `mise bootstrap` child keeps running, the
lock must not appear free.

- Linux: the worker lock's file descriptor is inherited by the provisioning child on purpose.
  The lock stays held until every descendant holding it exits. Exact.
- Windows: file locks are not inherited. The worker writes its child's process id and image
  name beside the lock; a new entrant that obtains the lock refuses while that process is
  alive. Limit: a recycled process id with the same image name would be mistaken for it, for
  as long as that unrelated process lives. Closing that fully needs job objects; not planned.

Handover is the same on both OSes: spawn the required binary as a child and wait (no process
replacement, so there is one code path and Windows needs no special case).

1. The parent writes a handover record `{nonce, parent pid, target version, commit}`, releases
   the worker lock, and spawns the child with the nonce in its environment.
2. The child takes only the worker lock, then checks: the record's nonce matches, its own
   version is the target version, `HEAD` is the recorded commit, and the session lock is held
   by someone else. Any mismatch: exit with an error, do nothing.
3. A child started by handover never hands over again.
4. The parent waits, removes the record, releases the session lock, returns the child's status.

Rollback uses the same handover, with the recorded pair's binary as the child.

No gap: between release and re-take of the worker lock the parent still holds the session
lock, which every other entrant needs first. If the parent is killed, the child still holds
the worker lock, so a new update is refused until the child ends. No deadlock: the order is
fixed and the child takes one lock. A record with no live session is ignored and removed by
the next lock holder.

### 8.3 Windows specifics

mise installs each version in its own directory, so no running `ws.exe` is overwritten. The
parent `ws.exe` stays running while the child works; its file is never touched.

### 8.4 Recovery and rollback

- **Before activation (steps 2 to 7)**: nothing to recover.
- **After activation, provisioning failed**: the checkout and its matching binary are both
  present. Fix the cause and rerun `ws update`.
- **`ws rollback`**: returns to a recorded good pair: `current` when `HEAD` is not its commit
  (the last update did not finish), otherwise `previous` (the last update finished but is
  unwanted). It refuses a dirty tree (nothing is discarded), detaches the checkout at that
  commit, and runs that pair's binary to apply it. mise is left at its newer version. While detached, `ws update` says so and names `git switch <branch>` as the way back.
  It reads only the state file and git, so it works when the current config cannot be loaded.
  What rollback is, and is not:

  | | Items |
  |---|---|
  | Restored exactly | the checkout (at the pair's commit); the active `ws` binary |
  | Reapplied from that revision by `mise bootstrap` | dotfiles (after the usual pre-apply backup); pinned tool versions (reinstalled if cleaned up); dependency environments; Claude settings merge; generated terminal launcher files; declared `/etc` files and services; every hook |
  | Left as it is | mise itself (stays newer); dnf packages and winget apps the newer revision added; `/etc` files, services, repositories and group memberships the older revision does not declare; Docker Engine or Kiri; the login shell and lingering; apps that update themselves (Claude Code, Herdr, Kiri, WezTerm nightly); the vcpkg checkout; the baseline store, backup sets and all ws state; user data |
  | Manual, if wanted | removing packages or apps; undoing what an external installer did; restoring a dotfile's earlier content from a backup set |

  It is a repository and provisioning rollback, not a system restore. It takes the
  provisioning lock and uses the handover in 8.2.
- **A checkout moved by hand** (`git pull` outside ws) to a revision needing a newer binary:
  `mise run update` still works, because the task installs the pinned `ws` first. A `ws`
  started some other way and older than the pin refuses repo-processing commands and prints
  that command. The active pointer still names the old binary until provisioning succeeds,
  so there is always a `ws` to run.
- **Last resort, independent of ws and of mise loading its config**: rerun `bootstrap.sh` or
  `bootstrap.ps1`. It needs git and curl only, and reinstalls the pinned mise and `ws` for the
  checkout as it stands.

### 8.5 Who runs an update, phase by phase

The rule in every phase: the dispatch chain has one direction and ends at `mise bootstrap`.

| Revision | `ws update` (what the shells' `wsu` runs) | `tasks/update`, `update.ps1` |
|---|---|---|
| Today | Python: `mise run update` | pull, re-run the pulled copy, miserc, `mise bootstrap` |
| Phases 1 to 3 | Rust: `mise run update`, ported as itself in phase 1 and never forwarded to Python | as today, plus one step before `mise bootstrap`: install the pinned `ws` |
| Phase 4 on | Rust: the implementation in 8.1. It never runs `mise run update` | mise-only launcher entry, install the pinned `ws`, then `ws update`. Nothing else |

- Direction in phases 1 to 3: `ws` to task to `mise bootstrap`; the task never calls
  `ws update`. Direction from phase 4: task to `ws` to `mise bootstrap`; `ws update` never
  calls the task. The flip happens in one PR that changes both sides.
- Forwarding to Python covers a fixed list of not-yet-ported commands. `update`, `apply`,
  `baseline` and the mise pass-throughs are never on it. `ws.py` never starts the binary.
- Tripwire: `ws update` exports a marker to its children and refuses to start when it finds
  the marker without a valid handover record; the update task refuses when it finds it. A
  mistake becomes one clear error instead of a loop.
- **Skipping phases.** A host at any earlier revision runs its own old update: it pulls, then
  re-runs the *pulled* `tasks/update` or `update.ps1`, which is the tip's. From there the row
  for the tip applies. So the only contract across history is "the pulled update entry is
  re-run after the pull", which has held since `e00d830`.
- **Tests.** An upgrade matrix in CI: from the last pre-migration commit and from the merge
  commit of each finished phase, run that revision's real update entry in a scratch home to
  the tip, with a recording stand-in for `mise bootstrap` and for installs. Assert it reaches
  `mise bootstrap` exactly once, terminates, and that no command was dispatched twice. Each
  phase adds its own merge commit to the matrix. Before merging phases 1 and 4 the owner runs
  a real `ws update` across the change on WSL, Windows and the EL8 host.
- Two regression tests the owner asked for by name. Phase 1: with the marker in place,
  `ws update` still delegates to `mise run update` and the run completes (the marker must not
  refuse the legitimate phase 1 to 3 direction). Phase 4: a binary older than the checkout's
  pin, started through the active pointer, refuses ordinary repo-processing commands but
  still runs `ws update` and `ws rollback` to completion.

## 9. Retention and cleanup

- Kept: the pinned version, the versions of the `current` and `previous` good pairs, and
  anything a running process started from (mise's prune already keeps those).
- `ws`'s tool is listed in mise's `prune.exclude`, so a general `mise prune` cannot remove the
  recovery version.
- Removal is explicit, in the same command that today removes superseded dependency
  environments: it runs `mise uninstall` for `ws` versions outside the kept set. A file Windows
  still has open fails that one removal with a warning and is retried next time.
- Health reports how many superseded versions exist. No database beyond the two recorded pairs.

## 10. Development workflow

| Use | Executable | Needs Rust |
|---|---|---|
| Provisioned workstation | released `ws`, installed by mise | no |
| Developing the program | `cargo run -p ws -- ...`, reports `-dev`, never placed on `PATH`, never hands over | yes |
| Checks (`mise run lint`, pre-commit) | `cargo run -p wsdev --locked -- lint`, built from the tree being checked | yes |
| CI | builds from source; the compatibility gate alone uses the released binary | on runners |

- The toolchain pin is `rust-toolchain.toml` at the repository root (channel, minimal profile,
  clippy, rustfmt, the musl target). rustup and CI read it directly. mise does not see it from
  the home directory, so the toolbelt install never includes Rust (verified in phase 0). A
  toolchain bump is a release input, so it is a deliberate PR with a version bump, not a weekly
  bumper item.
- Getting the toolchain through mise, as phase 0 found it: under `locked = true`,
  `mise install rust` in the checkout is refused ("rust@1.100.1 is not in the lockfile"), and
  enabling the toolchain file in `config.toml` would also change how mise treats every other
  Rust project on the host. What works, and leaves the lock files untouched, is one command
  with three overrides: `MISE_LOCKED=0 MISE_LOCKFILE=false
  MISE_IDIOMATIC_VERSION_FILE_ENABLE_TOOLS=rust mise install rust`, run in the checkout.
  Phase 1 wraps it in a task; no setting changes.
- `mise run lint` without a toolchain fails with one line naming the command that installs it.
  It never skips.
- Nothing in a shell's startup, prompt or completion path runs Cargo or the compiler.
- `target/` is git-ignored.

## 11. Testing

- Behaviour is the specification. Coverage is kept by guarantee, not by translating each test:
  unit tests for internal logic (patch application, classification, store states, fingerprints,
  catalogue, version ordering); integration tests where behaviour crosses a process, filesystem
  or platform boundary, using the existing pattern of scratch homes and stand-in programs on
  `PATH`.
- Kept as real-tool tests: mise in a scratch config, fzf on a pty, zsh, bash, Nushell and
  PowerShell wrappers, the Lua WezTerm suite, real `uv`/`npm` environment builds.
- During migration the black-box tests run against both implementations; a command's Python is
  deleted when its Rust passes them.
- State formats are unchanged (`baseline.json` v1, blobs, backup sets, `MANIFEST.tsv`,
  registry, run records), byte-compatible where two versions could coexist. No migration code.
- Termination at each handover boundary: before the record is written; after the worker lock
  is released and before the child takes it; child holding the lock before provisioning;
  parent killed while the child runs; child killed while its provisioning subprocess still
  runs (the lock must still refuse a new entrant, by the mechanism of each OS).
- Failure injection and concurrency, at minimum: handover with a wrong nonce, wrong version,
  moved `HEAD`, killed parent, killed child; two simultaneous updates; install failure before
  activation; `check-repo` failure; dirty tree at fast-forward; rename blocked on Windows;
  failed backup stops an apply (exit 3); four writers on the baseline store.
- Tests never touch the real home, real logind, dnf, the real herdr core or a real engine.

## 12. Performance

Baselines measured 2026-12-04 on the WSL host (hyperfine): `ws help` about 145 ms from a shell,
completion about 110 ms, `ws status --json` about 195 ms (69 ms of each is locating Python;
67 ms of status is mise), `mise run lint` 33 s, zsh 382 ms, bash 282 ms.

Priority is interactive latency: completion, `ws` start, and removing the interpreter lookup.
Each phase re-measures the commands it changed and records the result; predictions are labelled
as predictions. No caching is added without a stated invalidation rule. External tools are not
tuned unless a profile shows a reason.

## 13. Simplifications that fall out

Removed with their cause, not ported: the Python 3.6 gate and its check; `python-cli` lookups
for ws; tomllib soft-skips; the wrapper-string greps in `check_ws`; `check_git_pull_prune` and
the two-reader format rule in `check_disk_budget` (one implementation each); the zsh/bash body
comparison and the `cmp`-based tests once the block is one file; the jq filter and both merge
wrappers; 48 dead dnGrep lines; the early PowerShell 7 install if Phase 4 confirms nothing
before the tools phase needs it.

Checks that guard real, remaining facts stay: lock coverage, hook grammar, dotfile modes and
sources, line endings, generated-block freshness, the external linters, the template render.

## 14. Phase plan

Each phase is one or more PRs, leaves `main` working, and names what it deletes.

| Phase | Content | Depends on | Removes |
|---|---|---|---|
| 0 | Distribution spike (below) | owner actions | nothing |
| 1 | Foundation; real `check-repo` and its CI gate; the active pointer; baseline hooks, fail closed (5.4); `ws update` as a pass-through (8.5); then dotfile core (status, apply, reconcile, backups); wrappers call the binary, which forwards unported commands to `ws.py` | 0 | Python baseline hooks, "no python3 yet" paths |
| 2 | Rest of the CLI: palette, help, completion, open, resume, runs, bench, backup, services, debug | 1 | `scripts/ws/`, the forwarding, the 3.6 rules |
| 3 | Dependency environments, Claude settings merge; the tool-list generator repaired in place (amended 2026-12-22) | 1 | `tool-env.py`, merge wrappers and jq filter |
| 4 | Bootstrap and update: `ws bootstrap`, `ws update` with 8.1 to 8.4, launchers reduced, Windows launcher files, asymmetries resolved the Linux way | 1, 3 | duplicated policy in both launchers, `bootstrap-fn.sh`; `tasks/update` and `update.ps1` shrink to "install the pinned ws, run `ws update`" |
| 5 | Health on both OSes | 1 | `tasks/health` |
| 6 | `wsdev lint` for structured checks; the tool-list generator (amended 2026-12-22, from phase 3); zsh/bash common file | 2, 4 | the bash checks it replaces, parity checks made moot, `gen-tool-memory.sh` |
| 7 | Version bumper in `wsdev` | 6 | `bump-versions.sh` |
| 8 | README split, `CLAUDE.md`, memory | all | superseded docs |

The forwarding in phase 1 is the one temporary mechanism; it is deleted in phase 2.

**Amended 2026-12-22 (the owner's decisions on phase 3).** The generator of the tool list in `dotfiles/claude/CLAUDE.md`
is repository maintenance, which 5.2 gives to `wsdev`; it moves with the lint in phase 6, and phase 3 only repairs
the script. Phase 3's design is `2026-12-22-ws-phase3-design.md`.

**Existing hosts crossing a phase.** Today's `tasks/update` pulls and then re-runs the pulled
copy of itself, so that file and `update.ps1` stay for good as the task entry: a few lines that
install the pinned `ws` and run `ws update`. A host on any earlier revision therefore updates
across phase 1 and phase 4 with a plain `ws update`; no one-time code is involved.

### Phase 0: distribution spike

Scope: a crate whose only command is `--version` (and a `check-repo` that accepts
everything), the release workflow, the pin entry and locks, and the checks below. No port.
The placeholder's binary is named `ws-spike`, never `ws`, and its pin PR stays a draft that is
not merged: nothing on a real workstation changes in this phase. Detailed tasks:
`docs/superpowers/plans/2026-12-04-ws-phase0-distribution-spike.md`.

Owner actions needed first are in Appendix A.

Evidence is labelled one of three ways and never merged: **verified** (run, with where and
the output), **from documentation** (read, not run), **not testable here** (no representative
host; says which).

Acceptance criteria, each recorded with its evidence in the spike's PR:

1. A merge that bumps the version produces a published, immutable release with both assets and
   attestations, with no manual step.
2. Re-running the workflow for a published version changes nothing; a run that fails mid-way
   leaves no published release and succeeds on rerun.
3. The pin PR appears, opened by the App, and its CI runs without approval.
4. `mise lock` verifies the attestation and records provenance for both platforms.
5. On a host with only git and curl, the launcher sequence "install mise, then
   `mise install` of the one tool" works under `locked = true` before `miserc.toml` exists, and
   installs nothing else.
6. Installing a version named by a *scratch* copy of config and lock (8.1 step 5) works and
   lands in the normal install directory.
7. `ws --version` runs on EL8 and EL9 (containers in CI; the EL8 SSSD host by the owner), on
   WSL, and on the Windows host, started both from Windows PowerShell 5.1 and from a hook
   before the tools phase.
8. On the Windows host: installing version N+1 while N is running succeeds; N keeps running;
   endpoint security does not block or quarantine either.
9. `mise prune` with the exclusion keeps a non-pinned version; `mise uninstall` removes it.
10. The Rust pin: a toolbelt install from the home directory skips it; `mise install rust` in
    the checkout adds it under `locked = true`; CI builds with it.
11. Tampered asset or checksum: the install fails.

A criterion that cannot be run on a representative host is reported as unverified, not passed.
If 5, 6 or 4 fails, the design returns for revision before any port.

## 15. Not yet verified

- (Phase 0 has since verified the mise behaviour in criteria 4, 5, 6 and 9, and found
  criterion 10's limit; see `2026-12-04-ws-phase0-evidence.md`.)
- (Phase 0 also ran the install and the binary on a native Windows host and a native EL8
  host with a directory account.)
- Endpoint security's reaction to the real program: quiet for the placeholder on one Windows
  host, which says little about a larger binary that spawns processes and rewrites dotfiles.
- A native (non-WSL) EL9 host: none identified; containers stand in until one is.
- Where lint's 33 s goes: not profiled.
- Whether a repository ruleset can let the App bypass required checks on this account (6.3).
- The Windows orphan guard's process-id check (8.2) is a design, not a measured behaviour.
- The host commands in Appendix A.

## 16. Left to the builder

Module internals; error type layout; test fixture helpers; the exact text of messages (except
the hook strings tests already pin); how the pin job edits the pin (the bumper's existing
editing path is the obvious one); cache configuration in CI; the name of the cleanup command.

## Appendix A. Phase 0 owner instructions

None of this is done by the agent. No secret is pasted into a chat, a commit or a PR.

**A1. Immutable releases.** Repository Settings, General, Releases: enable release
immutability. Or `gh api -X PUT repos/ArrushC/workstation/immutable-releases`. Check with
`gh api repos/ArrushC/workstation/immutable-releases` (expects `"enabled": true`). It applies
to releases published afterwards.

**A2. GitHub App.**

1. GitHub, your account Settings, Developer settings, GitHub Apps, New GitHub App.
2. Name: anything unique (for example `workstation-pins`). Homepage URL: the repository URL.
   Webhook: untick Active.
3. Repository permissions: Contents read and write; Pull requests read and write. Leave
   everything else at No access (Metadata read-only is added automatically). No account
   permissions, no events.
4. "Where can this GitHub App be installed": only on this account. Create.
5. On the App's page: note the App ID; Generate a private key (a `.pem` downloads).
6. Install App, your account, "Only select repositories", choose `workstation`.

The App can then write branches and PRs in this one repository and nothing else. It cannot
change workflows, settings or secrets, and it does not merge.

**A3. Secrets.** From the directory holding the downloaded key:

```sh
gh variable set WS_APP_ID --repo ArrushC/workstation --body '<the App ID>'
gh secret set WS_APP_PRIVATE_KEY --repo ArrushC/workstation < '<downloaded>.pem'
```

Then delete the `.pem` (the App page can issue a new one). Keep it out of the checkout.

**A4. Host tests (criteria 7 and 8).** Each runs in a throwaway directory, installs one tool
there, and deletes it. Nothing is applied to the real home, no dotfile or setting changes, no
sudo, no elevation, and no environment variable is left changed. The downloads are this
repository's own release assets from github.com, through the mise already on the host. On a
managed host stay inside what its policy allows: if endpoint security blocks, quarantines or
prompts, stop and record that as the result; do not allow-list, disable or work around it.

Both stop at the first unexpected failure with a `RESULT: stopped:` line, check that the
install path is inside their own scratch directory before running or removing anything, and
clean up on any exit.

Linux. Run as written on WSL AlmaLinux 9.8 and on a RHEL 8.10 host with a directory account,
2026-12-04:

```sh
bash <<'EOF'
set -euo pipefail
tool=github:ArrushC/workstation
t=$(mktemp -d)
trap 'rm -rf "$t"' EXIT
git clone -q --depth 1 --branch automation/ws-pin https://github.com/ArrushC/workstation.git "$t/xdg/mise"
scratch() { (cd /tmp && env -u MISE_CONFIG_DIR -u MISE_ENV -u MISE_LOCKED XDG_CONFIG_HOME="$t/xdg" \
  MISE_DATA_DIR="$t/data" MISE_CACHE_DIR="$t/cache" MISE_STATE_DIR="$t/state" "$@"); }
scratch mise install "$tool" 2>&1 | tail -1
dir=$(scratch mise where "$tool" 2>/dev/null)
case "$dir" in
"$t"/data/installs/*) ;;
*) echo "RESULT: stopped: install path is outside the scratch directory: $dir"; exit 1 ;;
esac
bin="$dir/ws-spike"
[ -x "$bin" ] || { echo "RESULT: stopped: no executable at $bin"; exit 1; }
version=$("$bin" --version) || { echo "RESULT: stopped: ws-spike exited $?"; exit 1; }
case "$version" in
"ws-spike "*" ("*")") ;;
*) echo "RESULT: stopped: unexpected version output: $version"; exit 1 ;;
esac
tools=$(ls "$t/data/installs")
passwd_entries=$(grep -c "^$(id -un):" /etc/passwd || true)
echo "runs: $version"
echo "installed under: ${dir#"$t"/}"
echo "installed tools: $(echo $tools)"
echo "account: $(id -un); entries in /etc/passwd: $passwd_entries; glibc: $(ldd --version | head -1 | awk '{print $NF}'); os: $(. /etc/os-release && echo "$PRETTY_NAME")"
echo "mise: $(mise --version | awk '{print $1}'); scratch size: $(du -sh "$t" | cut -f1)"
echo "RESULT: completed"
EOF
```

Windows, in Windows PowerShell 5.1 (`powershell`, not `pwsh`). An earlier form of this block
ran successfully on a native host on 2026-12-04. This form adds what the owner asked for
afterwards (exit codes of direct invocations, an assertion that the older process is still
running, path checks before running or removing) and **has not been run**:

```powershell
& {
    $ErrorActionPreference = 'Stop'
    $tool = 'github:ArrushC/workstation'
    $older = '0.0.2'
    $names = 'MISE_CONFIG_DIR', 'MISE_DATA_DIR', 'MISE_CACHE_DIR', 'MISE_STATE_DIR', 'MISE_LOCKED'
    $saved = @{}
    foreach ($n in $names) { $saved[$n] = [Environment]::GetEnvironmentVariable($n, 'Process') }
    $start = Get-Location
    $t = Join-Path $env:TEMP ('ws-spike-' + [guid]::NewGuid().ToString('N'))
    $proc = $null

    function Step([string]$What, [string]$Command, [switch]$MayFail) {
        Write-Host "--- $What"
        $out = & cmd.exe /d /c "$Command 2>&1"
        $code = $LASTEXITCODE
        $out | ForEach-Object { Write-Host "    $_" }
        if ($MayFail) { Write-Host "    (exit $code)" }
        elseif ($code -ne 0) { throw "$What failed (exit $code)" }
    }
    # Only ever run or remove something inside this run's own scratch directory.
    function Assert-Inside([string]$Path) {
        $root = [IO.Path]::GetFullPath("$t\data\installs").TrimEnd('\') + '\'
        $full = [IO.Path]::GetFullPath($Path)
        if (-not $full.StartsWith($root, [StringComparison]::OrdinalIgnoreCase)) {
            throw "path is outside the scratch directory: $full"
        }
    }
    function Get-Version([string]$Exe) {
        Assert-Inside $Exe
        if (-not (Test-Path $Exe)) { throw "no executable at $Exe" }
        $line = & $Exe --version
        if ($LASTEXITCODE -ne 0) { throw "$Exe exited $LASTEXITCODE" }
        if ($line -notlike 'ws-spike * (*)') { throw "unexpected version output: $line" }
        return $line
    }

    try {
        Step 'clone the pin branch into a temp directory' "git clone -q --depth 1 --branch automation/ws-pin https://github.com/ArrushC/workstation.git `"$t\mise`""
        $env:MISE_CONFIG_DIR = "$t\mise"; $env:MISE_DATA_DIR = "$t\data"
        $env:MISE_CACHE_DIR = "$t\cache"; $env:MISE_STATE_DIR = "$t\state"
        [Environment]::SetEnvironmentVariable('MISE_LOCKED', $null, 'Process')
        Set-Location $env:TEMP

        Step 'install the pinned version' "mise install $tool"
        $new = (& cmd.exe /d /c "mise where $tool 2>nul" | Select-Object -Last 1)
        if ($LASTEXITCODE -ne 0 -or -not $new) { throw 'mise where failed' }
        $new = $new.Trim()
        Assert-Inside $new
        Write-Host ("pinned runs: " + (Get-Version "$new\ws-spike.exe"))
        Write-Host ("installed tools: " + ((Get-ChildItem -Directory "$t\data\installs").Name -join ', '))

        Step 'remove it again' "mise uninstall $tool"
        $env:MISE_LOCKED = '0'
        Step "install the older $older" "mise install $tool@$older"
        [Environment]::SetEnvironmentVariable('MISE_LOCKED', $null, 'Process')
        $old = Join-Path (Split-Path -Parent $new) $older
        Assert-Inside $old
        $proc = Start-Process -FilePath "$old\ws-spike.exe" -ArgumentList 'hold', '300' -PassThru -WindowStyle Hidden
        Start-Sleep -Seconds 1
        if ($proc.HasExited) { throw 'the older version did not stay running' }

        Step 'install the pinned version while the older one runs' "mise install $tool"
        if ($proc.HasExited) { throw 'the older process ended when the pinned version was installed' }
        Write-Host 'older still running: True'
        Write-Host ("pinned runs: " + (Get-Version "$new\ws-spike.exe"))
        Write-Host ("older runs:  " + (Get-Version "$old\ws-spike.exe"))

        Step 'uninstall the older version while it runs (may fail)' "mise uninstall $tool@$older" -MayFail
        Write-Host ("older directory still there: " + (Test-Path $old) + "; process still running: " + (-not $proc.HasExited))

        Stop-Process -Id $proc.Id -Force
        $proc.WaitForExit(5000) | Out-Null
        $proc = $null
        if (Test-Path $old) { Step 'uninstall the older version after it exited' "mise uninstall $tool@$older" }
        if (Test-Path $old) { throw 'the older version is still installed after its process ended' }
        Write-Host ("pinned still runs: " + (Get-Version "$new\ws-spike.exe"))
        Write-Host 'RESULT: completed'
    } catch {
        Write-Host "RESULT: stopped: $_"
    } finally {
        if ($proc -and -not $proc.HasExited) {
            Stop-Process -Id $proc.Id -Force -ErrorAction SilentlyContinue
            $proc.WaitForExit(5000) | Out-Null
        }
        foreach ($n in $names) { [Environment]::SetEnvironmentVariable($n, $saved[$n], 'Process') }
        Set-Location $start
        if ((Test-Path $t) -and $t.StartsWith($env:TEMP, [StringComparison]::OrdinalIgnoreCase)) {
            Remove-Item -Recurse -Force $t -ErrorAction SilentlyContinue
            if (Test-Path $t) { Write-Host "left behind, delete by hand: $t" }
        }
    }
}
```

The `hold` process ends by itself after 300 seconds if anything stops early.
