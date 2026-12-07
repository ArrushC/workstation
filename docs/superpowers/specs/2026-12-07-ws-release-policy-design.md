# ws release policy: which changes need a release

**Status: approved by the owner on 2026-12-07** (approach A, `crates/ws/src/hooks/`,
in-source test modules stay inputs, `Cargo.lock` stays a whole-file input), with two
refinements asked for and written in below: the production build names the one shipped
binary (section 5), and the guard covers constructed include paths, traversal, symlinks and
`#[path]`, and says what it is not (section 6). Implementation is a separate pull request.

## Why

Today every change under `crates/ws` is a release input, tests included. Stage 8's test
repair (0.1.8) and stage 9.2's test changes (0.1.10) each published and pinned an executable
identical in behaviour to the one before it. The owner has decided:

- A change that can affect the shipped executable requires a release.
- An independent test-only change does not.
- The boundary is drawn by where files live, not by reading source to classify it.
- Release integrity, attestations, the compatibility gate and immutable releases are not
  weakened to get there.

## How it works today

One list decides everything, `RELEASE_INPUTS` in `crates/wsdev/src/release.rs`:

```
crates/ws   Cargo.toml   Cargo.lock   rust-toolchain.toml   .cargo/config.toml
.github/workflows/ws-release.yml
```

Four things read it:

| Reader | What it does with the list |
|---|---|
| `wsdev version-check` (CI job `version-rule`, every pull request that touches `crates/**` and the rest) | `git diff` of these paths between the highest `ws-v*` tag and HEAD; if they differ, the declared version must be higher than that tag |
| `ws-release.yml` `on.push.paths` | a push to `main` touching one of them starts a release run (it also runs daily) |
| `wsdev release-state` (the release run's `plan` job) | declared version unpublished: publish (or stale, if a higher one exists). Published: `git diff` of these paths between that version's tag and HEAD decides duplicate (same inputs, nothing to do) or conflict (two changes claimed one version, fail) |
| `crates/wsdev/tests/workflows.rs` | holds the workflow's path filter equal to the list, and `ws-ci.yml`'s triggers to covering it |

What the shipped executable is actually built from (`cargo build --release --locked -p ws`,
only the `ws` binary is packaged):

- `crates/ws/src/**` and `crates/ws/build.rs`;
- `crates/ws/Cargo.toml`, the workspace `Cargo.toml`, `Cargo.lock`;
- `rust-toolchain.toml`, `.cargo/config.toml`;
- `ws-release.yml` (it sets the build's environment, target and packaging);
- **five files under `crates/ws/tests/fixtures/hooks/`**, embedded with `include_str!` by
  `src/checkrepo.rs`: the four hook files the gate compares a tree's hooks with, and
  `dotfiles-snapshot.today`. These are production data that happen to live under `tests`.

What is under `crates/ws/tests` and cannot reach the executable: the integration tests
(`*.rs`), their support programs (`support/wsfake.rs`, `support/wsstore.rs`: separate
binaries, built with the package, never packaged) and one fixture read at run time by a
unit test (`fixtures/mise-2026.12.0-dot-status.json`).

## Approaches considered

**A. Move what is embedded into `src`, then make the rule a list of directories.**
(Recommended.) The five embedded fixtures move to `crates/ws/src/hooks/`. After that, "can
affect the executable" and "is listed" are the same statement, with no exception to
remember: `crates/ws/tests/**` is test-only by construction. One small check keeps it so:
nothing in `src` or `build.rs` may embed a file from outside `src`.

**B. Keep the files where they are; list `crates/ws/tests/fixtures/hooks` as an input and
leave the rest of `tests` out.** Fewer files move. But the boundary then runs through the
middle of a directory called `tests`, the next embedded fixture has to be remembered and
added by hand, and the check that enforces it has to know a list of exceptions. This is
the arrangement the owner asked to avoid ("do not broadly exclude `crates/ws/tests`" is
satisfied, but by an exception list, not by structure).

**C. Decide by the artefact: build it and compare with the last release.** Exact in
principle. Rejected: the build embeds the commit id, so two builds of unchanged source
differ; making builds reproducible across runners is a project of its own; and the version
rule would need a release build on every pull request.

**D. Classify source: ignore `#[cfg(test)]` modules and test-only items inside `src`.**
Rejected as the owner directed. It needs a Rust parser or a fragile text rule, and a
mistake in it ships an unreleased change.

## The proposed policy

### 1. The release inputs

```
crates/ws/src            everything the program is compiled from, embedded data included
crates/ws/build.rs       the build script
crates/ws/Cargo.toml     the package: dependencies, features, targets
Cargo.toml               the workspace: profile, lints, members
Cargo.lock               the exact dependency versions
rust-toolchain.toml      the compiler
.cargo/config.toml       target directory and link flags
.github/workflows/ws-release.yml   how it is built, attested and packaged
```

A change to any of these needs a version bump, publishes a release and is followed by its
pin, exactly as now.

### 2. Not release inputs

`crates/ws/tests/**`: integration tests, their support programs, and fixtures only tests
read. A change here runs all of CI and needs no version bump, no release and no pin.

`crates/wsdev/**` stays as it is today: not an input (it is never shipped).

### 3. In-source test modules stay release inputs

Sixteen files in `src` hold a `#[cfg(test)]` module. A change to one of them is a change to
a file in `src`, and it needs a release, even when only the test module changed. This is
the conservative side of the line and it is deliberate: telling the two apart would mean
approach D.

The practical consequence is a convention, not a mechanism: a new test that does not need
private access goes in `crates/ws/tests`; unit tests that must sit beside private code stay
where they are and cost a release when they change. No existing test is moved for this.

### 4. Embedded fixtures move into `src`

`crates/ws/tests/fixtures/hooks/{dotfiles-snapshot, dotfiles-baseline, dotfiles-
snapshot.today, ws-dotfiles-snapshot.ps1, ws-dotfiles-baseline.ps1}` move to
`crates/ws/src/hooks/`, same names, same bytes. What follows them:

| Reader | Change |
|---|---|
| `src/checkrepo.rs` | five `include_str!` paths |
| `tests/checkrepo.rs`, `tests/native_hook.rs`, `tests/native_hook_windows.rs` | the path they read the same files from |
| `scripts/check-invariants.sh` `check_ws_hooks` | the directory it compares the four live hook files with |
| `scripts/check-ps.ps1` | the two `.ps1` paths it lints |
| `CLAUDE.md`, README | the path named |

The rule for changing a hook does not change: change the file the binary embeds, release a
`ws` that knows it, merge its pin, then copy it to the live hook.

`fixtures/mise-2026.12.0-dot-status.json` stays under `tests`. It is read from disk by a
unit test and is not in the executable. The check in section 6 is written so that reading
a test fixture at run time from a test module is allowed and embedding one is not.

### 5. Manifests, lock file, toolchain, build script

All remain inputs, whole files, with no attempt to tell a "test-only" edit from a real one:

- `crates/ws/Cargo.toml`: a `[dev-dependencies]` or test-binary edit needs a release. Rare,
  and the file also decides the shipped binary's dependencies and features.
- `Cargo.lock`: shared with `wsdev`, so a `wsdev`-only dependency change needs a release
  too. Accepted for simplicity.
- `build.rs`, `rust-toolchain.toml`, `.cargo/config.toml`, `ws-release.yml`: as today.

**The production build names the one binary it ships.** The release workflow's build
becomes

```
cargo build --release --locked -p ws --bin ws --target "$TARGET"
```

Today it builds the whole package, which also compiles `wsfake` and `wsstore` (the
test-support programs under `tests/support`) in release mode and then discards them. With
`--bin ws` the production build compiles nothing under `crates/ws/tests`. The test jobs are
unchanged: `cargo test` still builds the support programs where the suites need them. A
workflow test holds the release build to this form.

### 6. One guard for the boundary

A test in `crates/wsdev/tests` (where the workflow rules already live) reads the text of
every `.rs` file under `crates/ws/src` and of `crates/ws/build.rs`. It is a text check on a
handful of constructs, with no Rust parser behind it, and it is deliberately strict: what
it cannot show to be inside the boundary, it rejects.

**Where it looks.** `crates/ws/src` in this checkout, and that directory itself: if
`crates`, `crates/ws` or `crates/ws/src` is a symbolic link, is not a directory, or
resolves to anywhere but that place in the checkout, the guard stops there and says so
(a link in its place would move the boundary, and everything below would be checked
against the wrong tree). `crates/ws/Cargo.toml`, `crates/ws/build.rs`, the workspace
`Cargo.toml` and `.cargo/config.toml` may not be links either. While walking the source,
a directory that cannot be listed, an entry that cannot be read and a file that cannot be
examined or read are each reported; nothing is passed over as though it were not there.

**What it looks for.** Every use of `include_str!`, `include_bytes!` or `include!`, and
every `#[path = …]` attribute, wherever it appears in those files (test modules included:
no attempt is made to tell them apart).

**What it accepts.** Only this: the argument is one plain string literal and nothing else;
the path in it is relative; resolved from the directory of the file that names it, it
stays inside `crates/ws/src`; and the file it names exists there as a regular file.

**What it rejects, each with the reason printed:**

| Case | Why |
|---|---|
| The argument is built, not written: `concat!(…)`, `env!(…)`, a constant, any macro or expression | the path cannot be read from the text, so it cannot be shown to be inside. Rejected even if it would resolve inside |
| An absolute path, or one that starts from `CARGO_MANIFEST_DIR` or `OUT_DIR` | the same |
| A path whose `..` components take it out of `crates/ws/src` at any point, even if it comes back in | traversal: the simple rule is "never leaves", not "ends up inside" |
| A path that resolves, after symbolic links are followed, outside `crates/ws/src` | a link inside `src` pointing at `tests` would pass a purely textual check |
| Any symbolic link anywhere under `crates/ws/src`, whether or not something includes it | simpler than reasoning about which links matter; there are none today |
| `#[path = …]` leading outside `crates/ws/src` | a module compiled into the program from outside the boundary |
| A named file that does not exist | a typo must not pass as "nothing found" |
| `include!` of a file that is not `.rs` | included code is only read by this check if it is a `.rs` file under `src` |
| `path` set inside a larger attribute (`cfg_attr(…, path = …)`), on one line or wrapped over several | not `#[path = "…"]` alone, so it is not read |

The macro is found however it is written: `std::include_str!`, `include_str !`,
`include_str![…]`.

**Build script and Cargo configuration.** These can reach files without any `include`. The
guard therefore also holds, by text:

- `crates/ws/build.rs` uses none of the constructs above and does not name `tests` at all
  (today it reads two environment variables and asks git for the commit);
- the Cargo files are read as TOML, so that what they mean is checked and not how a line
  happens to be written (quoting, inline tables, key order and spacing decide nothing; a
  file that is not TOML is itself a finding). In `crates/ws/Cargo.toml`:
  - the build script is `build.rs`;
  - `[lib]` and every `[[bin]]` are built from inside `src/` (or have no `path`, which is
    Cargo's default there), with one exception, by target: the binary named `wsfake` may
    be built from `tests/support/wsfake.rs` and the binary named `wsstore` from
    `tests/support/wsstore.rs`, each from that one file. The exception belongs to those
    two targets. The `ws` binary, the library or any other target naming either file, the
    two files swapped, or a third program under `tests/support` is refused. They are the
    reason for section 5's `--bin ws`: built for the test suites, no part of the
    production build;
  - no entry of `[dependencies]`, `[build-dependencies]` or their `[target.….…]` forms,
    and nothing under `[patch]` or `[replace]`, has a `path`: a path dependency would make
    another directory part of the program without its being a release input;
  - `[dev-dependencies]`, `[[test]]`, `[[bench]]` and `[[example]]` are not the program's
    and are not read.
- the workspace `Cargo.toml` and `.cargo/config.toml` set no `path` or `paths` anywhere
  and name nothing under `tests`.

A path that is needed is added to `RELEASE_INPUTS` and allowed in the guard in the same
change.

**What this guard is, and is not.** It is a regression safeguard against the mistakes that
are likely here: embedding a test fixture again, pointing a module at a file under `tests`,
linking one in. It is not a proof that the shipped executable depends on nothing outside
the release inputs. A build script could read any file at build time, a dependency's build
script could, a procedural macro could, and none of that is visible to a text check. The
rule that holds beyond what the guard can see is a rule for people and review: **build
scripts and Cargo configuration must not introduce a dependency on a path that is not a
release input.** A change that needs one adds the path to `RELEASE_INPUTS` in the same
commit. No general dependency analysis is proposed.

It also asserts the positive: the five hook files exist under `src/hooks`, and they are
the files `checkrepo.rs` embeds.

**Known edges of a text check** (from the independent review of the implementation; none
occurs in the tree today):

- It errs towards refusing. A use of one of these macros in a trailing comment, a block
  comment or a string, a raw string or a trailing comma as the argument, or an attribute
  whose text happens to hold `path =` (an error-message attribute, say) is refused although
  harmless, and has to be written differently.
- It reads attributes that start a line. `mod a { #[path = "…"] mod b; }` written on one
  line would not be seen; `cargo fmt`, which CI enforces, does not leave it on one line.
- A `#[path]` inside an inline module is resolved from the file's directory, which is
  shallower than the compiler's base: it can refuse a legitimate path, never accept an
  escape.

### 7. The four readers stay consistent, from one list

`RELEASE_INPUTS` remains the single list. Nothing else is given a list of its own.

| Reader | After the change |
|---|---|
| `version-check` | same code, the narrower list: a tests-only diff against the highest tag is no diff, so no bump is asked for; a `src` diff still is |
| `ws-release.yml` paths | the same narrower list (the existing test holds them equal): a tests-only push to `main` starts no release run |
| `release-state` | same code: after a tests-only merge the declared version is published and its inputs equal the tag's, so the daily run says **duplicate** and does nothing. A `src` change without a bump is still **conflict**, and still fails |
| `ws-ci.yml` triggers | unchanged: `crates/**`, so every test still runs on a tests-only change. A new assertion holds that: the CI filter must cover `crates/ws/tests` whether or not it is an input |
| `ws-compat.yml` | unchanged: it runs on every pull request |
| The pin scripts | unchanged: they move the pin only to a published release, and a tests-only change publishes none |

### 8. Historical releases

- No published release is touched, rebuilt or re-tagged. Tags `ws-v0.0.1` to `ws-v0.1.10`
  stay as they are, immutable.
- Released binaries embed their hook forms; none reads `crates/ws/tests/fixtures` from a
  checkout. (They do read `crates/ws/src/dotfiles/store.rs` from the tree for the baseline
  format, which stays where it is.) So every released binary's `check-repo` gives the same
  answer for a tree before and after the move. To be confirmed in the implementation by
  running the pinned binary's gate on the moved tree, as stage 9.2 did.
- **The change itself needs one release.** Moving the fixtures changes `src` (new files, and
  the `include_str!` paths in `checkrepo.rs`), which is a release input under the old rule
  and the new. So the implementing change carries a bump to 0.1.11, publishes it and is
  followed by its pin. That release is the last one a test-only reason can cause.
- **The comparison with old tags stays sound.** After the move, a diff of `crates/ws/src`
  between an old tag and HEAD includes the fixtures' arrival in `src`, so the transition
  can never look like "no change". From 0.1.11 on, both sides of every comparison have the
  fixtures in `src`.
- **The list and the move land in one commit.** If the list were narrowed first, a change to
  an embedded fixture still under `tests` would need no release. The guard in section 6
  makes that order impossible to merge: it fails while anything in `src` embeds from
  outside it.

### 9. Regression coverage

In `crates/wsdev` (unit tests on the rule, and tests that build a scratch git repository
with a tag, as `version-check` and `release-state` are run for real):

Must require a release (version check fails without a bump; release state is conflict if
the version is already published):

1. a change to a file in `crates/ws/src`;
2. a change to an embedded hook file in `crates/ws/src/hooks`;
3. a change only inside a `#[cfg(test)]` module of a file in `src`;
4. `crates/ws/build.rs`;
5. `crates/ws/Cargo.toml`, including a `[dev-dependencies]`-only edit;
6. the workspace `Cargo.toml`; `Cargo.lock`; `rust-toolchain.toml`; `.cargo/config.toml`;
7. `.github/workflows/ws-release.yml`.

Must not require a release (version check passes with the version unchanged; release state
is duplicate):

8. a change to an integration test in `crates/ws/tests`;
9. a new file under `crates/ws/tests`, a support program included;
10. a change to `crates/ws/tests/fixtures/mise-2026.12.0-dot-status.json`;
11. a change under `crates/wsdev`;
12. several of 8 to 11 together.

Must hold whatever the change:

13. `ws-release.yml`'s path filter equals `RELEASE_INPUTS` (exists; updated for the new list);
14. `ws-ci.yml`'s triggers cover every release input **and** `crates/ws/tests` (the second
    half is new);
15. the guard of section 6 (new), shown on scratch copies of the source tree to pass as the
    tree is and to fail, each with its own message, on: `include_str!("../tests/x")`; a path
    that leaves `src` and comes back; an absolute path; `include_str!(concat!(…))`;
    `include_bytes!(env!(…))`; `#[path = "../tests/x.rs"]`; a symbolic link under `src`; a
    name that does not exist; `tests` named in `build.rs`; a third `tests/` path in a manifest;
15a. the release workflow's build step is `cargo build --release --locked -p ws --bin ws`
    (new);
16. the four live hook files equal the embedded ones at their new path (`check_ws_hooks`,
    exists; path updated);
17. the released, pinned binary's `check-repo` accepts the tree (the `pinned-binary` jobs,
    exist).

## What does not change

- How a release is built, attested, published and made immutable.
- The gate, its seven contracts and what it compares exactly.
- The pin: only to a published release, only forwards, merged only on the owner's word.
- The requirement that a production change raises the version, checked on every pull request.
- Every CI test running on every change under `crates/`.

## Risks, and what answers each

| Risk | Answer |
|---|---|
| A file the executable embeds ends up outside the inputs again | the guard (section 6, test 15), which is a safeguard and not a proof; beyond it, the stated rule for build scripts and configuration, and review |
| The production build compiles code from `tests` | `--bin ws` (section 5, test 15a) |
| A test-only change alters the executable some other way (a feature flag, a manifest) | manifests and the lock stay inputs whole (section 5) |
| The path filter, the rule and the release-state check drift apart | one list; the existing equality test |
| A tests-only change merges without its tests having run | CI triggers are unchanged and now asserted to cover `crates/ws/tests` (test 14) |
| The move changes what an old binary thinks of a tree | no released binary reads the fixture paths from a tree; confirmed by running the pinned gate on the moved tree |

## Decided by the owner (2026-12-07)

1. Approach A.
2. `crates/ws/src/hooks/` for the embedded hook forms.
3. In-source test modules stay release inputs.
4. `Cargo.lock` stays a whole-file input, changes attributable to `wsdev` included.
5. The production build is `--bin ws`.
6. The guard is strict about what it cannot establish, and is documented as a safeguard.

## Implementation outline

One pull request, release 0.1.11, then its pin:

1. the new regression tests in `crates/wsdev`, failing where they describe the new rule;
2. the move of the five files (bytes unchanged), the paths that follow them, the narrowed
   list and workflow filter, and `--bin ws`, in one commit;
3. the pinned 0.1.10 gate run on the moved tree before merging;
4. documentation: README ("Releasing"), `CLAUDE.md`, the design's section 6.2.

Phase 2 is not part of this and is not started.

## As implemented (release 0.1.11)

One commit moves the five files (their SHA-256 unchanged), updates every reader, narrows
`RELEASE_INPUTS` and the workflow filter, and makes the production build `--bin ws`.

- The guard is `wsdev::boundary` (`crates/wsdev/src/boundary.rs`), run on the checkout and
  on scratch layouts by `crates/wsdev/tests/boundary.rs`.
- The rule is run for real on scratch git repositories by
  `crates/wsdev/tests/release_rule.rs`: eleven production changes each need a higher
  version and are `conflict` against a published one; seven test-only changes need neither
  and are `duplicate`; `stale`; a run of releases with test-only changes between them; and
  the move itself against a tag with the old layout.
- On a scratch clone of this repository with its real tags: the reorganisation with the
  version left at 0.1.10 fails the version check and is `conflict`; at 0.1.11 it passes and
  is `publish`; after a (scratch) 0.1.11 tag, changes to an integration test, a new test
  fixture, a support program and `wsdev` together pass and are `duplicate`; an embedded
  hook form, a `#[cfg(test)]` module in a source file, and a lock change made for `wsdev`
  alone each fail and are `conflict`.
- The released 0.1.10 gate accepts the reorganised tree.

Looking back with the new list: between `ws-v0.1.7` and `ws-v0.1.8` nothing under
`crates/ws/src` changed, so 0.1.8 would not have been needed. 0.1.10 would still have been:
it added a test inside `src/dotfiles/diffs.rs`, which section 3 keeps as a release input.

## The owner's corrections to the guard, and the release (2026-12-07)

Before #204 merged, two corrections to the guard were asked for and made (sections 6's
"Where it looks" and the Cargo files read as TOML describe the result):

- the source directory, the package directory and `crates` must each be that directory in
  the checkout and not a link, the Cargo files and the build script may not be links, and
  whatever cannot be listed or examined during the walk is reported;
- the `tests/support` exception belongs to the binary targets `wsfake` and `wsstore`, each
  from its own file, read from the manifest's structure; the `ws` binary, the library or any
  other target naming those files is refused however the manifest is written.

#204 merged as `65599fa`. `ws-v0.1.11` was published from that commit: the tag points at it,
the release is immutable, both assets pass attestation verification against
`ws-release.yml`, the Linux archive holds one entry (`ws`, 1,704,792 bytes) and the Windows
archive one (`ws.exe`, 1,790,976 bytes), and the binary reports `ws 0.1.11 (65599fa1400d)`.
The pin (#205) changed `config.toml`, `mise.lock` and the generated tool list only; its
checksums are the downloaded assets'; its `pinned-binary` jobs installed 0.1.11 cold on
AlmaLinux 8, AlmaLinux 9 and Windows and ran its gate and hooks. It merged as `278e665` on
the owner's word; lint, ws-ci, ws-compat and disk-budget pass on `main` there.

## Deployed (2026-12-07)

On the hosts themselves, through the existing SSH and WSL interop, no elevation asked for
(the system steps skipped on WSL and RHEL with `--skip packages,files`, as before). Each
host went from `3561140` (0.1.10) to `0f9cba4`, the generated disk-budget commit after the
pin.

| | WSL (AlmaLinux 9) | RHEL 8.10 | Windows 11 |
|---|---|---|---|
| Ordinary update | exit 0; `.gitignore` alone stashed and put back, both local files' SHA-256 equal the independent backup | exit 0; tree clean | exit 0; tree clean |
| Pre-apply hook, read from that update's output | installed 0.1.11, then "nothing to back up (109 managed file(s) checked…)" | the same, 109 files (captured on the host this time, so observed, not inferred) | the same, 120 files |
| Post-apply hook; activation | "dotfile baselines updated (1)"; "now names ws 0.1.11" | the same | the same |
| Active executable | `ws 0.1.11 (65599fa1400d)`, the link to mise's 0.1.11 install, SHA-256 equal to the release's binary | the same, same SHA-256 | the same version; the active copy equals mise's install and the release's `ws.exe`; the other launchers there untouched |
| `ws check-repo` of the live checkout | exit 0 | exit 0 | exit 0 |
| The hook forms in the checkout | `crates/ws/src/hooks` (5 files); the old directory gone | the same | the same |
| State | 3 backup sets and 109 baselines, before and after | 5 and 109 | 9 and 120 |
| A new shell: `status --json`, `reconcile --list`, a usage error, `help`, `complete re`, `actions --json`, `open --cd` | 0, 0 ("Nothing to reconcile"), 2, 0, `reconcile record resume`, 0, the shell moved | the same | the same (PowerShell with the profile) |
| The pre-9.1 function: a native command and `help` | 0 and 0 | 0 and 0 | 0 and 0 (the function, not the shim) |

Not repeated: the phase 1 acceptance suite, the interactive pty checks, `wsa`.

## Closed, with one item kept open

The release-policy refinement is complete: designed, approved, implemented, released as
0.1.11, pinned and deployed.

**Outstanding verification (not a blocker, by the owner's decision):** a real test-only
change has not yet gone through under the new rule. The next genuine, independent
improvement under `crates/ws/tests` is to show: CI runs the suites, `version-rule` passes
with the version unchanged, no release run publishes anything, and `wsdev release-state`
answers `duplicate`. No change is to be made only to demonstrate it.
