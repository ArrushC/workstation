# ws Phase 0: acceptance evidence

Status: complete (2026-12-04). Verdict: proceed to phase 1, on the owner's approval. Criteria are those of the design's section 14, Phase 0.
Every entry is labelled **verified** (run; where and what it printed), **from documentation**
(read, not run) or **not testable here**. Runs are in `ArrushC/workstation` Actions.

## Verdict

All eleven criteria were run. Ten pass. One (10) passes in part: the toolchain stays out of the
toolbelt and CI builds with it, but mise will not install it under `locked = true`; a
one-command alternative works and the owner has accepted it as a development-only exception.
The three criteria that would have sent the design back (4, 5, 6) pass.

**Recommendation: proceed to phase 1.** GitHub Actions built and attested the program three
times without a manual step, GitHub Releases published it immutably, and mise installed it by
locked checksum on EL8, EL9, WSL and Windows with nothing else present. A failed publication
left nothing published and recovered on a rerun.

## Results

| # | Criterion | Label | Result |
|---|---|---|---|
| 1 | A version bump produces a published, immutable, attested release with no manual step | verified (GitHub Actions, three releases) | pass |
| 2 | A rerun for a published version changes nothing; a run that fails mid-way publishes nothing and recovers on rerun | verified | pass |
| 3 | The pin PR is opened by the App and its checks run without approval | verified | pass |
| 4 | `mise lock` verifies the attestation and records provenance for both platforms | verified | pass |
| 5 | With only git and curl, "install mise, then install the one tool" works under `locked = true` before `miserc.toml` exists and installs nothing else | verified (EL8 and EL9 containers; WSL) | pass |
| 6 | Installing from a scratch copy of config and lock lands in the normal install directory | verified (EL8 and EL9 containers) | pass |
| 7 | The binary runs on EL8, EL9, WSL, Windows, from PowerShell 5.1 and from a hook before the tools phase | verified, including a native RHEL 8.10 host with a directory account and a native Windows host | pass |
| 8 | Windows: N+1 installs while N runs; endpoint security does not interfere | verified (native Windows host) | pass |
| 9 | `mise prune` with the exclusion keeps a non-pinned version; `mise uninstall` removes it | verified (EL8 and EL9 containers) | pass |
| 10 | The Rust pin stays out of the toolbelt; a developer can add it; CI builds with it | verified; the locked install is refused, a scoped alternative works | partial, accepted |
| 11 | A tampered checksum fails the install | verified (EL8, EL9 containers; Windows runner) | pass |

## Outstanding limitations

- **Native EL9 outside WSL**: not testable here (no such host identified). EL9 is covered by
  containers and by WSL AlmaLinux 9.8.
- **Cold start on a real machine**: criterion 5 ran in clean containers. On the real hosts
  mise was already installed; a first-ever bootstrap of a real machine is a phase 4 test.
- **The placeholder is not the program**: it resolves no user, opens no files and runs for
  milliseconds. That a static musl binary starts under an SSSD account is verified; that the
  real `ws` never looks a user up through libc is a phase 1 rule with its own test.
- **Endpoint security** was quiet for a 250 KB placeholder on one Windows laptop on one day.
  A larger binary that spawns processes and rewrites dotfiles may be judged differently.
- **Token-less install on Windows**: the Linux legs ran with an empty environment; the
  Windows runner had a token from the mise action, and the owner's laptop may have one too.
- **Rust through mise** needs lock mode off for that one command (accepted). Phase 1 wraps it
  in a task and checks that the overrides appear nowhere else.
- **`check-repo` is a placeholder** and gives no compatibility guarantee until phase 1.
- **The pin PR (#175) is unmerged by design.** No workstation has the tool pinned; the
  "pin merged, hosts update" path is first exercised in phase 1.
- **Deferred review minors** (accepted for phase 0, to revisit before production use): the
  Rust CI also runs on toolbelt bumps; a hand-pushed `ws-v*` tag with no release reads as
  published; re-running an old unpublished run would publish a lower version that GitHub marks
  "Latest" (the pin is unaffected); unauthenticated mise in CI containers could meet GitHub's
  anonymous rate limit.
- **Repository rules** recommended in the design (6.3) are not enabled; that is the owner's
  decision.

## Detail

**1. Release.** Merge of #174 (`b1a6020`) started run 47333245224 with no manual step; all nine
jobs succeeded. The same happened unattended for 0.0.3 (#178, `6fe19e7`, run 47348314653:
published, immutable, both assets, pin PR moved to 0.0.3). `gh release view ws-v0.0.1`: not a draft, `isImmutable: true`, target
`b1a6020`, assets `ws-0.0.1-x86_64-unknown-linux-musl.tar.gz` (209,150 bytes) and
`ws-0.0.1-x86_64-pc-windows-msvc.zip` (125,022 bytes). `gh attestation verify <asset> --repo
ArrushC/workstation` exits 0 for both; the attestation names
`.github/workflows/ws-release.yml @ refs/heads/main`. The downloaded Linux binary prints
`ws-spike 0.0.1 (b1a6020cbacc)`, is 422,688 bytes, `static-pie linked`, and starts in
0.29 ms ± 0.11 ms (hyperfine, WSL).

**2. Duplicate, and failure with recovery.** Manual dispatch, run 47334286566: `plan` printed
`ws 0.0.1: duplicate`; test, build, smoke and publish were skipped; the pin job printed
`highest release: 0.0.1; pin PR branch: 0.0.1` and left PR #175 at the same head commit.

Failure: with the repository variable `WS_RELEASE_INJECT_FAILURE=draft` set by the owner, the
merge of #177 (`72d345b`, version 0.0.2) started run 47338881350. Build, tests and both smoke
jobs passed; in `publish`, "Create the release as a draft" succeeded, the injected step
failed, "Publish" was skipped, and `pin` was skipped. Afterwards: `ws-v0.0.2` existed only as
a draft; the remote had the tag `ws-v0.0.1` and no `ws-v0.0.2`; PR #175 was still a draft
pinning 0.0.1; `ws-v0.0.1` was still the latest release.

Recovery: the owner deleted the variable and the failed job was re-run (`gh run rerun
47338881350 --failed`), nothing else. Result: `ws-v0.0.2` published, `isImmutable: true`,
target `72d345b`, both assets, tag present; the same PR #175 retitled `chore(ws): pin
ws-v0.0.2`, still a draft, no second PR.

**3 and 4. Pin PR.** #175 `chore(ws): pin ws-v0.0.1`, author
`app/arrushc-workstation-automation`, draft. Its `lint`, `ws-ci` and `disk-budget` runs
started without approval. Its diff touches `config.toml`, `mise.lock` and the tool list only;
`mise.lock` gained, per platform, a `checksum = "sha256:…"`, the release URL and
`provenance = "github-attestations"`. No other tool's entry changed (the script would have
refused it).

**5, 6, 11. Fresh machine (ws-ci `pinned-binary-linux` on #175).** In `almalinux:8` and
`almalinux:9` with only `git tar gzip findutils` added:

```
ok no-runtimes: cargo, rustc, node and pwsh are absent; python3: absent            (EL8)
ok no-runtimes: cargo, rustc, node and pwsh are absent; python3: /usr/bin/python3  (EL9, the OS's own)
ok cold: mise 2026.12.0 alone installed only github:ArrushC/workstation 0.0.1, which runs
ok tamper: refused (exit 1): …
ok scratch-config: installed from /tmp/…/xdg/mise into /root/.local/share/mise/installs/github-arrush-c-workstation/0.0.1
```

`cold` installs mise with `bootstrap.sh`'s own `install_mise` (pinned sha256), then runs
`mise install` with an empty environment whose `PATH` holds only mise: no token, no other
program. Rehearsed on WSL beforehand with an existing tool (`delta`) in a scratch home: one
tool installed in 0.9 s.

The same checks passed again for 0.0.2, with the Windows leg (`pinned-binary-windows`, Windows
PowerShell 5.1.26100):

```
ok cold: PowerShell 5.1.26100.33822: installed only github:ArrushC/workstation 0.0.2; ws-spike 0.0.2 (72d345b5fa5c)
ok tamper: refused (exit 1): hint: The digest mise-versions has from GitHub for ws-0.0.2-x86_64-pc-windows-msvc.zip … matches this download …, so the expected checksum is out of date
```

Also on WSL AlmaLinux 9.8 (this host), from a clone of the pin branch into scratch
directories: `installed 1 tool in 273ms`, `ws-spike 0.0.2 (72d345b5fa5c)`, nothing in the
real data directory.

Limits: the containers run on a GitHub runner, as root, not a real EL8 host with a directory
account. On the Windows runner the mise action sets `MISE_GITHUB_TOKEN`, so that leg is not a
token-less install; the Linux legs run with an empty environment and no token.

**9. Prune (`pinned-binary-linux` on #175 at 0.0.2, EL8 and EL9).**

```
ok prune: 0.0.1: prunable, kept with prune.exclude, removed by uninstall; 0.0.2 still runs
```

0.0.1 was installed with `MISE_LOCKED=0` (a locked install only knows the pinned version),
listed by `mise prune --dry-run`, not listed and not removed with
`MISE_PRUNE_EXCLUDE=github:ArrushC/workstation`, and removed by `mise uninstall`.

**7. Where it runs.** Verified:

- `almalinux:8` and `almalinux:9` userlands and Windows PowerShell 5.1.26100 on a Windows
  runner (both release runs' smoke jobs).
- WSL AlmaLinux 9.8 (this host).
- The full toolbelt install with the pin, on both OSes: `disk-budget.yml` on #175, including
  `tasks/verify-tools` at the glibc 2.28 floor.
- From a hook before the tools phase, in local `almalinux:8` (glibc 2.28, no python3) and
  `almalinux:9` containers: with the pin branch's tree as `~/.config/mise`, the launcher's
  `install_mise`, `mise install` of the one tool, and a `pre-dotfiles` hook calling the binary,
  `mise bootstrap --only dotfiles` printed `HOOK-pre-dotfiles: ws-spike 0.0.2 (72d345b5fa5c)`
  under "pre-dotfiles hooks", before "dotfiles", with only that one tool installed.

- A native RHEL 8.10 host with an SSSD directory account (run by the owner with the command
  in the design's Appendix A4):

  ```
  mise ████████████████ 1/1 · installed 1 tool in 525ms
  runs: ws-spike 0.0.3 (6fe19e784df0)
  installed under: data/installs/github-arrush-c-workstation/0.0.3
  installed tools: github-arrush-c-workstation
  account: <redacted>; entries in /etc/passwd: 0; glibc: 2.28; os: Red Hat Enterprise Linux 8.10 (Ootpa)
  mise: 2026.12.0; scratch size: 6.8M
  RESULT: completed
  ```

  The only warnings were mise announcing 2026.12.2.
- Native Windows host (the owner's laptop, Windows PowerShell 5.1.26100.9711): `installed 1
  tool in 750ms`, `pinned runs: ws-spike 0.0.3 (6fe19e784df0)`.

**8. Windows, N running while N+1 installs (native host, run by the owner).** With 0.0.2
started as `ws-spike.exe hold 300`:

```
--- install the pinned version while the older one runs
    mise ✓ github:ArrushC/workstation@0.0.3  212ms  … installed 1 tool in 234ms
older still running: True
pinned runs: ws-spike 0.0.3 (6fe19e784df0)
older runs:  ws-spike 0.0.2 (72d345b5fa5c)
--- uninstall the older version while it runs (may fail)
    mise ERROR failed to remove: …\installs\github-arrush-c-workstation\0.0.2
    A file under it is in use. …
    mise ERROR Access is denied. (os error 5)
    (exit 1)
older directory still there: True; process still running: True
--- uninstall the older version after it exited
    mise ✓ github:ArrushC/workstation@0.0.2  1ms
pinned still runs: ws-spike 0.0.3 (6fe19e784df0)
RESULT: completed
```

So a new version installs beside a running one, a running version cannot be removed and is
left intact, and it can be removed once it exits: what the design's retention rule (section
9) assumes. No endpoint-security prompt, block or quarantine was observed. The run used an
earlier form of the command than Appendix A4 now holds; the later form adds assertions and
was not re-run on Windows.

**10. Rust pin.**

- Verified (WSL): a toolbelt dry run (`MISE_ENV=linux mise install --dry-run`, from outside
  the checkout) lists no `rust`. mise does not request `rust` inside the checkout either
  unless told to read the toolchain file.
- Failed as designed: with `MISE_IDIOMATIC_VERSION_FILE_ENABLE_TOOLS=rust` for the one
  command, `mise install rust` in the checkout under `locked = true` is refused:
  `Failed to install core:rust@1.100.1: rust@1.100.1 is not in the lockfile`.
- Verified alternative: the same command with `MISE_LOCKED=0 MISE_LOCKFILE=false` added
  installs the toolchain in 13.4 s, `cargo 1.100.1` runs through `mise exec`, and
  `mise.lock` and `mise.linux.lock` are byte-identical afterwards.
- Verified (CI): runners build with `rustup toolchain install` reading `rust-toolchain.toml`.

Consequence: the design's section 10 now records the working command; phase 1 wraps it in a
task. No mise setting changes, so other Rust projects on a host are unaffected.

## Found along the way

- The version rule works end to end: #177's first commit changed the program without a bump
  and `version-rule` failed in CI with "sources changed since ws-v0.0.1 but crates/ws still
  declares 0.0.1"; the bump commit passes.
- Three defects in the spike's own test code surfaced on the pin PR and are fixed (#176,
  #177): the pin test's fixture, the Windows check's reading of `mise where`, and that check's
  exit code. None was in the distribution path.
- mise cross-checks a mismatching download against the digest GitHub reports for the asset
  and says so, which makes a wrong lock checksum easy to tell from a changed asset.
- One transient infrastructure failure: the PowerShell Gallery did not serve PSScriptAnalyzer
  once; the rerun passed.
- A local container on this corporate network could not finish `dnf install` in ten minutes;
  the hook check was run without it (the base images already have tar, gzip and curl).
- Sizes and start time: Linux 422,688 bytes static, Windows zip 125,022 bytes; 0.29 ms start.

## Not testable here

- A native (non-WSL) EL9 host: none identified.
