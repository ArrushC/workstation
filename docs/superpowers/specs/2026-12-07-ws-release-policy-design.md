# ws release policy: which changes need a release

**Status: a proposal for the owner's approval. Nothing here is implemented.**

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

### 6. One guard for the boundary

A test in `crates/wsdev/tests` (it already holds the workflow rules) reads every file under
`crates/ws/src` and `crates/ws/build.rs` and fails if an `include_str!`, `include_bytes!`,
`include!` or `#[path = …]` names a path that leaves `crates/ws/src`. It is a text match on
four constructs, not a classification of code. Its purpose is the one failure the new rule
could otherwise allow: someone embedding a file from `tests` again, so that a "test-only"
change alters the executable unreleased.

It also asserts the positive: the five hook files exist under `src/hooks` and are the ones
`checkrepo.rs` embeds.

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
15. nothing in `src` or `build.rs` embeds a file from outside `src` (new; section 6), shown
    to fail on a planted `include_str!("../tests/…")`;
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
| A file the executable embeds ends up outside the inputs again | the guard (section 6, test 15) |
| A test-only change alters the executable some other way (a feature flag, a manifest) | manifests and the lock stay inputs whole (section 5) |
| The path filter, the rule and the release-state check drift apart | one list; the existing equality test |
| A tests-only change merges without its tests having run | CI triggers are unchanged and now asserted to cover `crates/ws/tests` (test 14) |
| The move changes what an old binary thinks of a tree | no released binary reads the fixture paths from a tree; confirmed by running the pinned gate on the moved tree |

## Left for the owner

1. **Approve A, or choose B.** A moves five files and gives a rule with no exceptions; B
   moves none and gives a rule with one. This proposal recommends A.
2. **`crates/ws/src/hooks/` as the name** for the embedded hook forms' new home.
3. **In-source test modules stay release inputs** (section 3). The alternative is to move
   unit tests out of `src` over time, which is a larger change than this policy and is not
   proposed.
4. **`Cargo.lock` shared with `wsdev`** stays a whole-file input (section 5).

## Implementation outline, if approved

One pull request, release 0.1.11, then its pin:

1. the new regression tests in `crates/wsdev`, failing where they describe the new rule;
2. the move of the five files, the paths that follow them, the narrowed list and workflow
   filter, in one commit;
3. the pinned 0.1.10 gate run on the moved tree before merging;
4. documentation: README ("Releasing"), `CLAUDE.md`, the design's section 6.2.

Phase 2 is not part of this and is not started.
