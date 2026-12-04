# ws in Rust: design and phase plan

Date: 2026-12-04. Status: for review. Nothing here is built yet.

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
crates/wsdev/         maintenance: lint, later the bumper; never released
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
| `wsdev` | Repository checks, later the version bumper. |

### 5.3 How ws is found

- Linux interactive shells: mise's activation puts the install directory on `PATH`; the `ws`
  shell function calls the binary directly. No shim, no `mise which`.
- Windows shells: the path is resolved once at provisioning (the existing generated init files),
  not per call. If that path is gone (an old shell after a cleanup), the wrapper resolves it
  again through mise, once.
- Hooks and tasks: resolved through mise once per task run. The hook tasks and `tasks/update`
  first make sure the pinned `ws` is installed (`mise install` of that one tool), as the
  launcher does. If that install fails, the pre-apply hook says `no pre-apply backup` and the
  apply goes ahead: the existing, stated rule for a check that cannot run.
- A shell whose pinned `ws` is not installed (a checkout moved by hand) has no `ws` on `PATH`
  on Linux. The wrapper then prints the one-tool install command and the launcher command.
- Native tasks that need `is_wsl`, a `config.local.toml` value or lingering call `ws`
  subcommands; `scripts/lib/bootstrap-fn.sh` and the shell copies go in phase 4.

The rc wrappers keep only what a child cannot do: `cd`, prompt insertion, completion binding.
The `WS_OUT` protocol (`cd\t<path>`, `insert\t<command>`) is unchanged.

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
- **Release inputs** are `crates/ws/**`, the workspace `Cargo.toml`, `Cargo.lock` and
  `rust-toolchain.toml`. `crates/wsdev/**`, dotfiles, configs and docs are not. (A `Cargo.lock`
  change made only for `wsdev` still counts: a rare, harmless extra release.)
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

The first pin: the spike merges the crate and workflow first, a release is published, and the
pin arrives as the first pin PR. `main` briefly has a release and no pin, which is harmless.

## 7. Compatibility

**The pin in a checkout names the binary that processes that checkout.** No other manifest.

- `ws check-repo <dir>` loads everything `ws` reads from a checkout (the action catalogue, the
  hook wiring it relies on, the files provisioning consumes) with strict parsing and exits
  non-zero on anything it does not understand.
- CI gate on every PR: install the *pinned, released* binary through mise and run
  `check-repo` on the PR's tree. `main` is therefore always loadable by the binary it pins.
- A change that needs new program behaviour lands in two steps:
  1. A PR with the Rust change and a version bump. The new binary accepts old and new data.
     CI tests it from source. Merge, release, pin PR appears.
  2. The data or config change goes in a PR opened after the pin PR has merged. Before the
     pin moves, the gate rejects it.
- Ordinary config and dotfile changes need no release and no commit equality: the embedded
  commit is for diagnostics only.
- A binary newer than the pin (a developer build) proceeds. A binary older than the pin
  refuses repo-processing commands and names the recovery command (section 8.4).

## 8. Update, handover, recovery

### 8.1 Sequence of `ws update`

1. Take the update locks (8.2). If held: say who holds them and stop.
2. `git fetch --prune`. Target is the upstream of the current branch. If the target is not
   `HEAD` or a descendant of it: stop with git's situation explained.
3. Export the target tree to a scratch directory. When `HEAD` already is the target, the
   checkout itself is the target tree and steps 3 and 7 do nothing; 4 to 6 still run.
4. If the target's mise pin differs from the installed mise: run the *exported* launcher's
   mise-only entry (it verifies the pinned hash; on Windows it already renames a running
   `mise.exe`). A newer mise accepts the old config, so nothing is broken if later steps stop.
5. Read the target's `ws` pin. If that version is not installed: `mise install` it against the
   exported config and lock. Failure: stop.
6. Run the target's binary: `ws check-repo <export>`. Failure: stop.
7. `git merge --ff-only <target>`. Git refuses if local edits would be overwritten; stop.
8. If the required version is not the running one: hand over (8.2) and exit with the child's
   status. The child starts at step 9; it does not fetch again.
9. miserc, sudo skip decision, disk check, `mise bootstrap` (all hooks, as today).
10. On success record the pair `{commit, ws version}` as `current`, moving the old `current`
    to `previous`.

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

`ws update`, `ws bootstrap` and `ws apply` take session then worker, non-blocking. No other
command takes them, so the `ws` commands that hooks run inside `mise bootstrap` (baseline
snapshot and record, environment sync, settings merge) are never refused by their own parent.

Handover is the same on both OSes: spawn the required binary as a child and wait (no process
replacement, so there is one code path and Windows needs no special case).

1. The parent writes a handover record `{nonce, parent pid, target version, commit}`, releases
   the worker lock, and spawns the child with the nonce in its environment.
2. The child takes only the worker lock, then checks: the record's nonce matches, its own
   version is the target version, `HEAD` is the recorded commit, and the session lock is held
   by someone else. Any mismatch: exit with an error, do nothing.
3. A child started by handover never hands over again.
4. The parent waits, removes the record, releases the session lock, returns the child's status.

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
- **A checkout moved by hand** (`git pull` outside ws) to a revision needing a newer binary:
  `mise run update` still works, because the task installs the pinned `ws` first. A `ws`
  started some other way and older than the pin refuses repo-processing commands and prints
  that command; on Linux the shell wrapper prints it when no `ws` is on `PATH` (5.3).
- **Last resort, independent of ws and of mise loading its config**: rerun `bootstrap.sh` or
  `bootstrap.ps1`. It needs git and curl only, and reinstalls the pinned mise and `ws` for the
  checkout as it stands.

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
  clippy, rustfmt). mise is told to read that file for `rust`, so it applies only when working
  inside the checkout: the toolbelt install, which runs from the home directory, never sees
  it, and `mise install rust` in the checkout adds it. CI reads the same file. A toolchain bump
  is a release input, so it is a deliberate PR with a version bump, not a weekly bumper item.
  If the spike shows mise cannot do this under `locked = true`, the fallback is a lazy `rust`
  pin in `config.toml` as a named exception to the "only cht.sh is lazy" rule.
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
| 1 | Foundation; `check-repo`; baseline hooks; then dotfile core (status, apply, reconcile, backups); wrappers call the binary, which forwards unported commands to `ws.py` | 0 | Python baseline hooks, "no python3 yet" paths |
| 2 | Rest of the CLI: palette, help, completion, open, resume, runs, bench, backup, services, debug | 1 | `scripts/ws/`, the forwarding, the 3.6 rules |
| 3 | Dependency environments, Claude settings merge, tool-memory block | 1 | `tool-env.py`, merge wrappers and jq filter |
| 4 | Bootstrap and update: `ws bootstrap`, `ws update` with 8.1 to 8.4, launchers reduced, Windows launcher files, asymmetries resolved the Linux way | 1, 3 | duplicated policy in both launchers, `bootstrap-fn.sh`; `tasks/update` and `update.ps1` shrink to "install the pinned ws, run `ws update`" |
| 5 | Health on both OSes | 1 | `tasks/health` |
| 6 | `wsdev lint` for structured checks; zsh/bash common file | 2, 4 | the bash checks it replaces, parity checks made moot |
| 7 | Version bumper in `wsdev` | 6 | `bump-versions.sh` |
| 8 | README split, `CLAUDE.md`, memory | all | superseded docs |

The forwarding in phase 1 is the one temporary mechanism; it is deleted in phase 2.

**Existing hosts crossing a phase.** Today's `tasks/update` pulls and then re-runs the pulled
copy of itself, so that file and `update.ps1` stay for good as the task entry: a few lines that
install the pinned `ws` and run `ws update`. A host on any earlier revision therefore updates
across phase 1 and phase 4 with a plain `ws update`; no one-time code is involved.

### Phase 0: distribution spike

Scope: a crate whose only command is `ws --version` (and a `check-repo` that accepts
everything), the release workflow, the pin entry and locks, and the checks below. No port.

Owner actions needed first: enable immutable releases; create the GitHub App and store its ID
and key as repository secrets.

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

- mise behaviour in criteria 4, 5, 6, 9 and 10 (read from documentation and help text, not run).
- Everything on Windows: nothing was executed there during the investigation.
- Check Point's reaction to a new unsigned executable.
- A native (non-WSL) EL9 host: none identified; containers stand in until one is.
- Where lint's 33 s goes: not profiled.

## 16. Left to the builder

Module internals; error type layout; test fixture helpers; the exact text of messages (except
the hook strings tests already pin); how the pin job edits the pin (the bumper's existing
editing path is the obvious one); cache configuration in CI; the name of the cleanup command.
