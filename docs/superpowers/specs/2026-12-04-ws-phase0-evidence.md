# ws Phase 0: acceptance evidence

Status: in progress (2026-12-04). Criteria are those of the design's section 14, Phase 0.
Every entry is labelled **verified** (run; where and what it printed), **from documentation**
(read, not run) or **not testable here**. Runs are in `ArrushC/workstation` Actions.

## Results so far

| # | Criterion | Label | Result |
|---|---|---|---|
| 1 | A version bump produces a published, immutable, attested release with no manual step | verified (GitHub Actions) | pass |
| 2 | A rerun for a published version changes nothing; a run that fails mid-way publishes nothing and recovers on rerun | duplicate half verified; failure half pending (needs the 0.0.2 merge) | pass so far |
| 3 | The pin PR is opened by the App and its checks run without approval | verified | pass |
| 4 | `mise lock` verifies the attestation and records provenance for both platforms | verified | pass |
| 5 | With only git and curl, "install mise, then install the one tool" works under `locked = true` before `miserc.toml` exists and installs nothing else | verified (EL8 and EL9 containers; WSL rehearsal) | pass |
| 6 | Installing from a scratch copy of config and lock lands in the normal install directory | verified (EL8 and EL9 containers) | pass |
| 7 | The binary runs on EL8, EL9, WSL, Windows, from PowerShell 5.1 and from a hook before the tools phase | partly verified | see below |
| 8 | Windows: N+1 installs while N runs; endpoint security does not interfere | pending (owner's host) | |
| 9 | `mise prune` with the exclusion keeps a non-pinned version; `mise uninstall` removes it | pending (needs a second release) | |
| 10 | The Rust pin stays out of the toolbelt; a developer can add it; CI builds with it | partly verified | see below |
| 11 | A tampered checksum fails the install | verified (EL8 and EL9 containers); Windows pending | pass so far |

## Detail

**1. Release.** Merge of #174 (`b1a6020`) started run 47333245224 with no manual step; all nine
jobs succeeded. `gh release view ws-v0.0.1`: not a draft, `isImmutable: true`, target
`b1a6020`, assets `ws-0.0.1-x86_64-unknown-linux-musl.tar.gz` (209,150 bytes) and
`ws-0.0.1-x86_64-pc-windows-msvc.zip` (125,022 bytes). `gh attestation verify <asset> --repo
ArrushC/workstation` exits 0 for both; the attestation names
`.github/workflows/ws-release.yml @ refs/heads/main`. The downloaded Linux binary prints
`ws-spike 0.0.1 (b1a6020cbacc)`, is 422,688 bytes, `static-pie linked`, and starts in
0.29 ms ± 0.11 ms (hyperfine, WSL).

**2. Duplicate.** Manual dispatch, run 47334286566: `plan` printed `ws 0.0.1: duplicate`;
test, build, smoke and publish were skipped; the pin job printed `highest release: 0.0.1; pin
PR branch: 0.0.1` and left PR #175 at the same head commit. Still one release. The injected
failure and its rerun are pending.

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

Limits: these are containers on a GitHub runner, as root, not a real EL8 host with a directory
account. The Windows leg installed the tool, but the check then failed on a defect in the
check script itself (it read a mise warning as the install path); fixed in #176, to be re-run.
On the Windows runner the mise action sets `MISE_GITHUB_TOKEN`, so that leg is not a
token-less install.

**7. Where it runs.** Verified: `almalinux:8` and `almalinux:9` userlands and Windows
PowerShell 5.1.26100 on a Windows runner (release run's smoke jobs:
`PowerShell 5.1.26100.33822: ws-spike 0.0.1 (b1a6020cbacc)`); WSL AlmaLinux 9.8 (this host,
downloaded asset). The full toolbelt install with the pin, on both OSes, passed
`disk-budget.yml` on #175, including `tasks/verify-tools` at the glibc 2.28 floor. Pending:
the EL8 directory-account host, the real Windows host, and the hook-before-tools case.

**10. Rust pin.** Verified on WSL: `MISE_LOCKED=0 MISE_RUSTUP_HOME=<scratch>
MISE_CARGO_HOME=<scratch> mise -C /tmp install rust@1.100.1` installed the toolchain in 15.5 s
without touching the real home; the whole spike was built with it. Verified in CI: runners
build with `rustup toolchain install` reading `rust-toolchain.toml`. Not yet tested: that a
toolbelt install skips it, and the in-checkout install under `locked = true`.

## Found along the way

- The version rule works end to end: #177's first commit changed the program without a bump
  and `version-rule` failed in CI with "sources changed since ws-v0.0.1 but crates/ws still
  declares 0.0.1"; the bump commit passes.
- Two defects in the spike's own test code surfaced on the first pin PR and are fixed in #176:
  the pin test's fixture, and the Windows check's reading of `mise where`.
- One transient infrastructure failure: the PowerShell Gallery did not serve PSScriptAnalyzer
  once; the rerun passed.

## Not testable here

- A native (non-WSL) EL9 host: none identified.
