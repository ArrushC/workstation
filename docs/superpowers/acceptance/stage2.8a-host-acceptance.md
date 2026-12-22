# Stage 2.8a: the agent-operated host acceptance

Stage 2.8a retires the production Python: `scripts/ws/wslib` is gone, and `scripts/ws/ws.py` is a
notice for a shell from before stage 9.1 (one line on stderr, then the active binary with the same
words; POSIX `execve`, Windows start-and-wait with Ctrl-C and Ctrl-Break held). The binary stays ws
0.2.0. After the merged tree is deployed, this procedure checks each host with two scripts:
`accept-28a-linux.sh` (WSL and RHEL 8) and `accept-28a-windows.ps1` (Windows). Each is run by an
agent on the host, works in scratch worlds of its own, writes everything to a new output directory
and prints a short summary.

The owner's requirement: "Run agent-operated host acceptance in isolated scratch environments,
covering current native wrappers, legacy notice behaviour, argument forwarding, shell hand-back,
exit status, missing-binary refusal and catalogue operation. Verify that current wrappers do not
invoke the Python notice." Here "isolated" means scratch directories, allow-listed environments,
stand-ins and dedicated consoles. It is not an operating-system sandbox.

## What is checked

| Requirement | Linux | Windows |
|---|---|---|
| The binary | the pointer resolves to the released file (SHA-256 `953a53a4…`); a read-only scratch copy says `ws 0.2.0 (d9348ab14453)` | the deployed `ws.exe` has SHA-256 `2bb93577…`; a read-only scratch copy says the same |
| The tested tree is the deployed one | `git archive HEAD` of the live checkout; `scripts/ws/**`, `tests/ws/**` and the suite's other 16 inputs byte for byte the checkout's files | `git archive HEAD`; the checkout's `ws.py` and `actions.toml` are HEAD's (CR LF line ends reported, not failed) |
| Current native wrappers | the tree's suite (`tests/ws`: `Wrappers`, `RealBinary`, the PowerShell functions where pwsh is given); Nushell's suite where nu is given; the wrapper checks below; the deployed `~/.bashrc` and `~/.zshrc` `ws` functions equal the templates' line for line, and the completion files byte for byte | the deployed PowerShell 7 profile's `ws` and `config.nu`'s `ws-bin` and `ws` equal the templates' line for line, and start `%LOCALAPPDATA%\workstation\bin\ws.exe`; the 5.1 profile is the tree's and defines no `ws`; where Documents is redirected, each profile there is exactly the loader in the tree's `bootstrap.ps1`, and the managed profile it names is there |
| Current wrappers do not invoke the notice | in the current functions' worlds `ws.py` is a tripwire, `python`, `python3`, `py` and `wpy` are tripwires, and stderr is the binary's alone; the deployed rc files name no `ws.py` | the deployed profiles and `config.nu` name no `ws.py` (read only) |
| Legacy notice behaviour | the old functions (`tests/ws/old_wrappers`) against the binary: the binary's stdout and status, stderr the notice's one line then the binary's; `tests/ws/notice-smoke.sh` on the harness Python and on an older one (`oldpy=`) | the notice (Windows' mise Python, `-I`) against the binary: the same, in its Windows wording |
| Argument forwarding | the suite's awkward invocations; `check-repo` on a path with spaces, quotes and non-ASCII, and `complete open ''`, the same through each function as started directly | `check-repo` on such a path with a trailing backslash; `complete ''` |
| Shell hand-back | `ws open --cd -- <project>`: the shell ends in the project through both functions; the binary started directly writes the `cd` to `WS_OUT` | the same `WS_OUT` through the notice as started directly, a `cd` to the project |
| Exit status | the suite (statuses, signals); `check-repo` exits 1 through every path | `check-repo` non-zero through the notice as directly |
| Missing and stale binaries | the suite (missing, unstartable, 0.1.18 forwarding `resume`); each function with no pointer: current 127 and one line, old 127 with the notice then the missing-pointer line | no pointer 127; `WS_SELF` 127 ("… or open a new shell"); hand-off count 8 gives 70; count 7 answers without a notice |
| Interrupts | the suite (`execve`: the pointer's own signals) | Ctrl-C and Ctrl-Break, through the notice and directly, each in a console of its own (`ctrl.cs`, from `stage2.8a-windows-interrupt.md`) |
| Catalogue operation | `ws actions --json` and `ws help` on the export with and without `ws.py`: identical; the actions exactly the catalogue's entries that apply (os, shell, `requires` on the world's `PATH`), in order, each from `scripts/ws/actions.toml` | the same, for os `windows` and shell `pwsh` |
| Production unchanged | fingerprints before and after: state, configuration, the pointer and its file, the rc files, the checkout's HEAD, status and every entry of `scripts/ws` and `tests/ws`, every program used | a read-only preflight and a per-entry manifest of the state directory (`manifest.py`, SHA-256 `9889ec94…`), before and after; every difference is reported |

Both scripts also check, read only, what the live checkout keeps under `scripts/ws` and `tests/ws`
that the tree does not have. Python source beside the notice fails, and so does any tracked file
there but `actions.toml` and `ws.py`. The compiled caches an update leaves are noted, not failed:
see "Findings".

## Running it

### Linux (WSL and RHEL 8)

From a directory of your own, not the checkout:

```sh
env -i HOME="$HOME" PATH=/usr/bin:/bin /usr/bin/bash accept-28a-linux.sh \
  ~/.local/bin/ws 953a53a4494157f270662e8c32e2e7c3233dd358679229c3f0eb95990fc19d51 \
  ~/.config/mise ~/.local/share/mise/installs/python/3.14.8/bin/python3.14 \
  <releases>/0.1.18/ws /tmp/s28a-accept-out \
  fzf=$HOME/.local/share/mise/installs/fzf/0.75.0/fzf oldpy=/usr/libexec/platform-python </dev/null
```

- `<releases>` is the directory holding the release the pointer names, mise's install directory of
  the workstation backend: `$(dirname "$(dirname "$(readlink -f ~/.local/bin/ws)")")`.
- `OLD_RELEASE` must have SHA-256 `346bed2b41e674954d3447a56d648f6effef7b05318b176e9b3fbda5f6aff59d`,
  the value `tests/ws/test_shim.py` holds it to. A Windows 0.1.18 starts `3eaa5387…`.
- `oldpy=` is `/usr/libexec/platform-python` (3.6) on RHEL 8 and `/usr/bin/python3.9` on WSL.
- `nu=` and `pwsh=` name a Linux nu and pwsh. Neither is installed by the workstation on Linux.
  Without them, Nushell's suite and the 8 PowerShell tests are NOT VERIFIED.
- `OUTDIR` must be new and outside the home, the checkout, the state and the configuration, its path
  at most 36 characters: the suite's bash insert test reads a line on an 80-column terminal, and a
  longer path scrolls it. The script refuses a longer one before it makes anything.
- The script stops, starting nothing, if `/usr/bin` or `/bin` holds a `mise` or `wpy`. The suite
  would find it there.
- **Before #264,** two tests of `test_fzf.NativePalette` also needed `/usr/bin` and `/bin` to hold no
  `fzf`, `glow` or `bat`. The script did not check this, and the suite failed on a host with those
  packages (see "Results on the hosts"). From #264 (`d6b599eb`) it does not matter what the host has.

### Windows

From a new pwsh started in a directory of your own:

```powershell
pwsh -NoProfile -NonInteractive -File accept-28a-windows.ps1 `
  -Binary "$env:LOCALAPPDATA\workstation\bin\ws.exe" `
  -Sha256 2bb935773e151857ae0d5fb8f521c4e49af728db593e375e1952db4b78a11d74 `
  -Checkout "$env:USERPROFILE\.config\mise" -Python <Windows' mise python.exe> `
  -CtrlSource <ctrl.cs> -OutDir "$env:TEMP\s28a-accept-out"
```

- `-CtrlSource` is the source in `stage2.8a-windows-interrupt.md`'s appendix, SHA-256
  `a5f0aac8…` (CR LF line ends are accepted). It is built in scratch with Windows PowerShell 5.1's
  `Add-Type`.
- Alternatively `-CtrlExe <ctrl.exe> -CtrlExeSha256 <its SHA-256>`.

## Isolation

- **Starting programs:** nothing a script starts inherits this session's settings. Linux starts
  everything with `env -i` and its own values. Windows uses `Start-Process -Environment`, with
  every session variable removed and the allow-listed ones set.
- **Inputs, outputs, bounds:** every start has an empty input and writes its output to files. It
  is bounded: by `timeout` on Linux, through its handle on Windows.
- **What runs, and from where:**
  - The binary always runs as a read-only scratch copy, never at the pointer or the deployed path.
  - The suites run from the export, in a scratch home and working directory.
  - The suites' `PATH` is the harness's links and `/usr/bin:/bin`, as the suite's own `Scratch`
    expects. No real mise, zoxide, hc, herdr-core or zellij is reachable.
  - The interpreter and the programs given are linked in by absolute path, after a check that each
    is the program itself and not a mise shim.
  - The wrapper worlds' `PATH` is the stand-ins (one fixed text that records each call with one
    append) and links to `mktemp` and `rm`.
  - pwsh gets `POWERSHELL_TELEMETRY_OPTOUT=1` and `POWERSHELL_UPDATECHECK=Off`.
- **Guards and self-tests:** a guard before each start checks the copy's SHA-256, the world's
  `bin`, every variable and the working directory. Self-tests plant faults (a non-stand-in
  `python3`, a path outside the world, records of a started tripwire, a hand-off variable, mise
  asked `which`), and each must be found.
- **Consoles and keys:** the Windows interrupt runs under the driver, alone in a console with no
  window, its chain in a job object of its own. Nothing is typed into any console.
- **Read only:** git is used only for `archive`, `ls-files`, `rev-parse` and `status`, with no optional locks,
  fsmonitor or user configuration. Nothing in the checkout is written or run. No rc file or
  profile is sourced, dot-sourced or run.
- **Ending and cleanup:** nothing is ended by name, pattern or number. Cleanup removes only what
  was recorded after each step, each entry only while it is as recorded.

## Verdict and output

- **Verdict:** each check is PASS, FAIL or NOT VERIFIED. Any FAIL makes the verdict FAIL; otherwise
  any NOT VERIFIED makes it INCOMPLETE. A skip is never a pass: each skip reason of the suite is a
  NOT VERIFIED line.
- **Expected NOT VERIFIED:** the suite's 4 `RealMise` tests on every host. The procedure puts no
  real mise on the suite's `PATH`; CI's `ws-ci` runs them.
- **Output:** `log.txt`, `results.txt`, `cases/<label>/` (each start's argv, environment, status
  and output), the suites' outputs, the production records and `cleanup.txt`. On Windows also
  `manifest-before.jsonl`, `manifest-after.jsonl` and `manifest-diff.txt`. Only a short summary is
  printed.
- **Windows manifests:** every difference fails "production unchanged". This covers entries only
  in one manifest, and any property of an entry in both, the times and the file identity included.
  Differences are listed as transitions, with their entries. The owner's two exceptions applied to
  the 2026-12-21 interrupt run only and are not applied here. That run showed that reading a file
  can turn its attribute `0x40020` into `0x20`, and both manifest runs read every file. A new run
  may therefore report such transitions again, and they are reported as differences to
  investigate.

## Validation on WSL (2026-12-21)

**What was run.** `accept-28a-linux.sh` ran in scratch:
- the pointer was a scratch link to the released Linux 0.2.0 (`953a53a4…`), not `~/.local/bin/ws`;
- the source was the stage 2.8a worktree at `e8faaffe`, read only;
- the harness was mise's Python 3.14.8, with fzf 0.75.0, a scratch Linux nu 0.113.1 and pwsh
  7.7.0, and `oldpy=/usr/bin/python3.9`.

**Results:**

| Run | Result |
|---|---|
| 1 | 86 passed, 2 failed, 1 not verified. The 2 failures were the procedure's: the hand-back file was read through a command substitution, which drops its final line feed. Fixed, together with a world check that read the wrong status, wording, and shfmt formatting. |
| 2 | 88 passed, 0 failed, 1 not verified |
| 3 | 88 passed, 0 failed, 1 not verified (`results.txt` `14d53e7a…`) |
| mutation | FAIL, as it should (77 passed, 9 failed). A scratch repository whose current bash `ws` runs `python3 …/ws.py`: the suite failed (2 classes), 7 wrapper checks failed (the `python3` tripwire was started), and the deployed `~/.bashrc` no longer equalled the template. |

**Again after #262's fixes** (the leftover check and the path limit changed the script). The source
was a scratch clone of #262's head `e1bb704a`, with a leftover cache planted in `scripts/ws/wslib`:

| Run | Result |
|---|---|
| a 45-character output path | 87 passed, 1 failed: the suite's bash insert test, whose line was scrolled by the path's length. The same clone passed with a short path; the script now refuses a long one. |
| a planted `scripts/ws/wslib/cli.py` | refused before anything was started |
| 6, the final script | 88 passed, 0 failed, 1 not verified (`results.txt` `1bdf66a8…`): the suite 98 tests, 94 passed, 4 skipped; Nushell's suite 59 passed; the leftover cache noted. The production record is the same before and after. |

**Run 3's checks:**
- the suite: 96 tests, 92 passed, 4 skipped (`mise not installed`, by design);
- Nushell's suite: 56 passed;
- `notice-smoke.sh`: 15 passed on 3.14.8 and 15 on 3.9.25;
- the wrapper checks: 48 of 48 (bash and zsh; current, old and direct);
- the catalogue: 69 actions listed, the 69 of 81 that apply, the same without `ws.py`; `help`
  131 lines, the same.

**Production.**
- A record of the state and configuration directories, the pointer, the rc files, the live
  checkout's and the worktree's HEAD and status, and the programs used was taken before the first
  experiment and after every run. Every record is identical but for one line: the live checkout's
  HEAD, `131dec61` to `939ddc2e`.
- That HEAD moved by a `pull --ff-only` at 15:24:58 UTC (the deployment of #261), before run 1. It
  was not made by this work. Every run compared with the record taken after it.
- Each run's own production check passed.

**`accept-28a-windows.ps1`** was first parse-checked with Linux pwsh 7.7.0 (0 errors), and some of
its parts were exercised on Linux from its syntax tree:
- its embedded `manifest.py` (SHA-256 `9889ec94…`, the 2.6d manifest's);
- `mdiff.py`: no difference gives exit 0; a changed file, a new file and a mode give exit 1, each
  reported;
- `count.py`, the Linux script's text;
- `Join-Argv`;
- the profile and `config.nu` extractions on the templates.

## Rehearsal on Windows (2026-12-21)

Before its formal run the Windows script ran on the host with a scratch state, configuration,
`LOCALAPPDATA`, "deployed" binary (a copy of the released one) and checkout (a clone of `main` at
`ff627c38`, with a leftover cache planted). The real files it still read, and did not run, were the
deployed profiles, `config.nu` and the scheduled task list. A second world, run at the same time,
had planted faults.

| Rehearsal | Plain | Planted |
|---|---|---|
| 1 (script `fbe92cbd…`) | FAIL: 59 passed, 3 failed | FAIL: 58 passed, 4 failed (the same 3, and the planted module) |
| 2 (script `1c554a08…`, the formal one) | PASS: 61 passed | FAIL, as it should: 58 passed, 3 failed, exactly the planted faults (a module beside the notice; a changed loader text, found in both profiles) |

**What rehearsal 1 found:** the procedure expected every profile to be a template's. Documents is
redirected on this host, so PowerShell loads its profile from the redirected directory, where
`bootstrap.ps1` writes a loader that dot-sources the managed profile. The deployed files were right
and the check was wrong.

**The correction:** a redirected profile must now equal, exactly, the loader text in the tested
tree's `bootstrap.ps1`, and the managed profile it names must exist. The managed profiles are checked
as before. No other check changed.

## Results on the hosts (2026-12-21)

`main` at `ff627c38` on each host; the binary the deployed 0.2.0. These results are kept as they were
recorded. RHEL's formal acceptance was repeated the next day, after a fix to the tests: see "RHEL 8
repeated" below.

| Host | Formal result | Detail |
|---|---|---|
| WSL | 88 passed, 0 failed, 1 not verified | the suite 98 tests, 94 passed, 4 skipped; Nushell's suite 59; the notice on 3.14.8 and 3.9.25, 15 each; wrappers 48 of 48; 69 actions |
| RHEL 8 | **FAIL**: 86 passed, 1 failed, 1 not verified | the suite's two tests below; the notice on 3.14.8 and 3.6.8, 15 each; wrappers 48 of 48; 69 actions |
| RHEL 8, supplementary | 87 passed, 0 failed, 3 not verified | the same script with three system programs masked; it does not replace the formal result |
| Windows | PASS: 61 passed | the notice 13 of 13; the interrupts 20 of 20; 46 actions; both manifests byte-identical (14,721 entries) |

**The RHEL failure.** The host has the distribution's `fzf`, `glow` and `bat` in `/usr/bin`, and the
suite's scratch `PATH` ends in `/usr/bin:/bin`. `test_no_fzf_or_no_terminal_lists_instead` takes its
stand-in `fzf` away and expects none to be left; `test_text_insert_cd_edit_and_doc` does the same with
`glow` and `bat`, and says so ("a viewer of the machine's would show the document"). In the first,
the picker opened with the host's real `fzf`, inside the test's scratch world.

**The supplementary run** used the same script, byte for byte, in a private mount namespace
(`bwrap --dev-bind / / --ro-bind /dev/null /usr/bin/fzf`, the same for `glow` and `bat`), where the
three are not executable. The host's files were not changed. Both tests passed, which shows the
cause. The production record is the same from before the first run to after the second.

**Left out of host acceptance, not host passes:**

| What | Hosts | Covered by |
|---|---|---|
| the 4 `RealMise` tests (real mise) | all; on purpose | `ws-ci` on `ff627c38`: 98 tests, 0 skipped |
| 8 PowerShell tests of the Linux suite | RHEL (no pwsh there) | WSL's formal run; `ws-ci` |
| Nushell's suite | RHEL (no nu there) | WSL's formal run; `ws-ci` (59 passed) |

CI runs the binary built from `main`'s source, which is the release's (no release input changed), not
the released file.

## RHEL 8 repeated (2026-12-22)

The owner accepted the diagnosis, not the supplementary run as a substitute: the test fault was to be
fixed first, and the formal run repeated with nothing masked.

**The fix, #264** (`d6b599eb`; three files under `tests/ws`). Each of the two tests now runs with a
`PATH` of one new directory, holding links to only the programs that case needs. A program left out is
really absent, not replaced by a stand-in that fails.

**The repeat** used the same script, byte for byte (`de5d30c2…`), started the same way, on `main` at
`d6b599eb`:

| Host | Formal result | Detail |
|---|---|---|
| RHEL 8 | 87 passed, **0 failed**, 3 not verified (the script's verdict: INCOMPLETE) | the suite 100 tests, 88 passed, 12 skipped; the notice on 3.14.8 and 3.6.8, 15 each; wrappers 48 of 48; 69 actions |

- **Nothing was masked.** The script's own process was in the host's original mount namespace. Before
  and after the run, `/usr/bin/fzf` (0.58.0), `glow` (3.1.0) and `bat` (0.24.0) were the packages'
  files with nothing mounted over them; `rpm -V` reported no change, and the list of installed packages
  was the same.
- **The two tests ran.** The 12 skips have two reasons only, "PowerShell not installed" (8) and "mise
  not installed" (4).
- **Three not verified, not one:** nothing more was left out than before. The suite prints its skip
  reasons only when it passes, so the first run could not count them.
- **Every other line** of the result is the first formal run's, but for the commit.
- **Production** is unchanged: the script's fingerprints, and the read-only preflight, are identical
  before and after.
- **WSL and Windows were not repeated** (the owner's decision). Their results above are for `ff627c38`.
  Since then only those three test files changed. The Windows script runs none of them: it checks that
  `test_shim.py` is there, and lists the directory for its before and after comparison.

**Left out, not host passes,** with their coverage on `d6b599eb`:

| What | Not run on | Covered by |
|---|---|---|
| the 4 `RealMise` tests (real mise) | WSL, RHEL; on purpose | `ws-ci` on `d6b599eb`: 100 tests, 0 skipped |
| 8 PowerShell tests of the Linux suite | RHEL (no pwsh there) | the same `ws-ci` run; WSL's formal run on `ff627c38` |
| Nushell's suite | RHEL (no nu there) | the same `ws-ci` run (59 passed, 0 failed); WSL's formal run on `ff627c38` |
| the Python suite, the 4 `RealMise` tests included | Windows (its script does not run it) | the same `ws-ci` run, on Linux; the Windows script has checks of its own for the notice and the binary |
| the current PowerShell and Nushell functions, run against the real binary | Windows (read there, not run) | in part: the PowerShell and Nushell functions against the binary in the same `ws-ci` run, on Linux; the PowerShell one on Windows in `windows-http`, with an argument recorder in the binary's place. That job last ran, and passed, on #261's head `e8faaffe`; nothing it reads has changed since. No job runs these functions on Windows against the binary |

## Accepted by the owner (2026-12-22)

The owner gave stage 2.8a final acceptance at `2026-12-22T08:50:24.021Z`, on these agent-operated
results as they are recorded: the first RHEL run a FAIL, the masked run supplementary, the unmasked
repeat with no failure. The exclusions above were accepted as not verified on a host, the partial
coverage of the current Windows functions included. The compatibility period and the conditions for
stage 2.8b are in the phase 2 evidence.

## Findings

All three were fixed in #262 (tests only). They are kept here as found.

1. **A leftover `scripts/ws/wslib` makes the checkout's own suite fail.**
   - **What git leaves:** the live checkouts carry ignored bytecode in `scripts/ws/wslib/__pycache__/`
     and `scripts/ws/tests/__pycache__/`. The pull removes the tracked files but not those
     directories.
   - **On WSL now:** the deployed checkout has both (read only).
   - **What fails:** `test_shim.py`'s
     `test_the_file_is_python_3_6_and_needs_nothing_of_ours` asserts that `scripts/ws/wslib` does
     not exist. It fails when the suite runs from such a checkout (shown on a scratch copy). That
     includes lint's `test-ws.sh` run and the pre-commit hook.
   - **Decided:** the caches stay (the owner). #262's test asks for Python source, not for the
     directory, and both scripts do the same.
2. **The suite writes bytecode into the tree it runs from.** It writes
   `scripts/ws/__pycache__/ws.cpython-*.pyc` there, though `PYTHONDONTWRITEBYTECODE=1` is set.
   - **Why:** `test_shim.WindowsWait` probes with `python -I`, which ignores `PYTHON*` variables,
     and loads `ws.py` as a module.
   - **Where it lands:** in a checkout, under the ignored `scripts/ws/__pycache__`.
   - **Here:** the Linux script runs the suite from the export and reports the file. The export
     must otherwise be unchanged.
3. **`scripts/test-config-nu.sh` passes the caller's other variables to nu and the binary.**
   - **What reaches them:** `run_nu` sets `PATH`, `HOME` and `USERPROFILE` and inherits the rest.
   - **The effect:** with `WS_BIN`, the registry follows a caller's `XDG_STATE_HOME`, and nu's trash
     (`rm.always_trash`) follows `XDG_DATA_HOME`. Seen in scratch, with a scratch `XDG_STATE_HOME`.
   - **On this host:** neither is exported, so nothing reached the real home.
   - **Here:** the procedure gives the suite only a scratch `XDG_RUNTIME_DIR`.

## Limitations

- The end-to-end tests against the real mise (`RealMise`) are not run.
- **On Windows, the current PowerShell function is not run against the real binary.** It is checked
  read only, as the template's text. That text runs:
  - in CI's `windows-http`: `scripts/test-ws-completion.ps1`, in both PowerShells, with an argument
    recorder at the copy's path; it takes no binary, so it is not run here;
  - in the Linux suite's `test_commands.PowerShell` (current and old functions, against the binary)
    where pwsh is given.
- **Programs found outside the stand-ins.** In the suite, a program started by a name that is not
  a stand-in can be found in `/usr/bin:/bin`, as in the suite's own `Scratch`. On Windows, a
  program named without a path is also looked for in the starting program's directory and the
  system directories.
- **What the suite shows.** `test-ws.sh` prints the skip reasons only when the suite passes. The
  suite itself still runs one test class per process.
- **No Python 3.6 on WSL.** None is installed here and none was installed; RHEL 8's is
  `oldpy=/usr/libexec/platform-python`.
- **System packages.** Until #264 the suite assumed no `fzf`, `glow` or `bat` in `/usr/bin` or `/bin`,
  and failed on a host that has them. Fixed there, and shown on RHEL 8 with all three installed.

## Appendix: the scripts, byte for byte

### `accept-28a-linux.sh` (SHA-256 `de5d30c2998e6e2bc8daf65ec948c0ccfce7a9c2ec3f9d30347a3c1c82e1c581`)

````bash
#!/bin/bash
# accept-28a-linux.sh: the stage 2.8a host acceptance on Linux (WSL and RHEL 8; bash 4.4 or
# later), once the merged tree is deployed: the live checkout's scripts/ws/ws.py is the notice a
# shell from before stage 9.1 still runs, and the pointer names ws 0.2.0. Started, from a
# directory of your own (not the checkout), as
#
#   env -i HOME="$HOME" PATH=/usr/bin:/bin /usr/bin/bash accept-28a-linux.sh \
#     POINTER SHA256 CHECKOUT PYTHON OLD_RELEASE OUTDIR [fzf=PATH] [nu=PATH] [pwsh=PATH] [oldpy=PATH] </dev/null
#
#   POINTER      the deployed ws's pointer (~/.local/bin/ws): resolved and identified, never run
#   SHA256       the released Linux 0.2.0 executable's SHA-256 (953a53a4...)
#   CHECKOUT     the live checkout, READ ONLY: `git archive HEAD` of it is extracted into scratch
#                and the suite's inputs are compared with its files; git is asked nothing that
#                writes (no optional locks); nothing in it is run
#   PYTHON       an absolute path: a Python 3.11 or newer itself (not mise, a shim or a script),
#                the suite's harness; never looked up through PATH
#   OLD_RELEASE  the installed ws 0.1.18 executable (SHA-256 346bed2b...), copied into scratch for
#                the suite's case of a release that forwards to the Python
#   OUTDIR       a new directory, its path at most 36 characters (see below; its parent must
#                exist; not inside the home, the checkout, the
#                state or the configuration): everything is written there, the scratch root too
#   fzf= nu= pwsh=  optional, absolute paths of those programs themselves (never a mise shim):
#                put on the suite's PATH for the pickers' tests, Nushell's suite and the
#                PowerShell wrapper's tests. Without one (and none in /usr/bin or /bin), those
#                tests are skipped and reported NOT VERIFIED.
#   oldpy=       optional: an interpreter older than 3.11 (RHEL 8: /usr/libexec/platform-python;
#                WSL: /usr/bin/python3.9) for tests/ws/notice-smoke.sh
#
# What it shows, with the deployed binary's bytes (a read-only scratch copy of the file the
# pointer resolves to, checked by SHA-256, never the pointer or the deployed file itself) and the
# deployed tree's (the export, checked file by file against the live checkout):
#  1. the binary: SHA-256 and `--version`, in a scratch world;
#  2. the tree's own suite (scripts/test-ws.sh: tests/ws, the current and the old shell functions,
#     the notice, arguments, hand-back, exit status, missing and stale binaries, the pickers, the
#     PowerShell functions) with WS_BIN, WS_RELEASED_0200 (the same copy) and WS_RELEASED_0118 (a
#     copy of 0.1.18); Nushell's (scripts/test-config-nu.sh) where nu is there; and
#     tests/ws/notice-smoke.sh on PYTHON and on oldpy. Every skip is reported with its reason;
#  3. the current bash and zsh functions (the tree's templates, which the deployed rc files'
#     functions are checked to equal) against the old ones (tests/ws/old_wrappers) and the binary
#     started directly, each in a world of its own: the same output and status, the notice's one
#     line from the old functions only, the hand-back, an odd and an empty argument, the
#     missing-pointer refusal; in the current functions' worlds ws.py is a tripwire and is never
#     started, and no interpreter tripwire is started anywhere;
#  4. the catalogue: `ws actions --json` and `ws help` on the export with and without ws.py, the
#     same, and the actions exactly the catalogue's entries that apply here;
#  5. read only: the deployed rc files and completion files name no ws.py, and their `ws`
#     starts the pointer by its absolute path; what the live checkout keeps under scripts/ws and
#     tests/ws that the tree does not have.
# Production (state, configuration, the pointer and the file it names, the rc files, the
# checkout's HEAD, status and its scripts/ws and tests/ws, every program used) is fingerprinted
# before and after.
#
# How it keeps isolation: nothing inherited reaches anything it starts (every start is `env -i`
# with values of its own); a world's PATH is its stand-ins (one fixed text that records each call
# with one append) and, for the shells, links to mktemp and rm; the suites' PATH is the harness's
# links (the interpreter and the programs given) and /usr/bin:/bin, as the suite's own Scratch
# expects. Every process is a foreground child bounded by /usr/bin/timeout. Nothing is signalled
# by name, pattern or number. Cleanup removes only what was recorded right after each step, each
# entry only while it is as recorded; anything else is kept and named.
#
# Output: OUTDIR/log.txt, OUTDIR/results.txt (PASS / FAIL / NOT VERIFIED / NOTE and the verdict),
# OUTDIR/cases/<label>/ (each start: argv, environment, status, output), the suites' outputs, the
# production fingerprints and the cleanup's account. Only a short summary is printed.

set -u
umask 077

EXPECTED_VERSION='ws 0.2.0 (d9348ab14453)'
SHA_0200=953a53a4494157f270662e8c32e2e7c3233dd358679229c3f0eb95990fc19d51
SHA_0118=346bed2b41e674954d3447a56d648f6effef7b05318b176e9b3fbda5f6aff59d
NOTICE="ws: this shell's ws is from before an update: open a new shell (or exec \$SHELL) to get the current one"
DEADLINE=60
STANDINS=(mise git zoxide fzf hc herdr-core zellij pueue restic process-compose rr less glow bat batpipe hx nvim vim vi ws-test-editor pwsh nu)
TRIPWIRES=(python python3 py wpy)
# Files the suite reads besides tests/ws and scripts/ws (compared with the live checkout's).
SUITE_INPUTS=(scripts/test-ws.sh scripts/test-config-nu.sh dotfiles/bashrc.tera dotfiles/zshrc.tera
  dotfiles/config/bash/completions.bash dotfiles/config/zsh/completions/_ws
  dotfiles/windows/AppData/Roaming/nushell/config.nu.tera
  dotfiles/windows/Documents/PowerShell/Microsoft.PowerShell_profile.ps1.tera
  crates/ws/src/cli.rs crates/ws/src/complete.rs tasks/dotfiles-snapshot tasks/dotfiles-baseline tasks/ws-activate
  scripts/update.ps1 README.md crates/ws/tests/fixtures/phase2/prefs_template.toml)

early() {
  printf 'STOP: %s\n' "$1"
  exit 2
}

# --- arguments and the starting environment ------------------------------------------------
USAGE='usage: env -i HOME="$HOME" PATH=/usr/bin:/bin /usr/bin/bash accept-28a-linux.sh POINTER SHA256 CHECKOUT PYTHON OLD_RELEASE OUTDIR [fzf=PATH] [nu=PATH] [pwsh=PATH] [oldpy=PATH] </dev/null'
[ "$#" -ge 6 ] && [ "$#" -le 10 ] || early "$USAGE"
POINTER=$1 SHA=$2 SRC=$3 PY=$4 OLDREL=$5 OUT=$6
shift 6
declare -A EXTRA=()
for a in "$@"; do
  case $a in
  fzf=/* | nu=/* | pwsh=/* | oldpy=/*)
    [ -z "${EXTRA[${a%%=*}]+x}" ] || early "${a%%=*}= is given twice"
    EXTRA[${a%%=*}]=${a#*=}
    ;;
  *) early "not an argument this takes: $a (fzf=, nu=, pwsh= or oldpy= and an absolute path)" ;;
  esac
done
for n in $(compgen -e); do
  case $n in HOME | PATH | PWD | SHLVL | _ | OLDPWD) ;; *) early "the environment holds $n: start this with env -i as its first lines say" ;; esac
done
[ "${PATH-}" = /usr/bin:/bin ] || early "PATH must be /usr/bin:/bin (start this with env -i as its first lines say)"
case ${HOME-} in /?*) ;; *) early "HOME must be an absolute path" ;; esac
LC_ALL=C
export LC_ALL
for t in env timeout find sha256sum readlink mkdir rmdir rm chmod cp ln sort grep xargs stat head wc date uname tr cat git tar bash mktemp; do
  [ -x "/usr/bin/$t" ] || early "/usr/bin/$t is missing"
done
case $POINTER in /*) ;; *) early "POINTER must be an absolute path" ;; esac
[[ $SHA =~ ^[0-9a-f]{64}$ ]] || early "SHA256 must be 64 lowercase hexadecimal digits"
[ "$SHA" = "$SHA_0200" ] || early "SHA256 is not the released Linux ws 0.2.0's ($SHA_0200): this procedure is for that release"
case $SRC in /*) ;; *) early "CHECKOUT must be an absolute path" ;; esac
while [ "${SRC%/}" != "$SRC" ]; do SRC=${SRC%/}; done
for f in scripts/ws/ws.py scripts/ws/actions.toml tests/ws/test_shim.py tests/ws/test_wrappers.py scripts/test-ws.sh; do
  [ -f "$SRC/$f" ] || early "CHECKOUT has no $f: it is not a stage 2.8a tree"
done
[ ! -e "$SRC/scripts/ws/wslib/cli.py" ] || early "CHECKOUT still has scripts/ws/wslib/cli.py: it is not a stage 2.8a tree"
elf() { # $1 resolves to an ELF program that is not mise (never a shim, a script or a launcher)
  local real magic=
  real=$(/usr/bin/readlink -f -- "$1") || return 1
  case $real in */mise | */shims/*) return 1 ;; esac
  case $1 in */shims/*) return 1 ;; esac
  [ -f "$real" ] && [ -x "$real" ] || return 1
  IFS= read -r -n 4 magic <"$real"
  [ "$magic" = $'\x7fELF' ]
}
case $PY in /*) ;; *) early "PYTHON must be an absolute path" ;; esac
elf "$PY" || early "PYTHON must be an interpreter itself (an ELF program, not mise, a shim or a script): $PY"
PYREAL=$(/usr/bin/readlink -f -- "$PY")
case $OLDREL in /*) ;; *) early "OLD_RELEASE must be an absolute path" ;; esac
[ -f "$OLDREL" ] && [ ! -L "$OLDREL" ] || early "OLD_RELEASE must be a plain file (the installed 0.1.18 executable): $OLDREL"
got=$(/usr/bin/sha256sum <"$OLDREL") got=${got%% *}
[ "$got" = "$SHA_0118" ] || early "OLD_RELEASE is not the released Linux ws 0.1.18 (SHA-256 $got, not $SHA_0118): $OLDREL"
declare -A XREAL=()
for n in "${!EXTRA[@]}"; do
  elf "${EXTRA[$n]}" || early "$n= must be the program itself (an ELF program, not mise, a shim or a script): ${EXTRA[$n]}"
  XREAL[$n]=$(/usr/bin/readlink -f -- "${EXTRA[$n]}")
  if [ "$n" != oldpy ] && [ "${XREAL[$n]##*/}" != "$n" ]; then early "$n= resolves to ${XREAL[$n]}, which is not $n itself"; fi
done
for d in /usr/bin /bin; do
  for n in mise wpy; do
    [ ! -e "$d/$n" ] || early "$d/$n exists: the suite would find it on its PATH (it puts no real $n there by design)"
  done
done
case $OUT in /?*) ;; *) early "OUTDIR must be an absolute path" ;; esac
while [ "${OUT%/}" != "$OUT" ]; do OUT=${OUT%/}; done
[ -n "${OUT##*/}" ] || early "OUTDIR must name a directory"
PROD_STATE=$HOME/.local/state/workstation
PROD_CFG=$HOME/.config/workstation
parent=$(/usr/bin/readlink -f -- "${OUT%/*}/") || early "OUTDIR's parent cannot be resolved"
[ -d "$parent" ] || early "OUTDIR's parent is not a directory"
for inside in "$HOME" "$SRC" "$PROD_STATE" "$PROD_CFG"; do
  r=$(/usr/bin/readlink -f -- "$inside" 2>/dev/null) || continue
  case "$parent/" in "$r"/*) early "OUTDIR must not be inside $inside" ;; esac
done
OUT=$parent/${OUT##*/}
# The suite's bash insert test reads an editable line on an 80-column terminal: "$ touch
# '<OUTDIR>/w/h/tmp/ws-test-XXXXXXXX/ran'". A longer path scrolls it, and the test fails for that.
[ "${#OUT}" -le 36 ] || early "OUTDIR is ${#OUT} characters long; at most 36, or the suite's 80-column terminal test fails for its length alone"
/usr/bin/mkdir -- "$OUT" 2>/dev/null || early "could not make $OUT: it must not exist yet, and its parent must"
/usr/bin/mkdir -- "$OUT/tmp" "$OUT/cases" || early "could not make $OUT's parts"
LOG=$OUT/log.txt
RES=$OUT/results.txt
: >"$RES" || early "could not write $RES"
exec 4>&1 1>>"$LOG" 2>&1

N_PASS=0 N_FAIL=0 N_NV=0
W='' WS='' W_ID='' BIN='' OLDBIN='' TREE='' TREE_NOWS='' STANDIN_SHA='' CODE='' R='' HEAD_REV=''
SUMMARY=() ENVS=() F=()
declare -A REC=() TOOLSHA=()

log() { printf '%s\n' "$*"; }
both() {
  printf '%s\n' "$1"
  printf '%s\n' "$1" >>"$RES"
}
check() { # $1: 0 when it holds; $2: what was checked
  if [ "$1" = 0 ]; then
    N_PASS=$((N_PASS + 1))
    both "PASS: $2"
  else
    N_FAIL=$((N_FAIL + 1))
    both "FAIL: $2"
  fi
}
notverified() {
  N_NV=$((N_NV + 1))
  both "NOT VERIFIED: $1"
}
note() { both "NOTE: $1"; }
sha_of() { # the SHA-256 of a regular file's bytes (read through standard input: no name is parsed)
  local s
  s=$(/usr/bin/timeout 120 /usr/bin/sha256sum <"$1") || return 1
  printf '%s\n' "${s%% *}"
}
put() { printf '%s' "$2" >"$1"; }

finish() {
  local verdict
  if [ "$N_FAIL" -gt 0 ]; then
    verdict=FAIL
  elif [ "$N_NV" -gt 0 ] || [ "$N_PASS" = 0 ]; then
    verdict=INCOMPLETE
  else verdict=PASS; fi
  both "VERDICT: $verdict ($N_PASS passed, $N_FAIL failed, $N_NV not verified)"
  {
    printf 's28a accept-linux: %s\n' "${SUMMARY_BIN:-binary not identified}"
    for line in "${SUMMARY[@]}"; do printf '%s\n' "$line"; done
    printf 'verdict: %s (%s passed, %s failed, %s not verified)\n' "$verdict" "$N_PASS" "$N_FAIL" "$N_NV"
    printf 'output: %s\n' "$OUT"
  } >&4
  exit "$1"
}

# --- production fingerprints (read only) ------------------------------------------------------

# fingerprint DIR: one line per entry (kind, mode, size, SHA-256 of a file's bytes or a link's
# target, name), links never followed, a directory's size left out; "absent: DIR" when nothing is
# there. Exit 1 when anything could not be read.
fingerprint() {
  local dir=$1 y m s l p sum rc=0 list=$OUT/tmp/fp.list
  if [ ! -e "$dir" ] && [ ! -L "$dir" ]; then
    printf 'absent: %q\n' "$dir"
    return 0
  fi
  /usr/bin/find "$dir" -printf '%y\0%m\0%s\0%l\0%P\0' >"$list" 2>"$OUT/tmp/fp.err" || rc=1
  while IFS= read -r -d '' y && IFS= read -r -d '' m && IFS= read -r -d '' s && IFS= read -r -d '' l && IFS= read -r -d '' p; do
    case $y in
    f) sum=$(sha_of "$dir${p:+/$p}") || {
      sum=NOT-READ
      rc=1
    } ;;
    l) sum="-> $(printf '%q' "$l")" ;;
    d) s=- sum=- ;;
    *) sum=- ;;
    esac
    printf '%s %s %s %s %q\n' "$y" "$m" "$s" "$sum" "${p:-.}"
  done <"$list"
  [ "$rc" = 0 ] || printf 'NOT COLLECTED: %s\n' "$(/usr/bin/head -c 300 "$OUT/tmp/fp.err")"
  return "$rc"
}
one_file() { # FILE: kind, mode, size and SHA-256 of one entry (never followed), or absent
  local k
  k=$(/usr/bin/find "$1" -maxdepth 0 -printf '%y %m %s %l' 2>/dev/null) || k=''
  case $k in
  '') printf 'absent: %q\n' "$1" ;;
  f*) printf '%s %s %q\n' "$k" "$(sha_of "$1")" "$1" ;;
  *) printf '%s %q\n' "$k" "$1" ;;
  esac
}
G() { # git on the checkout, read only: no configuration of the user's or the system's, no optional locks
  /usr/bin/env -i PATH=/usr/bin:/bin HOME=/nonexistent-accept-28a GIT_CONFIG_NOSYSTEM=1 GIT_CONFIG_GLOBAL=/dev/null LC_ALL=C \
    /usr/bin/timeout -k 5 300 /usr/bin/git --no-optional-locks -c core.fsmonitor=false -c core.untrackedCache=false \
    -c core.autocrlf=false -c core.eol=lf -C "$SRC" "$@" </dev/null
}
RCFILES=(.bashrc .zshrc .zshenv .profile .bash_profile .zprofile .config/bash/completions.bash .config/zsh/completions/_ws
  .config/nushell/config.nu .config/powershell/Microsoft.PowerShell_profile.ps1 .config/powershell/profile.ps1)
production() { # $1 before|after: into OUT/prod-$1.txt; status 1 if anything was not collected whole
  local rc=0 f=$OUT/prod-$1.txt n
  {
    printf '== state %q\n' "$PROD_STATE"
    fingerprint "$PROD_STATE" || rc=1
    printf '== configuration %q\n' "$PROD_CFG"
    fingerprint "$PROD_CFG" || rc=1
    printf '== pointer\n'
    one_file "$POINTER"
    [ -n "$WS" ] && one_file "$WS"
    printf '== rc files\n'
    for n in "${RCFILES[@]}"; do one_file "$HOME/$n"; done
    printf '== checkout %q\n' "$SRC"
    G rev-parse HEAD || rc=1
    printf -- '-- status (tracked and untracked; not ignored)\n'
    G status --porcelain=v1 --untracked-files=all || rc=1
    printf -- '-- scripts/ws, every entry (ignored ones too)\n'
    fingerprint "$SRC/scripts/ws" || rc=1
    printf -- '-- tests/ws, every entry (ignored ones too)\n'
    fingerprint "$SRC/tests/ws" || rc=1
    printf '== programs used\n'
    one_file "$PYREAL"
    one_file "$OLDREL"
    for n in "${!XREAL[@]}"; do one_file "${XREAL[$n]}"; done
  } >"$f" 2>&1
  return "$rc"
}

# --- the scratch root's record ----------------------------------------------------------------

# tree_listing DIR: one line per entry at and under DIR, "kind<TAB>dev:inode<TAB>content<TAB>path"
# (content: a file's SHA-256, a link's target, else -), never following a link. Exit 1 when a name
# holds a tab, a line feed or a backslash (it cannot be recorded, so it is kept), or anything could
# not be listed or read.
tree_listing() {
  local dir=$1 rc=0 line y id l p sum sums=$OUT/tmp/sums.$BASHPID list=$OUT/tmp/list.$BASHPID
  declare -A SUMS=()
  if [ -n "$(/usr/bin/find "$dir" \( -name $'*\t*' -o -name $'*\n*' -o -name '*\\*' \) -print -quit 2>/dev/null)" ]; then
    rc=1
  fi
  /usr/bin/find "$dir" -type f -exec /usr/bin/sha256sum -- {} + >"$sums" 2>/dev/null || rc=1
  while IFS= read -r line; do
    case $line in '\'*) continue ;; esac
    SUMS[${line#*  }]=${line%% *}
  done <"$sums"
  /usr/bin/find "$dir" -printf '%y\t%D:%i\t%l\t%p\n' >"$list" 2>/dev/null || rc=1
  while IFS= read -r line; do
    y=${line%%$'\t'*} line=${line#*$'\t'}
    id=${line%%$'\t'*} line=${line#*$'\t'}
    l=${line%%$'\t'*} p=${line#*$'\t'}
    case $y in
    f) sum=${SUMS[$p]-?} ;;
    l) sum=$l ;;
    *) sum=- ;;
    esac
    printf '%s\t%s\t%s\t%s\n' "$y" "$id" "$sum" "$p"
  done <"$list"
  /usr/bin/rm -f -- "$sums" "$list"
  return "$rc"
}
# snapshot STEP: record every entry now under the scratch root as this procedure's (made by STEP,
# or changed by it); the cleanup removes an entry only while it is as last recorded here.
snapshot() {
  local line path
  declare -A NOW=()
  tree_listing "$W" >"$OUT/tmp/snap" || log "snapshot ($1): some names under $W could not be recorded (they are kept)"
  while IFS= read -r line; do
    path=${line#*$'\t'*$'\t'*$'\t'}
    NOW[$path]=1
    if [ "${REC[$path]-}" != "${line%$'\t'*}" ]; then
      REC[$path]=${line%$'\t'*}
      printf '%s\t%s\n' "$1" "$line" >>"$OUT/made.tsv"
    fi
  done <"$OUT/tmp/snap"
  for path in "${!REC[@]}"; do [ -n "${NOW[$path]-}" ] || unset 'REC[$path]'; done
}
cleanup() {
  local line path cur files=() dirs=() gone=0 kept=0 removed_f=0 removed_d=0 n
  declare -A NOW=()
  log "== cleanup of $W"
  [ -n "$W" ] && [ -d "$W" ] || {
    log "nothing to clean"
    return
  }
  tree_listing "$W" >"$OUT/tmp/now" || log "cleanup: some names under $W cannot be recorded; they are kept"
  while IFS= read -r line; do NOW[${line#*$'\t'*$'\t'*$'\t'}]=${line%$'\t'*}; done <"$OUT/tmp/now"
  : >"$OUT/cleanup.txt"
  while IFS= read -r path; do
    [ -n "$path" ] || continue
    case $path in "$W" | "$W"/*) ;; *)
      printf 'kept (outside the scratch root, never touched): %s\n' "$path" >>"$OUT/cleanup.txt"
      continue
      ;;
    esac
    cur=${NOW[$path]-}
    if [ -z "$cur" ]; then
      gone=$((gone + 1))
    elif [ "$cur" != "${REC[$path]}" ]; then
      printf 'kept (changed since it was recorded): %s\n' "$path" >>"$OUT/cleanup.txt"
    elif [ "${cur%%$'\t'*}" = d ]; then
      dirs+=("$path")
    else
      files+=("$path")
    fi
  done < <(printf '%s\n' "${!REC[@]}" | /usr/bin/sort -r)
  if [ "${#files[@]}" -gt 0 ]; then
    printf '%s\0' "${files[@]}" | /usr/bin/xargs -0 /usr/bin/rm -f -- || log "cleanup: rm reported a failure"
  fi
  if [ "${#dirs[@]}" -gt 0 ]; then
    printf '%s\0' "${dirs[@]}" | /usr/bin/xargs -0 /usr/bin/rmdir -- 2>>"$OUT/cleanup.txt" || log "cleanup: some directories were not empty (kept)"
  fi
  for path in "${files[@]}"; do [ -e "$path" ] || [ -L "$path" ] || removed_f=$((removed_f + 1)); done
  for path in "${dirs[@]}"; do [ -e "$path" ] || removed_d=$((removed_d + 1)); done
  [ -e "$W" ] && /usr/bin/find "$W" -printf 'kept (left in the scratch root): %y %p\n' >>"$OUT/cleanup.txt" 2>&1
  kept=$(/usr/bin/grep -c '^kept' "$OUT/cleanup.txt")
  n="removed $removed_f files and links and $removed_d directories of what was recorded"
  [ "$gone" = 0 ] || n+="; $gone recorded entries were already gone"
  log "cleanup: $n"
  if [ -e "$W" ]; then
    check 1 "cleanup removed everything this procedure made, and only that: $kept entries kept and named in $OUT/cleanup.txt ($n)"
    SUMMARY+=("cleanup: $kept entries kept (see cleanup.txt)")
  else
    check 0 "cleanup removed everything this procedure made, and only that ($n; $W is gone)"
    SUMMARY+=("cleanup: everything it made removed")
  fi
}
stop() {
  check 1 "$1"
  SUMMARY+=("STOP: $1")
  [ -n "$W" ] && cleanup
  finish 1
}

# --- fixed texts ------------------------------------------------------------------------------
IFS= read -r -d '' STANDIN <<'SH'
#!/bin/bash
# The stage 2.8a acceptance's stand-in: a fixed text, copied under the name of each program a
# start in a world may reach, and of each interpreter tripwire. It finds its world from where it
# is (<world>/bin/<name>) and records each call in <world>/fake/<name>.calls with ONE append: the
# number of arguments; the presence, never the value, of WS_SELF, WS_NATIVE and
# WS_DISPATCH_DEPTH; the working directory; the arguments, each escaped (\\ \t \n \r); all
# tab-separated. Then it answers from <world>/fake/<name>.*: .rules (lines TEXT|FILE|EXIT: the
# first TEXT found in the space-joined arguments prints FILE and exits EXIT), .exit (the status;
# 1 when absent). It uses bash builtins only and starts nothing.
self=$0
case $self in /*) ;; *) self=$PWD/$self ;; esac
name=${self##*/}
world=${self%/*}
world=${world%/*}
fake=$world/fake
line=$#
for v in WS_SELF WS_NATIVE WS_DISPATCH_DEPTH; do
  if [ -z "${!v+x}" ]; then line+=$'\t'"$v=<unset>"
  elif [ -z "${!v}" ]; then line+=$'\t'"$v=<empty>"
  else line+=$'\t'"$v=<set>"; fi
done
a=$PWD
a=${a//\\/\\\\} a=${a//$'\t'/\\t} a=${a//$'\n'/\\n} a=${a//$'\r'/\\r}
line+=$'\t'"cwd=$a"
for a in "$@"; do
  a=${a//\\/\\\\} a=${a//$'\t'/\\t} a=${a//$'\n'/\\n} a=${a//$'\r'/\\r}
  line+=$'\t'"$a"
done
printf '%s\n' "$line" >>"$fake/$name.calls" || {
  printf '%s (stand-in): this call could not be recorded\n' "$name" >&2
  exit 70
}
if [ -f "$fake/$name.rules" ]; then
  asked="$*"
  while IFS='|' read -r text file code || [ -n "$text" ]; do
    [ -n "$text" ] || continue
    case $asked in
    *"$text"*)
      if [ -n "$file" ] && [ -f "$fake/$file" ]; then
        while IFS= read -r l || [ -n "$l" ]; do printf '%s\n' "$l"; done <"$fake/$file"
      fi
      exit "${code:-0}"
      ;;
    esac
  done <"$fake/$name.rules"
fi
code=1
if [ -f "$fake/$name.exit" ]; then IFS= read -r code <"$fake/$name.exit"; fi
exit "${code:-1}"
SH

IFS= read -r -d '' TRIPWIRE_PY <<'PY'
# The stage 2.8a acceptance's tripwire, at scripts/ws/ws.py in a world whose shell holds a
# current ws function: a current function never runs ws.py, so this is never started. If it is,
# it records that beside itself (ws.py.ran) and exits 97.
import os
import sys
with open(os.path.join(os.path.dirname(os.path.abspath(__file__)), "ws.py.ran"), "a") as f:
    f.write(" ".join(sys.argv[1:]) + "\n")
sys.exit(97)
PY

IFS= read -r -d '' DIRECT <<'SH'
# The stage 2.8a acceptance's "started directly": the binary at the scratch pointer, with the
# WS_OUT and WS_SHELL a wrapper gives it, and nothing else of a wrapper.
ws() { WS_OUT="$WSX_OUT" WS_SHELL="$WSX_SHELL" "$HOME/.local/bin/ws" "$@"; }
SH

IFS= read -r -d '' COUNT_PY <<'PY'
"""The stage 2.8a acceptance's catalogue check (a harness, never ws): which entries
`ws actions --json` should list here, read from actions.toml: each [[action]] whose `os` (default
both) has OS, whose `shells` (default all) have SHELL, and whose `requires` are all programs in
PATH's directories (with PATHEXT's endings on Windows). Compared, in order, with what the binary
listed. Usage: python -I -B count.py ACTIONS_TOML LISTED_JSON PATH SHELL OS
Prints: the counts, the ids missing, the ids extra, the sources; exit 0 when the ids are the same
in the same order and every entry's source is scripts/ws/actions.toml."""
import json
import os
import sys
import tomllib

toml_file, listed_file, path, shell, osname = sys.argv[1:6]
with open(toml_file, "rb") as f:
    catalogue = tomllib.load(f)
with open(listed_file, encoding="utf-8") as f:
    listed = json.load(f)
endings = [""]
if osname == "windows":
    endings += [e.lower() for e in os.environ.get("PATHEXT", "").split(";") if e]


def found(program):
    for d in path.split(os.pathsep):
        for e in endings:
            p = os.path.join(d, program + e)
            if d and os.path.isfile(p) and os.access(p, os.X_OK):
                return True
    return False


def applies(a):
    if "os" in a and osname not in a["os"]:
        return False
    if "shells" in a and shell not in a["shells"]:
        return False
    return all(found(r) for r in a.get("requires", []))


actions = catalogue.get("action", [])
want = [a["id"] for a in actions if applies(a)]
got = [e.get("id") for e in listed]
sources = sorted({str(e.get("source")) for e in listed})
print("catalogue entries %d, applying here %d, listed %d" % (len(actions), len(want), len(got)))
print("missing: %s" % [i for i in want if i not in got])
print("extra: %s" % [i for i in got if i not in want])
print("sources: %s" % sources)
sys.exit(0 if got == want and sources == ["scripts/ws/actions.toml"] else 1)
PY

# --- worlds -----------------------------------------------------------------------------------

# build_world R KIND VARIANT POINTER: a new world. KIND plain (PATH: the stand-ins alone) or shell
# (the stand-ins and links to mktemp and rm). VARIANT: dir (a shell function that starts the binary
# directly), cur (the tree's current function; ws.py a tripwire), old (the old function; ws.py the
# tree's notice), none. POINTER yes: home/.local/bin/ws links to the binary's scratch copy.
build_world() {
  local R=$1 kind=$2 variant=$3 ptr=$4 shell=${5:-} n exes=()
  /usr/bin/mkdir -m 700 -- "$R" || return 1
  /usr/bin/mkdir -p -- "$R/home/.config/mise/scripts/ws" "$R/home/projects/app dir/.git" "$R/home/.local/bin" \
    "$R/state" "$R/cfg" "$R/bin" "$R/fake" "$R/out" "$R/tmp" "$R/cwd" || return 1
  /usr/bin/mkdir -m 700 -- "$R/run" || return 1
  put "$R/home/projects/app dir/.git/HEAD" $'ref: refs/heads/main\n' || return 1
  /usr/bin/cp -- "$TREE/scripts/ws/actions.toml" "$R/home/.config/mise/scripts/ws/actions.toml" || return 1
  for n in "${STANDINS[@]}" "${TRIPWIRES[@]}"; do
    put "$R/bin/$n" "$STANDIN" || return 1
    exes+=("$R/bin/$n")
  done
  for n in "${TRIPWIRES[@]}"; do put "$R/fake/$n.exit" $'97\n' || return 1; done
  put "$R/fake/mise.rules" $'which python3|python-path|0\ntasks ls|tasks.json|0\n' || return 1
  put "$R/fake/python-path" "$PYREAL"$'\n' || return 1
  put "$R/fake/tasks.json" $'[]\n' || return 1
  /usr/bin/chmod 755 -- "${exes[@]}" || return 1
  if [ "$kind" = shell ]; then
    /usr/bin/mkdir -- "$R/sys" && /usr/bin/ln -s /usr/bin/mktemp "$R/sys/mktemp" && /usr/bin/ln -s /usr/bin/rm "$R/sys/rm" || return 1
  fi
  case $variant in
  dir) put "$R/funcs" "$DIRECT" || return 1 ;;
  cur)
    put "$R/home/.config/mise/scripts/ws/ws.py" "$TRIPWIRE_PY" || return 1
    ws_body "$TREE/dotfiles/${shell}rc.tera" >"$R/funcs" || return 1
    ;;
  old)
    /usr/bin/cp -- "$TREE/scripts/ws/ws.py" "$R/home/.config/mise/scripts/ws/ws.py" || return 1
    /usr/bin/cp -- "$TREE/tests/ws/old_wrappers/$shell" "$R/funcs" || return 1
    ;;
  none) ;;
  *) return 1 ;;
  esac
  if [ "$ptr" = yes ]; then /usr/bin/ln -s -- "$BIN" "$R/home/.local/bin/ws" || return 1; fi
  return 0
}
new_world() { # LABEL KIND VARIANT POINTER [SHELL]: build it and record it; sets R
  R=$W/$1
  if ! build_world "$R" "$2" "$3" "$4" "${5:-}"; then
    snapshot "$1"
    check 1 "$1: its world was built"
    return 1
  fi
  snapshot "$1"
}
# world_env R KIND EXTRA...: the environment of a start in world R, its own values only. Sets ENVS.
world_env() {
  local R=$1 kind=$2
  shift 2
  if [ "$kind" = shell ]; then ENVS=(PATH="$R/bin:$R/sys"); else ENVS=(PATH="$R/bin"); fi
  ENVS+=(HOME="$R/home" WS_STATE_DIR="$R/state" WS_CONFIG_DIR="$R/cfg" TMPDIR="$R/tmp" XDG_RUNTIME_DIR="$R/run"
    WS_NONINTERACTIVE=1 LANG=C.UTF-8 PYTHONDONTWRITEBYTECODE=1)
  [ "$kind" = shell ] && ENVS+=(WS_MUX=zellij)
  ENVS+=("$@")
}
# guard R CWD PROGRAM: before every start in a world, the one yes or no. The binary is still the
# identified copy; the scratch root is the one made; the world's bin holds exactly the stand-ins
# (each the fixed text), its sys (if any) exactly the links to mktemp and rm; every variable is
# one of the world's and every path in one inside the world (WS_REPO: inside the scratch root);
# the program is the binary or a shell by its path; the working directory is inside the world.
guard() {
  local R=$1 cwd=$2 program=$3 bad=() e n v want got line
  [ "$(sha_of "$BIN")" = "$SHA" ] && [ "$(/usr/bin/stat -c '%d:%i' -- "$BIN")" = "$BIN_ID" ] || bad+=("the binary's copy is not the identified one")
  [ "$(/usr/bin/stat -c '%d:%i:%a:%u' -- "$W")" = "$W_ID" ] || bad+=("the scratch root changed")
  want=$(printf '%s\n' "${STANDINS[@]}" "${TRIPWIRES[@]}" | /usr/bin/sort)
  got=$(/usr/bin/find "$R/bin" -mindepth 1 -printf '%f\n' | /usr/bin/sort)
  [ "$got" = "$want" ] || bad+=("the world's bin is not exactly the stand-ins")
  while IFS= read -r line; do
    [ "${line%% *}" = f ] || bad+=("${line#* } is not a plain file")
  done < <(/usr/bin/find "$R/bin" -mindepth 1 -printf '%y %p\n')
  while IFS= read -r line; do
    [ "${line%% *}" = "$STANDIN_SHA" ] || bad+=("${line#*  } is not the stand-in")
  done < <(/usr/bin/find "$R/bin" -mindepth 1 -type f -exec /usr/bin/sha256sum -- {} +)
  if [ -e "$R/sys" ]; then
    got=$(/usr/bin/find "$R/sys" -mindepth 1 -printf '%y %f %l\n' | /usr/bin/sort)
    [ "$got" = $'l mktemp /usr/bin/mktemp\nl rm /usr/bin/rm' ] || bad+=("the world's sys is not exactly the links to mktemp and rm")
  fi
  for e in "${ENVS[@]}"; do
    n=${e%%=*} v=${e#*=}
    case $n in
    PATH) [ "$v" = "$R/bin" ] || [ "$v" = "$R/bin:$R/sys" ] || bad+=("PATH is not the world's own") ;;
    HOME | WS_STATE_DIR | WS_CONFIG_DIR | TMPDIR | XDG_RUNTIME_DIR | WSX_OUT)
      case $v in "$R"/*) ;; *) bad+=("$n is outside the world") ;; esac
      case $v in *'/../'* | *'/..') bad+=("$n climbs out") ;; esac
      ;;
    WS_REPO) case $v in "$W"/tree | "$W"/tree-nows) ;; *) bad+=("WS_REPO is not one of the exports") ;; esac ;;
    WS_NONINTERACTIVE | LANG | PYTHONDONTWRITEBYTECODE | WS_MUX | WS_SHELL | WSX_SHELL) ;;
    *) bad+=("$n is not one of the world's variables") ;;
    esac
  done
  case $program in "$BIN" | /usr/bin/bash | "$ZSH") ;; *) bad+=("$program is not the binary or a shell") ;; esac
  case $cwd in "$R"/*) [ -d "$cwd" ] || bad+=("the working directory is not there") ;; *) bad+=("the working directory is outside the world") ;; esac
  if [ "${#bad[@]}" -gt 0 ]; then
    printf 'guard: %s\n' "${bad[@]}"
    return 1
  fi
  return 0
}
# start LABEL R CWD PROGRAM ARGS...: one start in world R with ENVS, its input empty, its output in
# OUT/cases/LABEL. Sets CODE (its status, or "guard": nothing was started).
start() {
  local label=$1 R=$2 cwd=$3 d=$OUT/cases/$1
  shift 3
  /usr/bin/mkdir -p -- "$d" || return 1
  printf '%s\n' "$@" >"$d/argv"
  printf '%s\n' "${ENVS[@]}" >"$d/env"
  if ! guard "$R" "$cwd" "$1" >"$d/guard" 2>&1; then
    CODE=guard
    return 1
  fi
  (cd -- "$cwd" && exec /usr/bin/env -i "${ENVS[@]}" /usr/bin/timeout -k 5 "$DEADLINE" "$@") </dev/null >"$d/stdout" 2>"$d/stderr"
  CODE=$?
  printf '%s\n' "$CODE" >"$d/code"
  return 0
}
text() { # FILE ROOT: the file as text, carriage returns dropped, ROOT made <ROOT>
  local t=
  [ -f "$1" ] && IFS= read -r -d '' t <"$1"
  t=${t//$'\r'/}
  [ -n "${2:-}" ] && t=${t//"$2"/<ROOT>}
  printf '%s' "$t"
}
split_tabs() { # $1 -> the array F, split exactly at each tab (empty fields kept)
  local s=$1
  F=()
  while :; do
    case $s in
    *$'\t'*) F+=("${s%%$'\t'*}") s=${s#*$'\t'} ;;
    *)
      F+=("$s")
      break
      ;;
    esac
  done
}
# world_problems R VARIANT: one line for each thing wrong in a world's records: the tripwire
# ws.py ran; an interpreter tripwire was started; mise was asked `which` (an old function's
# python-cli may ask `which python3`, and nothing else may); a hand-off variable reached a child.
world_problems() {
  local R=$1 v=$2 f name line k n
  [ -e "$R/home/.config/mise/scripts/ws/ws.py.ran" ] && printf 'the tripwire ws.py was started\n'
  for n in "${TRIPWIRES[@]}"; do [ -e "$R/fake/$n.calls" ] && printf 'the %s tripwire was started\n' "$n"; done
  for f in "$R"/fake/*.calls; do
    [ -e "$f" ] || continue
    name=${f##*/} name=${name%.calls}
    case " ${TRIPWIRES[*]} " in *" $name "*) continue ;; esac
    while IFS= read -r line || [ -n "$line" ]; do
      split_tabs "$line"
      if [ "${#F[@]}" -lt 5 ] || [ "${F[0]}" != $((${#F[@]} - 5)) ]; then
        printf '%s: a record that is not whole\n' "$name"
        continue
      fi
      [ "${F[1]}" = 'WS_SELF=<unset>' ] || printf '%s: WS_SELF reached it\n' "$name"
      [ "${F[2]}" = 'WS_NATIVE=<unset>' ] || printf '%s: WS_NATIVE reached it\n' "$name"
      [ "${F[3]}" = 'WS_DISPATCH_DEPTH=<unset>' ] || printf '%s: WS_DISPATCH_DEPTH reached it\n' "$name"
      if [ "$name" = mise ]; then
        for ((k = 5; k < ${#F[@]}; k++)); do
          if [ "${F[k]}" = which ]; then
            if [ "$v" = old ] && [ "${F[k + 1]-}" = python3 ] && [ $((k + 2)) = "${#F[@]}" ]; then :; else
              printf 'mise was asked `which`: %s\n' "${line//"$R"/<ROOT>}"
            fi
          fi
        done
      fi
    done <"$f"
  done
}
ws_body() { # FILE: its `ws() {` function, to the first `}` line after it; status 1 if there is none
  local line on=0
  while IFS= read -r line || [ -n "$line" ]; do
    if [ "$on" = 0 ]; then
      if [ "$line" = 'ws() {' ]; then
        on=1
        printf '%s\n' "$line"
      fi
      continue
    fi
    printf '%s\n' "$line"
    [ "$line" = '}' ] && return 0
  done <"$1"
  return 1
}
NAMES_WSPY='(^|[^[:alnum:]_.-])ws\.py([^[:alnum:]_]|$)'
NL=$'\n'

# =================================================================================================
log "stage 2.8a host acceptance, Linux: started $(/usr/bin/date -u '+%Y-%m-%dT%H:%M:%SZ')"
log "bash ${BASH_VERSION}; $(/usr/bin/uname -sr)"
v=$(/usr/bin/timeout --version </dev/null | /usr/bin/head -1)
case $v in *coreutils*) log "deadlines: $v" ;; *) stop "/usr/bin/timeout is not coreutils' timeout: nothing was started" ;; esac
ZSH=''
for z in /usr/bin/zsh /bin/zsh; do
  if [ -z "$ZSH" ] && elf "$z"; then ZSH=$z; fi
done

# --- 1. the binary: identified, never started where it is ----------------------------------------
WS=$(/usr/bin/readlink -f -- "$POINTER") && [ -f "$WS" ] && [ ! -L "$WS" ] || {
  WS=''
  stop "the pointer $POINTER does not resolve to a plain file: nothing was started"
}
got=$(sha_of "$WS")
[ "$got" = "$SHA" ] || {
  WS=''
  stop "the file $POINTER resolves to does not have the expected SHA-256 (it has ${got:-none}): nothing was started"
}
check 0 "the pointer resolves to a plain file with the released SHA-256 ($SHA): $WS"
SUMMARY_BIN="sha256 ${SHA:0:12}..."

# --- 2. production, before ----------------------------------------------------------------------
production before
PROD_BEFORE=$?
if [ "$PROD_BEFORE" = 0 ]; then log "production, before: $OUT/prod-before.txt"; else notverified "the production fingerprint before could not be collected whole ($OUT/prod-before.txt)"; fi

# --- 3. the scratch root, the fixed texts, the copies -------------------------------------------
W=$OUT/w
/usr/bin/mkdir -m 700 -- "$W" || {
  W=''
  stop "the scratch root $OUT/w could not be made: nothing was started"
}
if [ -L "$W" ] || [ ! -O "$W" ] || [ -n "$(/usr/bin/find "$W" -mindepth 1 -print -quit)" ] || [ "$(cd -- "$W" && pwd -P)" != "$W" ]; then
  W=''
  stop "the scratch root is not new, empty, a plain directory and this user's: nothing was started"
fi
W_ID=$(/usr/bin/stat -c '%d:%i:%a:%u' -- "$W")
log "scratch root: $W ($W_ID)"
/usr/bin/mkdir -- "$W/lib" "$W/rel" && put "$W/lib/standin" "$STANDIN" && put "$W/lib/count.py" "$COUNT_PY" ||
  stop "the fixed texts could not be written: nothing was started"
STANDIN_SHA=$(sha_of "$W/lib/standin")
log "stand-in: SHA-256 $STANDIN_SHA; count.py: SHA-256 $(sha_of "$W/lib/count.py")"
BIN=$W/rel/ws OLDBIN=$W/rel/ws-0.1.18
/usr/bin/cp -- "$WS" "$BIN" && /usr/bin/chmod 555 -- "$BIN" && /usr/bin/cp -- "$OLDREL" "$OLDBIN" && /usr/bin/chmod 555 -- "$OLDBIN" ||
  stop "the binaries could not be copied into scratch: nothing was started"
[ "$(sha_of "$BIN")" = "$SHA" ] && [ "$(sha_of "$OLDBIN")" = "$SHA_0118" ] ||
  stop "a scratch copy is not the identified binary: nothing was started"
BIN_ID=$(/usr/bin/stat -c '%d:%i' -- "$BIN")
check 0 "read-only scratch copies, each checked by SHA-256: the deployed 0.2.0 ($BIN) and 0.1.18 ($OLDBIN)"
snapshot setup

# --- 4. the exported tree, and the live checkout's files -------------------------------------------
HEAD_REV=$(G rev-parse HEAD 2>/dev/null)
for t in tree tree-nows; do
  /usr/bin/mkdir -- "$W/$t" || stop "could not make $W/$t"
  G archive --format=tar HEAD | /usr/bin/tar -x -p -f - -C "$W/$t"
  st=("${PIPESTATUS[@]}")
  [ "${st[0]}" = 0 ] && [ "${st[1]}" = 0 ] || {
    snapshot export
    stop "the checkout could not be exported (git archive HEAD: git ${st[0]}, tar ${st[1]})"
  }
done
TREE=$W/tree TREE_NOWS=$W/tree-nows
/usr/bin/rm -f -- "$TREE_NOWS/scripts/ws/ws.py"
snapshot export
tree_listing "$TREE" | /usr/bin/sort >"$OUT/tmp/tree-then"
tree_listing "$TREE_NOWS" | /usr/bin/sort >"$OUT/tmp/nows-then"
[ -f "$TREE/scripts/ws/ws.py" ] && [ ! -e "$TREE_NOWS/scripts/ws/ws.py" ]
check $? "the checkout's HEAD ($HEAD_REV) exported twice with git archive: $TREE, and $TREE_NOWS without scripts/ws/ws.py"
diffs=() n=0
while IFS= read -r p; do
  p=${p#"$TREE"/}
  n=$((n + 1))
  [ -f "$SRC/$p" ] && [ ! -L "$SRC/$p" ] && [ "$(sha_of "$SRC/$p")" = "$(sha_of "$TREE/$p")" ] || diffs+=("$p")
done < <(/usr/bin/find "$TREE/scripts/ws" "$TREE/tests/ws" -type f | /usr/bin/sort)
[ "${#diffs[@]}" = 0 ] && [ "$n" -gt 10 ]
check $? "the export's scripts/ws/ws.py, scripts/ws/actions.toml and every file of tests/ws ($n files) are byte for byte the live checkout's${diffs:+; differ: ${diffs[*]}}"
diffs=()
for p in "${SUITE_INPUTS[@]}"; do
  [ -f "$TREE/$p" ] && [ -f "$SRC/$p" ] && [ "$(sha_of "$SRC/$p")" = "$(sha_of "$TREE/$p")" ] || diffs+=("$p")
done
[ "${#diffs[@]}" = 0 ]
check $? "the suite's other inputs (${#SUITE_INPUTS[@]} files: the scripts it runs, the rc and profile templates, the lists it reads) are byte for byte the live checkout's${diffs:+; differ: ${diffs[*]}}"
G status --porcelain=v1 --untracked-files=no >"$OUT/checkout-status.txt" 2>&1
if [ -s "$OUT/checkout-status.txt" ]; then
  note "the live checkout's tracked files that differ from HEAD: $(/usr/bin/tr '\n' ';' <"$OUT/checkout-status.txt")"
fi
for k in WS_RELEASED_0200:"$SHA_0200" WS_RELEASED_0118:"$SHA_0118"; do
  /usr/bin/grep -qF -- "\"${k%%:*}\": \"${k#*:}\"" "$TREE/tests/ws/test_shim.py"
  check $? "the suite's test_shim.py holds ${k%%:*} to the SHA-256 this procedure checked (${k#*:})"
done
# What the live checkout keeps under scripts/ws and tests/ws that the tree does not (ignored files
# the update left, such as bytecode caches): read only. Python of ours beside the notice fails
# (what test_shim.py and check_ws hold: scripts/ws tracks actions.toml and ws.py, and holds no other
# .py); a compiled cache whose source is gone, which Python never loads, is noted (the owner's
# decision: the caches stay).
declare -A INTREE=()
while IFS= read -r p; do INTREE[${p#"$TREE"/}]=1; done < <(/usr/bin/find "$TREE/scripts/ws" "$TREE/tests/ws")
extra=() pysrc=()
while IFS= read -r p; do
  p=${p#"$SRC"/}
  [ -n "${INTREE[$p]-}" ] && continue
  extra+=("$p")
  case $p in scripts/ws/*.py) pysrc+=("$p") ;; esac
done < <(/usr/bin/find "$SRC/scripts/ws" "$SRC/tests/ws" 2>/dev/null | /usr/bin/sort)
printf '%s\n' "${extra[@]}" >"$OUT/checkout-extra.txt"
tracked=$(G ls-files -- scripts/ws 2>&1 | /usr/bin/tr '\n' ' ')
[ "${#pysrc[@]}" = 0 ] && [ "$tracked" = 'scripts/ws/actions.toml scripts/ws/ws.py ' ]
check $? "the live checkout holds no Python of ours beside the notice: scripts/ws tracks ${tracked% } and holds no other .py${pysrc:+; it has: ${pysrc[*]}}"
if [ "${#extra[@]}" -gt 0 ]; then
  note "the live checkout keeps ${#extra[@]} entries under scripts/ws and tests/ws that the tree does not have ($((${#extra[@]} - ${#pysrc[@]})) of them no Python source: the ignored caches the update left; never run or loaded here; listed in $OUT/checkout-extra.txt)"
fi

# --- 5. the version, in a world of its own ---------------------------------------------------------
vout=''
if new_world v plain none no; then
  world_env "$R" plain WS_SHELL=bash
  start v-version "$R" "$R/cwd" "$BIN" --version
  vout=$(text "$OUT/cases/v-version/stdout")
  snapshot v-version
fi
if [ "$CODE" = 0 ] && [ "$vout" = "$EXPECTED_VERSION" ]; then
  check 0 "the binary says $EXPECTED_VERSION"
  SUMMARY_BIN="$EXPECTED_VERSION, sha256 ${SHA:0:12}..."
else
  stop "the binary does not say $EXPECTED_VERSION (it said ${vout:-nothing}, exit ${CODE:-none}): nothing else was started"
fi

# --- 5b. the checks can fail: planted faults, nothing started -----------------------------------
if new_world st shell cur yes bash; then
  put "$R/bin/python3" $'#!/bin/sh\nexit 0\n'
  world_env "$R" shell
  guard "$R" "$R/cwd" /usr/bin/bash >"$OUT/tmp/st1" 2>&1
  rc=$?
  [ "$rc" != 0 ] && /usr/bin/grep -qF 'python3 is not the stand-in' "$OUT/tmp/st1"
  check $? "self-test: the guard refuses a world whose python3 is not the stand-in (planted; nothing started)"
  world_env "$R" shell HOME=/tmp/outside-the-world
  guard "$R" "$R/cwd" /usr/bin/bash >"$OUT/tmp/st2" 2>&1
  rc=$?
  [ "$rc" != 0 ] && /usr/bin/grep -qF 'HOME is outside the world' "$OUT/tmp/st2"
  check $? "self-test: the guard refuses a start whose environment names a path outside the world (nothing started)"
  put "$R/home/.config/mise/scripts/ws/ws.py.ran" $'--version\n'
  put "$R/fake/python3.calls" $'0\tWS_SELF=<unset>\tWS_NATIVE=<unset>\tWS_DISPATCH_DEPTH=<unset>\tcwd=/x\n'
  put "$R/fake/mise.calls" $'4\tWS_SELF=<unset>\tWS_NATIVE=<unset>\tWS_DISPATCH_DEPTH=<set>\tcwd=/x\t-C\t/h\twhich\tpython3\n'
  problems=$(world_problems "$R" cur)
  n=0
  for want in 'the tripwire ws.py was started' 'the python3 tripwire was started' 'mise: WS_DISPATCH_DEPTH reached it' 'mise was asked `which`'; do
    case $problems in *"$want"*) n=$((n + 1)) ;; esac
  done
  [ "$n" = 4 ]
  check $? "self-test: the record check finds a started ws.py tripwire, a started interpreter tripwire, a hand-off variable reaching a child and mise asked \`which\` (planted; $n of 4 found)"
  problems=$(world_problems "$R" old)
  case $problems in *'mise was asked `which`'*) ok=1 ;; *) ok=0 ;; esac
  check $ok "self-test: for an old function, mise asked \`which python3\` (its python-cli) is not a finding"
  snapshot self-test
fi

# --- 6. the tree's own suites, against the binary's copy ----------------------------------------
HR=$W/h
/usr/bin/mkdir -p -- "$HR/bin" "$HR/home" "$HR/tmp" "$HR/cwd" && /usr/bin/mkdir -m 700 -- "$HR/run" &&
  /usr/bin/ln -s -- "$PYREAL" "$HR/bin/python3" && /usr/bin/ln -s -- "$PYREAL" "$HR/bin/python" || stop "the suites' harness could not be made"
for n in fzf nu pwsh; do
  if [ -n "${XREAL[$n]-}" ]; then /usr/bin/ln -s -- "${XREAL[$n]}" "$HR/bin/$n" || stop "could not link $n into the harness"; fi
done
for n in "$PYREAL" "$OLDREL" "${XREAL[@]}"; do TOOLSHA[$n]=$(sha_of "$n"); done
snapshot harness
HENV=(HOME="$HR/home" PATH="$HR/bin:/usr/bin:/bin" LANG=C.UTF-8 TMPDIR="$HR/tmp" XDG_RUNTIME_DIR="$HR/run"
  PYTHONDONTWRITEBYTECODE=1 POWERSHELL_TELEMETRY_OPTOUT=1 POWERSHELL_UPDATECHECK=Off
  WS_BIN="$BIN" WS_RELEASED_0200="$BIN" WS_RELEASED_0118="$OLDBIN")
guard_harness() { # the harness's bin is exactly its links, to the identified programs; the copies are the identified ones
  local want got n bad=()
  want="python $PYREAL"$'\n'"python3 $PYREAL"
  for n in fzf nu pwsh; do [ -n "${XREAL[$n]-}" ] && want+=$'\n'"$n ${XREAL[$n]}"; done
  want=$(printf '%s\n' "$want" | /usr/bin/sort)
  got=$(/usr/bin/find "$HR/bin" -mindepth 1 -printf '%f %l\n' | /usr/bin/sort)
  [ "$got" = "$want" ] || bad+=("the harness's bin is not exactly its links")
  for n in "${!TOOLSHA[@]}"; do [ "$(sha_of "$n")" = "${TOOLSHA[$n]}" ] || bad+=("$n changed"); done
  [ "$(sha_of "$BIN")" = "$SHA" ] && [ "$(sha_of "$OLDBIN")" = "$SHA_0118" ] || bad+=("a binary's copy changed")
  [ "${#bad[@]}" = 0 ] || {
    printf 'guard: %s\n' "${bad[@]}"
    return 1
  }
}
# suite LABEL TIMEOUT SCRIPT ARGS...: one of the tree's scripts, run by bash from the harness's
# working directory with HENV; its output in OUT/LABEL.txt. Sets CODE.
suite() {
  local label=$1 bound=$2
  shift 2
  if ! guard_harness >"$OUT/tmp/guard-$label" 2>&1; then
    CODE=guard
    check 1 "$label: the harness guard held before the start ($(/usr/bin/tr '\n' ' ' <"$OUT/tmp/guard-$label"))"
    return 1
  fi
  printf '%s\n' "${HENV[@]}" >"$OUT/$label.env"
  (cd -- "$HR/cwd" && exec /usr/bin/env -i "${HENV[@]}" /usr/bin/timeout -k 10 "$bound" /usr/bin/bash "$@") </dev/null >"$OUT/$label.txt" 2>&1
  CODE=$?
  log "$label: exit $CODE"
  return 0
}
explain() { # a skip's reason: why, for this procedure
  case $1 in
  'mise not installed') printf '%s' "by design: this procedure puts no real mise on the suite's PATH (RealMise, the end-to-end run against the real mise, is CI's ws-ci)" ;;
  'PowerShell not installed') printf '%s' "no pwsh was given (the current and old PowerShell functions; CI's ws-ci runs them, and windows-http on Windows)" ;;
  'fzf not installed' | 'no fzf program on PATH'*) printf '%s' "no fzf was given (the pickers' tests)" ;;
  *) printf '%s' "not expected here" ;;
  esac
}
SUITE_LINE='not run'
suite suite-python 1800 "$TREE/scripts/test-ws.sh"
if [ "$CODE" != guard ]; then
  pl=$(/usr/bin/grep -E '^PASS: ws: ' "$OUT/suite-python.txt" | /usr/bin/tail -1)
  if [ "$CODE" = 0 ] && [[ $pl =~ ^PASS:\ ws:\ ([0-9]+)\ tests\ \(([0-9]+)\ skipped\)$ ]]; then
    ran=${BASH_REMATCH[1]} skipped=${BASH_REMATCH[2]}
    check 0 "scripts/test-ws.sh (the tree's suite, tests/ws) through the deployed binary's copy, 0.2.0 and 0.1.18: $ran tests run, $((ran - skipped)) passed, $skipped skipped, none failed"
    SUITE_LINE="suite: $((ran - skipped)) of $ran passed, $skipped skipped"
    while IFS= read -r line; do
      [[ $line =~ ^\ \ skipped\ ([0-9]+):\ (.*)$ ]] || continue
      notverified "the suite skipped ${BASH_REMATCH[1]} test(s): ${BASH_REMATCH[2]} ($(explain "${BASH_REMATCH[2]}"))"
    done <"$OUT/suite-python.txt"
  else
    check 1 "scripts/test-ws.sh: exit $CODE ($(/usr/bin/grep -E '^(FAIL: ws|PASS: ws|no python)' "$OUT/suite-python.txt" | /usr/bin/tail -1)); see $OUT/suite-python.txt"
    SUITE_LINE="suite: FAILED (exit $CODE)"
  fi
fi
if [ -z "$ZSH" ]; then
  notverified "zsh is not installed: the suite and the wrapper checks ran the bash functions only"
else
  note "zsh: $ZSH (the suite's zsh cases and the wrapper checks below use it)"
fi
older=()
for m in 6 7 8 9 10; do
  for d in /usr/bin /usr/local/bin; do
    if [ -x "$d/python3.$m" ]; then
      older+=("$d/python3.$m")
      break
    fi
  done
done
note "older system interpreters the suite runs the notice on (test_it_runs_on_the_pythons_an_old_function_could_find): ${older[*]:-none}"
snapshot suite-python

NU=${XREAL[nu]-}
for z in /usr/bin/nu /bin/nu; do [ -z "$NU" ] && elf "$z" && NU=$z; done
NU_LINE='nu: not run'
if [ -n "$NU" ]; then
  suite suite-nu 600 "$TREE/scripts/test-config-nu.sh"
  if [ "$CODE" != guard ]; then
    nl=$(/usr/bin/grep -E '^test-config-nu: ' "$OUT/suite-nu.txt" | /usr/bin/tail -1)
    if [ "$CODE" = 0 ] && [[ $nl =~ ^test-config-nu:\ ([0-9]+)\ passed,\ 0\ failed$ ]]; then
      check 0 "scripts/test-config-nu.sh (Nushell's ws, current and old, through the binary's copy; nu $NU): ${BASH_REMATCH[1]} passed, 0 failed"
      NU_LINE="nu: ${BASH_REMATCH[1]} passed"
    else
      check 1 "scripts/test-config-nu.sh: exit $CODE (${nl:-no result line}); see $OUT/suite-nu.txt"
      NU_LINE="nu: FAILED"
    fi
    while IFS= read -r line; do
      notverified "Nushell's suite skipped: ${line#"${line%%[![:space:]]*}"}"
    done < <(/usr/bin/grep -iE 'skip' "$OUT/suite-nu.txt")
  fi
  snapshot suite-nu
else
  notverified "Nushell's ws (scripts/test-config-nu.sh): no nu was given and none is in /usr/bin or /bin (CI's ws-ci runs it)"
fi

SMOKE_LINE=''
smoke() { # LABEL PYTHON: tests/ws/notice-smoke.sh on that interpreter, in front of the binary's copy
  local label=$1 p=$2 sl pv
  suite "smoke-$label" 300 "$TREE/tests/ws/notice-smoke.sh" "$p" "$BIN" "$TREE/scripts/ws/ws.py"
  [ "$CODE" = guard ] && return
  sl=$(/usr/bin/grep -E '^notice-smoke: ' "$OUT/smoke-$label.txt" | /usr/bin/tail -1)
  pv=$(/usr/bin/grep -E '^python: ' "$OUT/smoke-$label.txt" | /usr/bin/head -1)
  [ "$CODE" = 0 ] && [[ $sl =~ ^notice-smoke:\ ([0-9]+)\ passed,\ 0\ failed$ ]]
  check $? "tests/ws/notice-smoke.sh on $p (${pv:-python: ?}) in front of the binary's copy: ${sl:-no result line} (exit $CODE)"
  SMOKE_LINE+="${SMOKE_LINE:+, }${pv#python: } ${sl#notice-smoke: }"
  snapshot "smoke-$label"
}
smoke python "$PYREAL"
if [ -n "${XREAL[oldpy]-}" ]; then
  smoke oldpy "${XREAL[oldpy]}"
  case $(/usr/bin/grep -E '^python: ' "$OUT/smoke-oldpy.txt" 2>/dev/null) in
  'python: 3.'[6-9].* | 'python: 3.10.'*) check 0 "oldpy= is older than 3.11, as an old function may find" ;;
  *) check 1 "oldpy= is older than 3.11 ($(/usr/bin/grep -E '^python: ' "$OUT/smoke-oldpy.txt" 2>/dev/null))" ;;
  esac
else
  notverified "the notice on an interpreter older than 3.11 in front of the binary (notice-smoke.sh): no oldpy= was given${older:+ (the suite ran it on ${older[*]} with a stand-in pointer)}"
fi

# --- 7. the catalogue ------------------------------------------------------------------------------
CAT_LINE='catalogue: not run'
if new_world cat plain none no; then
  ok_runs=0
  for v in a b; do
    repo=$TREE
    [ "$v" = b ] && repo=$TREE_NOWS
    for c in actions help; do
      world_env "$R" plain WS_SHELL=bash WS_REPO="$repo"
      if [ "$c" = actions ]; then start "cat-$v-$c" "$R" "$R/cwd" "$BIN" actions --json; else start "cat-$v-$c" "$R" "$R/cwd" "$BIN" help; fi
      [ "$CODE" = 0 ] && [ ! -s "$OUT/cases/cat-$v-$c/stderr" ] && ok_runs=$((ok_runs + 1))
    done
  done
  [ "$ok_runs" = 4 ]
  check $? "ws actions --json and ws help, on the export with ws.py and without it: each exit 0 with nothing on stderr ($ok_runs of 4)"
  for c in actions help; do
    a=$(
      text "$OUT/cases/cat-a-$c/stdout" "$R"
      printf x
    ) a=${a//"$TREE"/<REPO>}
    b=$(
      text "$OUT/cases/cat-b-$c/stdout" "$R"
      printf x
    ) b=${b//"$TREE_NOWS"/<REPO>}
    [ "$a" = "$b" ] && [ "${#a}" -gt 100 ]
    check $? "ws $c: the same with and without scripts/ws/ws.py ($((${#a} - 1)) bytes, the export's path aside)"
  done
  (cd -- "$W/lib" && exec /usr/bin/env -i PATH=/usr/bin:/bin LANG=C.UTF-8 /usr/bin/timeout -k 5 60 "$PYREAL" -I -B "$W/lib/count.py" \
    "$TREE/scripts/ws/actions.toml" "$OUT/cases/cat-a-actions/stdout" "$R/bin" bash linux) </dev/null >"$OUT/catalogue-count.txt" 2>&1
  rc=$?
  counts=$(/usr/bin/head -1 "$OUT/catalogue-count.txt")
  check $rc "ws actions --json lists exactly the catalogue's entries that apply here, in its order, each from scripts/ws/actions.toml (os linux, shell bash, requires on the world's PATH): $counts"
  hl=$(/usr/bin/wc -l <"$OUT/cases/cat-a-help/stdout")
  /usr/bin/grep -qF 'ws reconcile' "$OUT/cases/cat-a-help/stdout" && [ "$hl" -gt 20 ]
  check $? "ws help prints the catalogue's cheatsheet ($hl lines, ws reconcile among them)"
  problems=$(world_problems "$R" none)
  calls=$(cd -- "$R/fake" && for f in *.calls; do [ -e "$f" ] && printf '%s ' "${f%.calls}"; done)
  [ -z "$problems" ] && [ "${calls% }" = mise ] && ! /usr/bin/grep -qv $'\t''tasks'$'\t''ls'$'\t' "$R/fake/mise.calls"
  check $? "the catalogue's starts asked mise only for its task lists, started no interpreter, passed no hand-off variable (started: ${calls% })${problems:+: ${problems//$'\n'/; }}"
  if [[ $counts =~ ^catalogue\ entries\ ([0-9]+),\ applying\ here\ ([0-9]+),\ listed\ ([0-9]+)$ ]]; then
    CAT_LINE="catalogue: ${BASH_REMATCH[3]} actions listed (the ${BASH_REMATCH[2]} of ${BASH_REMATCH[1]} that apply); help $hl lines; the same without ws.py"
  else
    CAT_LINE="catalogue: $counts"
  fi
  snapshot catalogue
fi

# --- 8. the current, old and direct shell functions, with the binary's copy ---------------------------
SHELLS=(bash)
[ -n "$ZSH" ] && SHELLS+=(zsh)
ODD="$W/nowhere/no such dir \"quoted\" é 日本"
declare -A SCRIPT=(
  ['version']='. "$1"; ws --version; echo "rc=$?"'
  ['args']='. "$1"; ws check-repo "$2"; echo "rc=$?"'
  ['empty']='. "$1"; ws complete open ""; echo "rc=$?"'
  ['complete']='. "$1"; ws complete re; echo "rc=$?"'
  ['handback']='. "$1"; ws open --cd -- "$2"; echo "rc=$?"; pwd'
  ['missing']='. "$1"; ws status --json; echo "rc=$?"'
)
declare -A AGE=(['cur']=current ['old']=old)
declare -A WHO=(['dir']='binary started directly' ['cur']='current function' ['old']='old function'
  ['cur-nop']='current function with no pointer' ['old-nop']='old function with no pointer')
WR_PASS=0 WR_ALL=0
wcheck() {
  WR_ALL=$((WR_ALL + 1))
  [ "$1" = 0 ] && WR_PASS=$((WR_PASS + 1))
  check "$1" "$2"
}
# one SHELL VARIANT CASE [ARG]: the case's script in that world's shell; sets O and E (stdout and
# stderr as text, the world made <ROOT>) and C (the status of the shell)
one() {
  local S=$1 v=$2 c=$3 R=$W/wr-$1-$2 sh
  shift 3
  if [ "$S" = zsh ]; then sh=("$ZSH" -f -c); else sh=(/usr/bin/bash --norc --noprofile -c); fi
  world_env "$R" shell
  [ "${v%-nop}" = dir ] && ENVS+=(WSX_OUT="$R/out/direct.$c" WSX_SHELL="$S")
  start "wr-$S-$v-$c" "$R" "$R/cwd" "${sh[@]}" "${SCRIPT[$c]}" "$S" "$R/funcs" "$@"
  C=$CODE
  O=$(
    text "$OUT/cases/wr-$S-$v-$c/stdout" "$R"
    printf x
  ) O=${O%x}
  E=$(
    text "$OUT/cases/wr-$S-$v-$c/stderr" "$R"
    printf x
  ) E=${E%x}
}
for S in "${SHELLS[@]}"; do
  built=1
  for v in dir cur old; do new_world "wr-$S-$v" shell "$v" yes "$S" || built=0; done
  for v in cur old; do new_world "wr-$S-$v-nop" shell "$v" no "$S" || built=0; done
  [ "$built" = 1 ] || continue
  if [ -n "$(cd -- "$W" && ws_body "$TREE/dotfiles/${S}rc.tera" | /usr/bin/grep -nE "$NAMES_WSPY|python-cli|mise which|command -v")" ]; then
    wcheck 1 "$S: the tree's current ws function names no ws.py, python-cli, mise which or command -v"
  fi
  for c in version args empty complete handback; do
    declare -A o=() e=() k=()
    for v in dir cur old; do
      a=()
      [ "$c" = args ] && a=("$ODD")
      [ "$c" = handback ] && a=("$W/wr-$S-$v/home/projects/app dir")
      one "$S" "$v" "$c" "${a[@]}"
      o[$v]=$O e[$v]=$E k[$v]=$C
    done
    if [ "${k[dir]}" = guard ] || [ "${k[cur]}" = guard ] || [ "${k[old]}" = guard ]; then
      wcheck 1 "$S $c: the guard held before a start (see $OUT/cases/wr-$S-*-$c/guard)"
      continue
    fi
    case $c in
    version)
      [ "${o[dir]}" = "$EXPECTED_VERSION"$'\n'"rc=0"$'\n' ] && [ -z "${e[dir]}" ]
      wcheck $? "$S, the binary started directly: ws --version prints $EXPECTED_VERSION, exit 0, nothing on stderr"
      ;;
    args)
      [[ ${o[dir]} =~ rc=([0-9]+)$'\n'$ ]] && [ "${BASH_REMATCH[1]}" != 0 ] && [[ "${o[dir]}${e[dir]}" == *"$ODD"* ]]
      wcheck $? "$S, the binary started directly: ws check-repo on a path with spaces, quotes and non-ASCII names it whole and exits non-zero ($(printf '%s' "${o[dir]}" | /usr/bin/tail -1))"
      ;;
    empty)
      [[ ${o[dir]} == *$'\n'"rc=0"$'\n' ]] && [ "${o[dir]}" != $'rc=0\n' ]
      wcheck $? "$S, the binary started directly: ws complete open '' (an empty last word) answers, exit 0"
      ;;
    complete)
      [ "${o[dir]}" = $'reconcile\nrecord\nresume\nrc=0\n' ]
      wcheck $? "$S, the binary started directly: ws complete re offers reconcile, record, resume"
      ;;
    handback)
      hb=$(
        text "$W/wr-$S-dir/out/direct.handback" "$W/wr-$S-dir"
        printf x
      ) hb=${hb%x}
      [ "$hb" = $'cd\t<ROOT>/home/projects/app dir\n' ] && [[ ${o[dir]} == *$'rc=0\n<ROOT>/cwd\n' ]]
      wcheck $? "$S, the binary started directly: ws open --cd hands back a cd to the project through WS_OUT ($(printf '%q' "$hb"))"
      ;;
    esac
    if [ "$c" = handback ]; then
      base=${o[dir]%"<ROOT>/cwd$NL"}
      for v in cur old; do
        [ "$base" != "${o[dir]}" ] && [[ $base == *"rc=0$NL" ]] && [ "${o[$v]}" = "$base<ROOT>/home/projects/app dir$NL" ]
        wcheck $? "$S, the ${AGE[$v]} function: ws open --cd -- <project> leaves the shell in the project, exit 0, the binary's own output"
      done
      [ "${e[cur]}" = "${e[dir]}" ]
      wcheck $? "$S, the current function: ws open --cd: stderr the binary's own, no notice"
      [ "${e[old]}" = "$NOTICE"$'\n'"${e[dir]}" ]
      wcheck $? "$S, the old function: ws open --cd: the notice's one line, then the binary's own stderr"
    else
      [ "${k[cur]}" = 0 ] && [ "${o[cur]}" = "${o[dir]}" ] && [ "${e[cur]}" = "${e[dir]}" ]
      wcheck $? "$S, the current function: $c: stdout, stderr and status (rc= line) exactly the binary's started directly, no notice"
      [ "${k[old]}" = 0 ] && [ "${o[old]}" = "${o[dir]}" ] && [ "${e[old]}" = "$NOTICE"$'\n'"${e[dir]}" ]
      wcheck $? "$S, the old function (through the notice): $c: stdout and status the binary's, stderr the notice's one line then the binary's"
    fi
    unset o e k
  done
  # The missing-pointer refusal, each function in a world with no pointer.
  one "$S" cur-nop missing
  [ "$C" = 0 ] && [ "$O" = $'rc=127\n' ] && [ "$E" = "ws: <ROOT>/home/.local/bin/ws is missing or cannot run: mise -C ~ run update puts it back"$'\n' ]
  wcheck $? "$S, the current function with no pointer: 127, one line naming the pointer and the update, no notice ($(printf '%q' "$E"))"
  one "$S" old-nop missing
  [ "$C" = 0 ] && [ "$O" = $'rc=127\n' ] && [ "$E" = "$NOTICE"$'\n'"ws: every command is the ws program's now, and <ROOT>/home/.local/bin/ws is missing: mise -C ~ run update puts it back"$'\n' ]
  wcheck $? "$S, the old function with no pointer: 127, the notice, then the line naming the pointer and the update ($(printf '%q' "$E"))"
  for v in dir cur old cur-nop old-nop; do
    problems=$(world_problems "$W/wr-$S-$v" "${v%-nop}")
    case ${v%-nop} in
    cur) what="ws.py (a tripwire here) never started, no interpreter tripwire started, mise never asked \`which\`" ;;
    old) what="no interpreter started by name (python-cli asked mise \`which python3\`, as it did)" ;;
    *) what="no interpreter tripwire started, mise never asked \`which\`" ;;
    esac
    [ -z "$problems" ]
    wcheck $? "$S, the world of the ${WHO[$v]}: $what, no hand-off variable reached a child${problems:+: ${problems//$'\n'/; }}"
  done
  snapshot "wrappers-$S"
done
WR_LINE="wrappers: $WR_PASS of $WR_ALL checks (${SHELLS[*]}; current, old, direct)"

# --- 9. the deployed rc files, read only (never sourced or run) --------------------------------------
RC_LINE='rc files:' RC_WSPY=0
for S in bash zsh; do
  f=$HOME/.${S}rc
  if [ ! -f "$f" ]; then
    notverified "$f is not there: the deployed $S function is not checked"
    continue
  fi
  hits=$(/usr/bin/grep -nE "$NAMES_WSPY" "$f")
  [ -z "$hits" ] || RC_WSPY=1
  [ -z "$hits" ]
  check $? "$f names no ws.py${hits:+: $hits}"
  defs=$(/usr/bin/grep -cE '^[[:space:]]*(function[[:space:]]+)?ws[[:space:]]*\(\)|^[[:space:]]*alias[[:space:]]+ws=' "$f")
  dep=$(ws_body "$f")
  tpl=$(ws_body "$TREE/dotfiles/${S}rc.tera")
  [ "$defs" = 1 ] && [ -n "$dep" ] && [ "$dep" = "$tpl" ]
  check $? "$f: one ws definition, its body the tree's dotfiles/${S}rc.tera ws function, line for line (the one the suite and the checks above ran)"
  startl=$(printf '%s\n' "$dep" | /usr/bin/grep -F '"$@"' | /usr/bin/head -1)
  startl=${startl#"${startl%%[![:space:]]*}"}
  [[ $startl == *'"$HOME/.local/bin/ws" "$@"' ]] && [ -z "$(printf '%s\n' "$dep" | /usr/bin/grep -E "python-cli|mise which|command -v|$NAMES_WSPY")" ]
  ok=$?
  check $ok "$f: its ws starts the pointer by its absolute path: $startl"
  if [ "$ok" = 0 ]; then RC_LINE+=" $S starts \$HOME/.local/bin/ws;"; else RC_LINE+=" $S: FAILED (see results);"; fi
done
for p in .config/bash/completions.bash:dotfiles/config/bash/completions.bash .config/zsh/completions/_ws:dotfiles/config/zsh/completions/_ws; do
  f=$HOME/${p%%:*} t=$TREE/${p#*:}
  if [ -f "$f" ]; then
    [ "$(sha_of "$f")" = "$(sha_of "$t")" ] && /usr/bin/grep -qF '"$HOME/.local/bin/ws" complete' "$f" && ! /usr/bin/grep -qE "$NAMES_WSPY" "$f"
    check $? "$f: the tree's ${p#*:} byte for byte; it asks \"\$HOME/.local/bin/ws\" complete and names no ws.py"
  else
    notverified "$f is not there"
  fi
done
others=()
for n in .zshenv .profile .bash_profile .zprofile .config/nushell/config.nu .config/powershell/Microsoft.PowerShell_profile.ps1 .config/powershell/profile.ps1; do
  [ -f "$HOME/$n" ] && others+=("$HOME/$n")
done
[ -d "$HOME/.config/zsh" ] && others+=("$HOME/.config/zsh")
hits=''
if [ "${#others[@]}" -gt 0 ]; then
  hits=$(/usr/bin/grep -rnIE "$NAMES_WSPY|^[[:space:]]*(function[[:space:]]+)?ws[[:space:]]*\(\)|^[[:space:]]*alias[[:space:]]+ws=|^[[:space:]]*def[[:space:]]+(--[a-z]+[[:space:]]+)*ws[[:space:]]|^[[:space:]]*function[[:space:]]+ws[[:space:]]*\{" -- "${others[@]}" 2>/dev/null)
fi
[ -z "$hits" ]
ok=$?
[ "$ok" = 0 ] || RC_WSPY=1
check $ok "the other startup files a shell reads here (${others[*]:-none}) name no ws.py and define no other ws${hits:+: ${hits//$'\n'/; }}"
for n in .config/nushell/config.nu .config/powershell/Microsoft.PowerShell_profile.ps1; do
  [ -f "$HOME/$n" ] || note "$HOME/$n is not there (no Linux dotfile deploys it)"
done
if [ "$RC_WSPY" = 0 ]; then RC_LINE+=" no ws.py"; else RC_LINE+=" ws.py NAMED (see results)"; fi

# --- 10. afterwards ------------------------------------------------------------------------------
tree_listing "$TREE" | /usr/bin/sort >"$OUT/tmp/tree-now"
tree_listing "$TREE_NOWS" | /usr/bin/sort >"$OUT/tmp/nows-now"
declare -A EXPORTED=()
while IFS= read -r line; do EXPORTED[${line##*$'\t'}]=${line%$'\t'*}; done <"$OUT/tmp/tree-then"
written=() changed=()
while IFS= read -r line; do
  p=${line##*$'\t'}
  if [ -z "${EXPORTED[$p]+x}" ]; then
    written+=("${p#"$TREE"/}")
  elif [ "${EXPORTED[$p]}" != "${line%$'\t'*}" ]; then
    changed+=("${p#"$TREE"/}")
  fi
  unset 'EXPORTED[$p]'
done <"$OUT/tmp/tree-now"
bytecode=1
for p in "${written[@]}"; do
  case $p in */__pycache__ | */__pycache__/*.pyc) ;; *) bytecode=0 ;; esac
done
[ "${#changed[@]}" = 0 ] && [ "${#EXPORTED[@]}" = 0 ] && [ "$bytecode" = 1 ]
check $? "the suites changed nothing of the export they ran from, and added nothing but bytecode caches${changed:+; changed: ${changed[*]}}"
if [ "${#written[@]}" -gt 0 ]; then
  note "the suite wrote into the tree it ran from, though PYTHONDONTWRITEBYTECODE=1: ${written[*]} (from #262 nothing should: the WindowsWait probe starts python -I -B; see what wrote it)"
fi
[ "$(sha_of "$OUT/tmp/nows-then")" = "$(sha_of "$OUT/tmp/nows-now")" ]
check $? "the export without ws.py is as extracted"
bad=()
for n in "${!TOOLSHA[@]}"; do [ "$(sha_of "$n")" = "${TOOLSHA[$n]}" ] || bad+=("$n"); done
[ "$(sha_of "$BIN")" = "$SHA" ] && [ "$(sha_of "$OLDBIN")" = "$SHA_0118" ] && [ "${#bad[@]}" = 0 ]
check $? "the interpreters and programs used, and the binaries' copies, are unchanged${bad:+: changed: ${bad[*]}}"
left=$(/usr/bin/find /proc -mindepth 2 -maxdepth 2 \( -name cwd -o -name exe \) \( -lname "$W/*" -o -lname "$W" \) -printf '%h\n' 2>/dev/null | /usr/bin/sort -u | /usr/bin/tr '\n' ' ')
[ -z "$left" ]
check $? "no process is left with its working directory or program in the scratch root${left:+ (left: $left)}"

cleanup
errs=$(/usr/bin/grep -c -F -- "$0: line " "$LOG")
[ "$errs" = 0 ]
check $? "the procedure ran without a shell error of its own ($errs in the log)"
production after
PROD_AFTER=$?
if [ "$PROD_BEFORE" = 0 ] && [ "$PROD_AFTER" = 0 ]; then
  [ "$(sha_of "$OUT/prod-before.txt")" = "$(sha_of "$OUT/prod-after.txt")" ]
  ok=$?
  [ "$ok" = 0 ] || { [ -x /usr/bin/diff ] && /usr/bin/diff -- "$OUT/prod-before.txt" "$OUT/prod-after.txt" >"$OUT/prod-diff.txt"; }
  check $ok "production unchanged: state, configuration, the pointer and its file, the rc files, the checkout (HEAD, status, every entry of scripts/ws and tests/ws), the programs used${ok:+}$([ "$ok" = 0 ] || echo "; differences in $OUT/prod-diff.txt")"
  if [ "$ok" = 0 ]; then SUMMARY+=("production: unchanged (state, config, pointer, rc files, checkout)"); else SUMMARY+=("production: CHANGED (see prod-diff.txt)"); fi
else
  notverified "production unchanged: a fingerprint could not be collected whole, so nothing is said"
  SUMMARY+=("production: NOT VERIFIED")
fi
SUMMARY=("$SUITE_LINE; $NU_LINE" "notice-smoke: ${SMOKE_LINE:-not run}" "$WR_LINE" "$CAT_LINE" "${RC_LINE%;}" "${SUMMARY[@]}")
log "finished $(/usr/bin/date -u '+%Y-%m-%dT%H:%M:%SZ')"
finish 0
````

### `accept-28a-windows.ps1` (SHA-256 `1c554a08bce3f6933dd23f36dcb5f116ed48e2acbd475be4d9a9b080067ec3a9`)

````powershell
#Requires -Version 7.4
<#
accept-28a-windows.ps1: the stage 2.8a host acceptance on Windows (PowerShell 7.4 or later; Windows
PowerShell 5.1 only builds ctrl.exe when its source is given), once the merged tree is deployed:
the live checkout's scripts\ws\ws.py is the notice a shell from before stage 9.1 still runs, and
the active copy names ws 0.2.0. Run from a new pwsh started in a directory of your own (not a
system directory, not the checkout):

  pwsh -NoProfile -NonInteractive -File accept-28a-windows.ps1 `
    -Binary "$env:LOCALAPPDATA\workstation\bin\ws.exe" `
    -Sha256 2bb935773e151857ae0d5fb8f521c4e49af728db593e375e1952db4b78a11d74 `
    -Checkout "$env:USERPROFILE\.config\mise" `
    -Python <Windows' mise Python 3.11 or newer, by its absolute path> `
    -CtrlSource <ctrl.cs, SHA-256 a5f0aac8...>   (or: -CtrlExe <a built ctrl.exe> -CtrlExeSha256 <its SHA-256>) `
    -OutDir <a new directory>

  -Binary      the deployed ws.exe (activation's copy): identified by its SHA-256 and copied; it is
               never started, changed or moved
  -Sha256      the released Windows 0.2.0 executable's SHA-256
  -Checkout    the live checkout, READ ONLY: its scripts\ws\ws.py is copied into scratch, `git archive
               HEAD` of it is extracted there, and its profiles' templates are read; git is asked
               nothing that writes (no optional locks)
  -Python      an interpreter itself (not mise, a shim or a script): the notice's interpreter (as a
               stale shell's function runs it), and the harness of the manifest and the catalogue check
  -CtrlSource  the interrupt check's program (docs/superpowers/acceptance/stage2.8a-windows-interrupt.md):
               checked by SHA-256 and built in scratch by Windows PowerShell 5.1's Add-Type
  -CtrlExe     instead, that program already built (its SHA-256 given and checked)
  -OutDir      a new directory (its parent must exist; not inside the checkout, the state or the
               configuration): everything is written there, the scratch root too

What it shows, with a scratch copy of the deployed binary (identified by SHA-256) and a scratch copy
of the deployed notice (compared with the checkout's file and with HEAD's):
 1. the binary: SHA-256 and `--version`, in a scratch world;
 2. the notice in front of the binary (the checks of the stage 2.8a Windows exercise, shim-win.ps1,
    with the WS_SELF message now ending "or open a new shell"): the notice's one line and the
    binary's own answer, an odd argument (spaces, quotes, non-ASCII, a trailing backslash) and an
    empty one passed whole, the exit status passed on, the hand-back (WS_OUT) the same as started
    directly; the refusals: no pointer 127, WS_SELF 127, hand-off count 8 70, count 7 answered
    without a notice;
 3. the interrupt (ctrl-check.ps1's four cases, stage2.8a-windows-interrupt.md): Ctrl-C and
    Ctrl-Break, through the notice and to the binary started directly, each in a console of the
    check's own with no window;
 4. the catalogue: `ws actions --json` and `ws help` on the export with and without ws.py, the same,
    and the actions exactly the catalogue's entries that apply here;
 5. read only: the deployed PowerShell profiles and config.nu name no ws.py, and their ws starts
    %LOCALAPPDATA%\workstation\bin\ws.exe (each function the tree's template's, line for line);
    what the checkout keeps under scripts\ws that the tree does not have.
Production is recorded read-only before and after: a preflight (no program of the workstation's is
started for it) and a per-entry manifest of the state directory (manifest.py, by the fingerprint's
own non-following rules). EVERY difference between the two manifests is reported, with its
transitions and entries, and fails the check: nothing is set aside (the owner's two exceptions were
for one earlier run only).

Isolation: every program is started with an environment built from an allow-list (the system's own
SystemRoot, windir, SystemDrive, OS, PROCESSOR_ARCHITECTURE, NUMBER_OF_PROCESSORS, PATHEXT, ComSpec,
and the world's values; every other variable of this session removed, Start-Process -Environment),
its input an empty file, its output in files, and waited for through its handle with a bound; one
still running at its bound is ended through that handle. The interrupt cases run under the driver,
in a console of their own, and every process of a chain is in a job object the driver made. Nothing
is ended by name, pattern or number. Nothing is typed into any console. Cleanup removes only what
was recorded, each entry only while it is as recorded. Only a short summary is printed.
#>
[CmdletBinding()]
param(
    [Parameter(Mandatory)] [string] $Binary,
    [Parameter(Mandatory)] [string] $Sha256,
    [Parameter(Mandatory)] [string] $Checkout,
    [Parameter(Mandatory)] [string] $Python,
    [string] $CtrlSource = '',
    [string] $CtrlExe = '',
    [string] $CtrlExeSha256 = '',
    [Parameter(Mandatory)] [string] $OutDir
)
Set-StrictMode -Version 3.0
$ErrorActionPreference = 'Stop'

$ExpectedVersion = 'ws 0.2.0 (d9348ab14453)'
$WinSha0200 = '2bb935773e151857ae0d5fb8f521c4e49af728db593e375e1952db4b78a11d74'
$CtrlSourceSha = 'a5f0aac8ed7ca17c505097fb629fb69a584d801fe9b550a099e74540fc22cc1e'
$ManifestSha = '9889ec9441cdd68b6f260e80d6723f5cb2177f6fc8ed484f57df088d09653d55'
$Notice = "ws: this shell's ws is from before an update: open a new shell to get the current one"
$Update = 'mise -C ~ run update-windows'
$DeadlineSeconds = 60
$KeepSystem = @('SystemRoot', 'windir', 'SystemDrive', 'OS', 'PROCESSOR_ARCHITECTURE', 'NUMBER_OF_PROCESSORS', 'PATHEXT', 'ComSpec')
$Utf8 = [Text.UTF8Encoding]::new($false)
$NamesWsPy = '(^|[^A-Za-z0-9_.-])ws\.py([^A-Za-z0-9_]|$)'

function Stop-Early([string]$why) { Write-Output "STOP: $why"; exit 2 }

# --- arguments ---------------------------------------------------------------------------------
if (-not $IsWindows) { Stop-Early 'this is the Windows procedure (accept-28a-linux.sh is the Linux one)' }
if ($PSVersionTable.PSVersion -lt [version]'7.4') { Stop-Early 'this needs PowerShell 7.4 or later (Start-Process -Environment)' }
if ($Sha256 -cnotmatch '^[0-9a-f]{64}$') { Stop-Early '-Sha256 must be 64 lowercase hexadecimal digits' }
if ($Sha256 -ne $WinSha0200) { Stop-Early "-Sha256 is not the released Windows ws 0.2.0's ($WinSha0200): this procedure is for that release" }
foreach ($p in @($Binary, $Checkout, $Python, $OutDir) + @(@($CtrlSource, $CtrlExe) | Where-Object { $_ })) {
    if (-not [IO.Path]::IsPathFullyQualified($p)) { Stop-Early "not an absolute path: $p" }
}
if ([bool]$CtrlSource -eq [bool]$CtrlExe) { Stop-Early 'give exactly one of -CtrlSource (ctrl.cs) and -CtrlExe (with -CtrlExeSha256)' }
if ($CtrlExe -and $CtrlExeSha256 -cnotmatch '^[0-9a-f]{64}$') { Stop-Early '-CtrlExe needs -CtrlExeSha256 (64 lowercase hexadecimal digits)' }
foreach ($f in 'scripts\ws\ws.py', 'scripts\ws\actions.toml', 'tests\ws\test_shim.py') {
    if (-not (Test-Path -LiteralPath (Join-Path $Checkout $f) -PathType Leaf)) { Stop-Early "-Checkout has no $f`: it is not a stage 2.8a tree" }
}
if (Test-Path -LiteralPath (Join-Path $Checkout 'scripts\ws\wslib\cli.py')) { Stop-Early '-Checkout still has scripts\ws\wslib\cli.py: it is not a stage 2.8a tree' }
function Test-Program([string]$path) {   # a program itself (PE), never mise, a shim or a script
    if ($path -match '\\shims\\' -or (Split-Path -Leaf $path) -match '^mise') { return $false }
    $i = Get-Item -LiteralPath $path -Force -ErrorAction SilentlyContinue
    if (-not $i -or $i.PSIsContainer -or ($i.Attributes -band [IO.FileAttributes]::ReparsePoint)) { return $false }
    $s = [IO.File]::Open($path, 'Open', 'Read', 'ReadWrite')
    try { $b = [byte[]]::new(2); $null = $s.Read($b, 0, 2) } finally { $s.Dispose() }
    return ($b[0] -eq 0x4d -and $b[1] -eq 0x5a)
}
if (-not (Test-Program $Python)) { Stop-Early "-Python must be an interpreter itself (a program, not mise, a shim or a script): $Python" }
if ($CtrlExe -and -not (Test-Program $CtrlExe)) { Stop-Early "-CtrlExe must be a program: $CtrlExe" }
if ($CtrlSource -and -not (Test-Path -LiteralPath $CtrlSource -PathType Leaf)) { Stop-Early "-CtrlSource is not a file: $CtrlSource" }
$ProdState = if ($env:WS_STATE_DIR) { [IO.Path]::GetFullPath($env:WS_STATE_DIR) } else { Join-Path $env:LOCALAPPDATA 'workstation' }
$ProdCfg = if ($env:WS_CONFIG_DIR) { [IO.Path]::GetFullPath($env:WS_CONFIG_DIR) } else { Join-Path $env:USERPROFILE '.config\workstation' }
$OutDir = [IO.Path]::GetFullPath($OutDir).TrimEnd('\')
foreach ($inside in $Checkout, $ProdState, $ProdCfg) {
    $r = [IO.Path]::GetFullPath($inside).TrimEnd('\') + '\'
    if (($OutDir + '\').StartsWith($r, [StringComparison]::OrdinalIgnoreCase)) { Stop-Early "-OutDir must not be inside $inside" }
}
if (Test-Path -LiteralPath $OutDir) { Stop-Early "-OutDir must not exist yet: $OutDir" }
if (-not (Test-Path -LiteralPath (Split-Path -Parent $OutDir) -PathType Container)) { Stop-Early "-OutDir's parent must exist: $OutDir" }
try { $null = New-Item -ItemType Directory -Path $OutDir; $null = New-Item -ItemType Directory -Path "$OutDir\tmp", "$OutDir\cases" }
catch { Stop-Early "could not make $OutDir ($_)" }
$LogFile = "$OutDir\log.txt"; $ResFile = "$OutDir\results.txt"; $EmptyInput = "$OutDir\tmp\empty.txt"
[IO.File]::WriteAllText($ResFile, '', $Utf8)
[IO.File]::WriteAllText($EmptyInput, '', $Utf8)

$script:NPass = 0; $script:NFail = 0; $script:NNv = 0
$script:W = $null; $script:Copy = $null; $script:Tree = $null; $script:TreeNoWs = $null
$script:Summary = [Collections.Generic.List[string]]::new(); $script:SummaryBin = 'binary not identified'
$script:Rec = @{}                       # path -> its entry when last recorded (see Update-Record)
$script:GitExe = $null; $script:GitEnv = $null; $script:PyReal = $null; $script:PySha = $null; $script:ProdTried = $false

function Write-Log([string]$s) { [IO.File]::AppendAllText($LogFile, $s + "`n", $Utf8) }
function Write-Both([string]$s) { Write-Log $s; [IO.File]::AppendAllText($ResFile, $s + "`n", $Utf8) }
function Add-Check([bool]$ok, [string]$what) {
    if ($ok) { $script:NPass++; Write-Both "PASS: $what" } else { $script:NFail++; Write-Both "FAIL: $what" }
}
function Add-NotVerified([string]$what) { $script:NNv++; Write-Both "NOT VERIFIED: $what" }
function Add-Note([string]$what) { Write-Both "NOTE: $what" }
function Show([string]$s) { $s.Replace("`r", '\r').Replace("`n", '\n').Replace("`t", '\t') }
function N([string]$t) { $t.Replace("`r`n", "`n") }   # line ends compared as LF (Python's text-mode stderr writes CR LF)
function Complete-Run([int]$code) {
    $verdict = if ($NFail -gt 0) { 'FAIL' } elseif ($NNv -gt 0 -or $NPass -eq 0) { 'INCOMPLETE' } else { 'PASS' }
    Write-Both "VERDICT: $verdict ($NPass passed, $NFail failed, $NNv not verified)"
    Write-Output "s28a accept-windows: $SummaryBin"
    foreach ($l in $Summary) { Write-Output $l }
    Write-Output "verdict: $verdict ($NPass passed, $NFail failed, $NNv not verified)"
    Write-Output "output: $OutDir"
    exit $code
}

# --- listings -------------------------------------------------------------------------------------
function Get-Sha([string]$path) {   # the SHA-256 of a plain file's bytes (an empty one is never opened)
    if ((Get-Item -LiteralPath $path -Force).Length -eq 0) { return 'e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855' }
    $s = [IO.File]::Open($path, 'Open', 'Read', 'ReadWrite, Delete')
    try { $h = [Security.Cryptography.SHA256]::Create(); try { ([BitConverter]::ToString($h.ComputeHash($s))).Replace('-', '').ToLowerInvariant() } finally { $h.Dispose() } }
    finally { $s.Dispose() }
}
# Every entry at and under $root, never following a reparse point (recorded as 'l' with its target,
# never entered or read). Each: Kind, Id (creation time, and a file's size), Content (a file's
# SHA-256, a link's target, else -), Path. Throws when anything cannot be listed or read.
function Get-Entries([string]$root) {
    $out = [Collections.Generic.List[object]]::new()
    $todo = [Collections.Generic.Stack[IO.FileSystemInfo]]::new()
    $todo.Push((Get-Item -LiteralPath $root -Force))
    while ($todo.Count -gt 0) {
        $i = $todo.Pop()
        $attr = $i.Attributes
        if ($attr -band [IO.FileAttributes]::ReparsePoint) {
            $t = $i.LinkTarget; if (-not $t) { $t = '(a reparse point that is not a link)' }
            $out.Add([pscustomobject]@{ Kind = 'l'; Id = "$($i.CreationTimeUtc.Ticks)"; Content = $t; Path = $i.FullName })
        } elseif ($attr -band [IO.FileAttributes]::Directory) {
            $out.Add([pscustomobject]@{ Kind = 'd'; Id = "$($i.CreationTimeUtc.Ticks)"; Content = '-'; Path = $i.FullName })
            foreach ($c in ([IO.DirectoryInfo]$i).EnumerateFileSystemInfos()) { $todo.Push($c) }
        } else {
            $out.Add([pscustomobject]@{ Kind = 'f'; Id = "$($i.CreationTimeUtc.Ticks):$($i.Length)"; Content = (Get-Sha $i.FullName); Path = $i.FullName })
        }
    }
    return $out
}
function Format-Entry($e) { "$($e.Kind)`t$($e.Id)`t$($e.Content)`t$($e.Path)" }
function Get-Fingerprint([string]$dir) {   # names, kinds, sizes, contents; "absent" when nothing is there
    if (-not (Test-Path -LiteralPath $dir)) { return "absent: $dir" }
    $lines = foreach ($e in (Get-Entries $dir)) {
        $rel = if ($e.Path.Length -gt $dir.Length) { $e.Path.Substring($dir.Length).TrimStart('\') } else { '.' }
        $size = if ($e.Kind -eq 'f') { $e.Id.Split(':')[1] } else { '-' }
        "$($e.Kind) $size $($e.Content) $rel"
    }
    return (@($lines) | Sort-Object -CaseSensitive) -join "`n"
}
# Record (again) every entry now under the scratch root as this procedure's: the cleanup removes an
# entry only while it is as last recorded here.
function Update-Record([string]$step) {
    $now = @{}
    foreach ($e in (Get-Entries $W)) {
        $l = Format-Entry $e
        $now[$e.Path] = $true
        if (-not $script:Rec.ContainsKey($e.Path) -or $script:Rec[$e.Path] -ne $l) {
            $script:Rec[$e.Path] = $l
            [IO.File]::AppendAllText("$OutDir\made.tsv", "$step`t$l`n", $Utf8)
        }
    }
    foreach ($p in @($script:Rec.Keys)) { if (-not $now.ContainsKey($p)) { $script:Rec.Remove($p) } }
}

# --- processes: started with Start-Process -PassThru, waited for through their handles -----------
function Join-Argv([string[]]$words) {   # one command line, each word as CommandLineToArgvW reads it back
    $parts = foreach ($a in $words) {
        if ($a.Length -gt 0 -and $a.IndexOfAny([char[]]@(' ', "`t", '"')) -lt 0) { $a; continue }
        $q = [Text.StringBuilder]::new('"'); $slashes = 0
        foreach ($c in $a.ToCharArray()) {
            if ($c -eq '\') { $slashes++; continue }
            if ($c -eq '"') { $null = $q.Append('\', $slashes * 2 + 1).Append('"'); $slashes = 0; continue }
            $null = $q.Append('\', $slashes).Append($c); $slashes = 0
        }
        $null = $q.Append('\', $slashes * 2).Append('"'); $q.ToString()
    }
    return (@($parts) -join ' ')
}
# Start $file with $words in $cwd, input the empty file, output in $dir (stdout, stderr), the
# environment exactly $envTable over nothing (every variable of this session removed unless the
# table sets it); wait at most $seconds through the handle, then end it through the same handle.
# Returns the exit status, or 'timeout'.
function Invoke-Bounded([string]$file, [string[]]$words, [string]$cwd, [hashtable]$envTable, [string]$dir, [int]$seconds = $DeadlineSeconds) {
    $null = New-Item -ItemType Directory -Path $dir -Force
    $environment = @{}
    foreach ($n in [Environment]::GetEnvironmentVariables().Keys) { $environment[[string]$n] = $null }
    foreach ($k in $envTable.Keys) { $environment[$k] = $envTable[$k] }
    [IO.File]::WriteAllText("$dir\argv", ((@($file) + @($words)) -join "`n") + "`n", $Utf8)
    # (The world's values are recorded; a variable of this session that a table keeps, as git's and
    # the build's do, by its name alone: its value is never written down.)
    $shown = @($envTable.Keys | Sort-Object | ForEach-Object {
            if ($_ -in $KeepSystem -or $_ -match '^(Path|HOME|USERPROFILE|LOCALAPPDATA|APPDATA|TEMP|TMP|WS_[A-Z_]+|PYTHON[A-Z]*|S28A_[A-Z_]+)$') { "$_=$($envTable[$_])" } else { "$_=<this session's, not recorded>" } })
    [IO.File]::WriteAllText("$dir\env", ($shown -join "`n") + "`n", $Utf8)
    $how = @{ FilePath = $file; WorkingDirectory = $cwd; NoNewWindow = $true; PassThru = $true; Environment = $environment
        RedirectStandardInput = $EmptyInput; RedirectStandardOutput = "$dir\stdout"; RedirectStandardError = "$dir\stderr" }
    if (@($words).Count -gt 0) { $how.ArgumentList = (Join-Argv $words) }
    $p = Start-Process @how
    $null = $p.Handle   # held from here on: its status is read through it, and its number is not given to another meanwhile
    if (-not $p.WaitForExit($seconds * 1000)) {
        try { $p.Kill() } catch { Write-Log "could not end $file through its handle: $_" }
        $null = $p.WaitForExit(10000)
        [IO.File]::WriteAllText("$dir\code", "timeout`n", $Utf8)
        return 'timeout'
    }
    $p.WaitForExit()
    [IO.File]::WriteAllText("$dir\code", "$($p.ExitCode)`n", $Utf8)
    return $p.ExitCode
}
function Read-Text([string]$path) { if (Test-Path -LiteralPath $path -PathType Leaf) { [IO.File]::ReadAllText($path, $Utf8) } else { '' } }
function New-SystemEnv { $h = @{}; foreach ($n in $KeepSystem) { $v = [Environment]::GetEnvironmentVariable($n); if ($v) { $h[$n] = $v } }; return $h }
# git, read only: this session's environment but any GIT_* setting, no optional locks, no fsmonitor.
function Invoke-Git([string]$name, [string[]]$words) {
    $dir = "$OutDir\tmp\git-$name"
    $code = Invoke-Bounded $GitExe (@('--no-optional-locks', '-c', 'core.fsmonitor=false', '-c', 'core.untrackedCache=false', '-C', $Checkout) + $words) $OutDir $GitEnv $dir 300
    return [pscustomobject]@{ Code = "$code"; Out = (Read-Text "$dir\stdout"); Err = (Read-Text "$dir\stderr") }
}

# --- the fixed Python texts (the harness: manifest, comparison, catalogue count) -------------------
$ManifestPy = @'
"""Read-only per-entry manifest of a directory, for the stage 2.6d Windows re-run's diagnostics.

Usage: python -I manifest.py DIR OUT

Walks DIR by the acceptance list's own fingerprint rules (its helper's `tree`): os.lstat only; an
entry is a link when lstat says so or it carries the reparse-point attribute, and a link is
recorded (its target by os.readlink), never followed; directories are walked in sorted order; a
file's content is hashed through a descriptor opened read-only and no-follow, checked to be the
same file, and an empty file is never opened. It writes nothing but OUT (refused if it exists),
one JSON object a line: path (relative, "" for DIR), type, mode, attributes, size, sha256 (files),
target (links), and, for diagnosis only, the file identity (dev, ino, nlink), the reparse tag and
the modification and creation times. It then prints the digest the list's `fp` would print for
the same entries (sha256 of the repr of the same row tuples), so the two can be compared.
"""
import hashlib
import json
import os
import stat
import sys

REPARSE = 0x400  # FILE_ATTRIBUTE_REPARSE_POINT
EMPTY = hashlib.sha256(b"").hexdigest()


def kind(st):
    if stat.S_ISLNK(st.st_mode) or getattr(st, "st_file_attributes", 0) & REPARSE:
        return "link"
    if stat.S_ISDIR(st.st_mode):
        return "dir"
    if stat.S_ISREG(st.st_mode):
        return "file"
    return "other"


def sha256_of(path, st):
    if stat.S_ISREG(st.st_mode) and st.st_size == 0:
        return EMPTY
    flags = os.O_RDONLY | getattr(os, "O_NOFOLLOW", 0) | getattr(os, "O_BINARY", 0)
    fd = os.open(path, flags)
    try:
        now = os.fstat(fd)
        if (now.st_dev, now.st_ino) != (st.st_dev, st.st_ino):
            raise OSError(f"{path} changed while it was read")
        h = hashlib.sha256()
        while block := os.read(fd, 1 << 20):
            h.update(block)
        return h.hexdigest()
    finally:
        os.close(fd)


def main(argv):
    store, out = argv[1], argv[2]
    if not os.path.isabs(store):
        print("refused: not an absolute path")
        return 2
    if os.path.lexists(out):
        print(f"refused: {out} exists")
        return 2
    rows, entries, errors = [], [], []

    def walk(rel):
        full = os.path.join(store, rel) if rel else store
        st = os.lstat(full)
        k = kind(st)
        attrs = getattr(st, "st_file_attributes", 0)
        entry = {"path": rel, "type": k, "mode": oct(stat.S_IMODE(st.st_mode)), "attributes": attrs,
                 "size": st.st_size, "dev": st.st_dev, "ino": st.st_ino, "nlink": st.st_nlink,
                 "reparse_tag": getattr(st, "st_reparse_tag", 0), "mtime_ns": st.st_mtime_ns,
                 "birthtime_ns": getattr(st, "st_birthtime_ns", None)}
        if k == "dir":
            rows.append(("dir", rel, oct(stat.S_IMODE(st.st_mode)), attrs))
            entries.append(entry)
            for name in sorted(os.listdir(full)):
                walk(os.path.join(rel, name))
        elif k == "file":
            try:
                digest = sha256_of(full, st)
            except OSError as error:
                digest = f"NOT READ: {error.strerror or error}"
                errors.append(rel)
            rows.append(("file", rel, oct(stat.S_IMODE(st.st_mode)), attrs, digest))
            entry["sha256"] = digest
            entries.append(entry)
        elif k == "link":
            try:
                target = os.readlink(full)
            except OSError:
                target = "(a reparse point whose target is not given)"
            rows.append(("link", rel, target, attrs))
            entry["target"] = target
            entries.append(entry)
        else:
            rows.append(("other", rel, oct(st.st_mode)))
            entries.append(entry)

    walk("")
    with open(out, "x", encoding="utf-8", newline="\n") as f:
        for e in entries:
            f.write(json.dumps(e, sort_keys=True) + "\n")
    n = {k: sum(1 for row in rows if row[0] == k) for k in ("file", "dir", "link", "other")}
    digest = hashlib.sha256(repr(rows).encode("utf-8", "surrogateescape")).hexdigest()[:24]
    print(f"{digest} ({n['file']} files, {n['dir']} directories, {n['link']} links or reparse points "
          f"recorded and not followed, {n['other']} other) in {store}")
    print(f"manifest: {len(entries)} entries written to {out}; files not read: {len(errors)}")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
'@

$MdiffPy = @'
"""The stage 2.8a acceptance's comparison of two manifests written by manifest.py (a harness).
Every difference is reported and none is set aside: the entries only in one, and for each entry
in both every property that differs, the times and the file identity included. Differences are
grouped as transitions (a property and its values before and after; for a content hash, a time
or an identity, the property alone), each counted, with up to five of its entries here and every
one in OUT. Usage: python -I -B mdiff.py BEFORE AFTER OUT
Exit 0 only when the two are the same in every entry and every property; 1 otherwise."""
import collections
import json
import sys

VALUED = ("type", "mode", "attributes", "reparse_tag", "nlink", "size")


def load(path):
    out = {}
    with open(path, encoding="utf-8") as f:
        for line in f:
            e = json.loads(line)
            out[e["path"]] = e
    return out


def value(key, v):
    return hex(v) if key in ("attributes", "reparse_tag") and isinstance(v, int) else repr(v)


def main(argv):
    a, b, out = load(argv[1]), load(argv[2]), argv[3]
    only_a = sorted(set(a) - set(b))
    only_b = sorted(set(b) - set(a))
    groups = collections.defaultdict(list)
    lines = []
    changed = 0
    for p in sorted(set(a) & set(b)):
        diffs = [k for k in sorted(set(a[p]) | set(b[p])) if a[p].get(k) != b[p].get(k)]
        if not diffs:
            continue
        changed += 1
        for k in diffs:
            if k in VALUED:
                groups["%s %s -> %s" % (k, value(k, a[p].get(k)), value(k, b[p].get(k)))].append(p)
            else:
                groups["%s changed" % k].append(p)
        lines.append("%r (%s): %s" % (p, a[p].get("type"), "; ".join(
            "%s: %s -> %s" % (k, value(k, a[p].get(k)), value(k, b[p].get(k))) for k in diffs)))
    summary = ["entries: before %d, after %d; only before %d, only after %d; in both and different %d"
               % (len(a), len(b), len(only_a), len(only_b), changed)]
    for name, items in (("only before", only_a), ("only after", only_b)):
        if items:
            summary.append("%s: %d (%s)" % (name, len(items), ", ".join(repr(p) for p in items[:5])))
    for g, items in sorted(groups.items(), key=lambda kv: (-len(kv[1]), kv[0])):
        summary.append("transition %s: %d entries (%s%s)" % (g, len(items), ", ".join(repr(p) for p in items[:5]),
                                                            ", ..." if len(items) > 5 else ""))
    with open(out, "x", encoding="utf-8", newline="\n") as f:
        f.write("\n".join(summary) + "\n")
        for p in only_a:
            f.write("only before: %r (%s)\n" % (p, a[p].get("type")))
        for p in only_b:
            f.write("only after: %r (%s)\n" % (p, b[p].get("type")))
        for line in lines:
            f.write("different: %s\n" % line)
    print("\n".join(summary[:40]))
    return 0 if not (only_a or only_b or changed) else 1


if __name__ == "__main__":
    sys.exit(main(sys.argv))
'@

$CountPy = @'
"""The stage 2.8a acceptance's catalogue check (a harness, never ws): which entries
`ws actions --json` should list here, read from actions.toml: each [[action]] whose `os` (default
both) has OS, whose `shells` (default all) have SHELL, and whose `requires` are all programs in
PATH's directories (with PATHEXT's endings on Windows). Compared, in order, with what the binary
listed. Usage: python -I -B count.py ACTIONS_TOML LISTED_JSON PATH SHELL OS
Prints: the counts, the ids missing, the ids extra, the sources; exit 0 when the ids are the same
in the same order and every entry's source is scripts/ws/actions.toml."""
import json
import os
import sys
import tomllib

toml_file, listed_file, path, shell, osname = sys.argv[1:6]
with open(toml_file, "rb") as f:
    catalogue = tomllib.load(f)
with open(listed_file, encoding="utf-8") as f:
    listed = json.load(f)
endings = [""]
if osname == "windows":
    endings += [e.lower() for e in os.environ.get("PATHEXT", "").split(";") if e]


def found(program):
    for d in path.split(os.pathsep):
        for e in endings:
            p = os.path.join(d, program + e)
            if d and os.path.isfile(p) and os.access(p, os.X_OK):
                return True
    return False


def applies(a):
    if "os" in a and osname not in a["os"]:
        return False
    if "shells" in a and shell not in a["shells"]:
        return False
    return all(found(r) for r in a.get("requires", []))


actions = catalogue.get("action", [])
want = [a["id"] for a in actions if applies(a)]
got = [e.get("id") for e in listed]
sources = sorted({str(e.get("source")) for e in listed})
print("catalogue entries %d, applying here %d, listed %d" % (len(actions), len(want), len(got)))
print("missing: %s" % [i for i in want if i not in got])
print("extra: %s" % [i for i in got if i not in want])
print("sources: %s" % sources)
sys.exit(0 if got == want and sources == ["scripts/ws/actions.toml"] else 1)
'@

# --- production, read only ------------------------------------------------------------------------
function Get-Preflight {
    Set-StrictMode -Off   # a read-only report: a property some objects lack (a task's COM action) is left empty, not an error
    $U = [regex]::Escape($env:USERPROFILE)
    $short = { param($s) if ($null -eq $s) { '<null>' } else { "$s" -replace $U, '~' } }
    $o = [Collections.Generic.List[string]]::new()
    $o.Add("== state directory")
    foreach ($scope in 'Process', 'User', 'Machine') { $o.Add("WS_STATE_DIR ($scope): $(& $short ([Environment]::GetEnvironmentVariable('WS_STATE_DIR', $scope)))") }
    $usf = (Get-ItemProperty 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer\User Shell Folders' -ErrorAction SilentlyContinue)
    $usfLocal = if ($usf -and ($usf.PSObject.Properties.Name -contains 'Local AppData')) { $usf.'Local AppData' } else { $null }
    $o.Add("LOCALAPPDATA: $(& $short $env:LOCALAPPDATA); its registry value (User Shell Folders): $(& $short $usfLocal)")
    $o.Add("configured: $(& $short $ProdState)")
    $p = [IO.Path]::GetFullPath($ProdState); $parts = @()
    while ($p) { $parts = , $p + $parts; $parent = [IO.Path]::GetDirectoryName($p); if (-not $parent -or $parent -eq $p) { break }; $p = $parent }
    foreach ($c in $parts) {
        $i = Get-Item -LiteralPath $c -Force -ErrorAction SilentlyContinue
        if ($null -eq $i) { $o.Add("  $(& $short $c): MISSING"); continue }
        $o.Add("  $(& $short $c): $($i.Attributes) linktype=$($i.LinkType) target=$(& $short (@($i.Target) -join ','))")
    }
    $o.Add("entries in the state directory: $((Get-ChildItem -LiteralPath $ProdState -Force -ErrorAction SilentlyContinue | ForEach-Object Name) -join ' ')")
    $o.Add("workspaces.lock present: $(Test-Path -LiteralPath (Join-Path $ProdState 'workspaces.lock'))")
    $o.Add("== configuration directory $(& $short $ProdCfg)")
    try { $o.Add((Get-Fingerprint $ProdCfg)) } catch { $o.Add("NOT COLLECTED: $_") }
    $o.Add('== in flight (ws.exe, fzf.exe, any command line naming ws.py; this process left out)')
    foreach ($pr in @(Get-CimInstance Win32_Process | Where-Object { $_.ProcessId -ne $PID -and ($_.Name -in @('ws.exe', 'fzf.exe') -or ($_.CommandLine -and $_.CommandLine -match 'ws\.py')) })) {
        $o.Add("  pid=$($pr.ProcessId) parent=$($pr.ParentProcessId) started=$($pr.CreationDate) name=$($pr.Name) cmd=$(& $short $pr.CommandLine)")
    }
    $o.Add('== binaries (read, never started)')
    $o.Add("active ($(& $short $Binary)): $(try { Get-Sha $Binary } catch { "NOT READ: $_" }) created=$((Get-Item -LiteralPath $Binary -Force).CreationTimeUtc.Ticks)")
    foreach ($d in @(Get-ChildItem -LiteralPath "$env:LOCALAPPDATA\mise\installs" -Directory -Filter 'github-*-workstation' -ErrorAction SilentlyContinue)) {
        foreach ($v in @(Get-ChildItem -LiteralPath $d.FullName -Directory | Where-Object { -not ($_.Attributes -band [IO.FileAttributes]::ReparsePoint) })) {
            $exe = Get-ChildItem -LiteralPath $v.FullName -Recurse -Filter 'ws.exe' -ErrorAction SilentlyContinue | Select-Object -First 1
            $o.Add("installed: $($v.Name) $(if ($exe) { (Get-Sha $exe.FullName).Substring(0, 16) })")
        }
    }
    $o.Add('== checkout')
    $head = Invoke-Git 'head' @('rev-parse', 'HEAD')
    $o.Add("head: $($head.Out.Trim()) (git $($head.Code))")
    $st = Invoke-Git 'status' @('status', '--porcelain=v1', '--untracked-files=all')
    $o.Add("status (git $($st.Code)):")
    foreach ($l in (N $st.Out).TrimEnd("`n").Split("`n")) { if ($l) { $o.Add("  $l") } }
    $pin = Select-String -LiteralPath (Join-Path $Checkout 'config.toml') -Pattern 'workstation" = \{ version = "([0-9.]+)"' -ErrorAction SilentlyContinue
    $o.Add("pin in tree: $(if ($pin) { $pin.Matches[0].Groups[1].Value } else { '(none found)' })")
    $local = Join-Path $Checkout 'config.local.toml'
    $o.Add("config.local.toml: $(if (Test-Path -LiteralPath $local) { (Get-Sha $local).Substring(0, 12) } else { 'absent' })")
    foreach ($sub in 'scripts\ws', 'tests\ws') {
        $o.Add("-- $sub, every entry (ignored ones too)")
        try { $o.Add((Get-Fingerprint (Join-Path $Checkout $sub))) } catch { $o.Add("NOT COLLECTED: $_") }
    }
    $o.Add("backup sets: $(@(Get-ChildItem (Join-Path $ProdState 'dotfiles\backups') -Directory -ErrorAction SilentlyContinue).Count)")
    $o.Add('== automation (scheduled tasks naming mise, ws, update, bootstrap or workstation)')
    foreach ($t in @(Get-ScheduledTask -ErrorAction SilentlyContinue | Where-Object {
                $a = ($_.Actions | ForEach-Object { "$($_.Execute) $($_.Arguments)" }) -join ' '
                $a -match 'mise|\bws(\.exe)?\b|update|bootstrap|workstation' })) {
        $o.Add("  task $($t.TaskPath)$($t.TaskName) state=$($t.State): $(& $short (($t.Actions | ForEach-Object { "$($_.Execute) $($_.Arguments)" }) -join ' ; '))")
    }
    $o.Add('== the registry, notes, run and bench records')
    $reg = Join-Path $ProdState 'workspaces.json'
    $o.Add("registry: $(if (Test-Path -LiteralPath $reg) { (Get-Sha $reg) + ' ' + (Get-Item -LiteralPath $reg).Length + ' bytes ' + (Get-Item -LiteralPath $reg).LastWriteTimeUtc.ToString('o') } else { 'none' })")
    foreach ($n in 'notes', 'runs', 'bench') {
        $full = Join-Path $ProdState $n
        $o.Add("${n}: $(if (Test-Path -LiteralPath $full) { @(Get-ChildItem -LiteralPath $full -Recurse -Force -File).Count } else { 'none' })")
    }
    $o.Add('== profiles and config.nu (read, never run)')
    foreach ($f in (Get-ProfilePaths)) { $o.Add("$(& $short $f): $(if (Test-Path -LiteralPath $f -PathType Leaf) { Get-Sha $f } else { 'absent' })") }
    $o.Add('== preserved')
    $o.Add("incident evidence dir: $(Test-Path -LiteralPath "$env:USERPROFILE\ws-incident-evidence-20261209")")
    $o.Add("ws-palette-* dirs in TEMP: $((Get-ChildItem $env:TEMP -Directory -Filter 'ws-palette-*' -ErrorAction SilentlyContinue | ForEach-Object Name) -join ',')")
    $o.Add('== the interpreter used')
    $o.Add("$(& $short $Python): $(Get-Sha $Python)")
    return ($o -join "`n") + "`n"
}
function Get-ProfilePaths {
    $docs = [Environment]::GetFolderPath('MyDocuments')
    $list = [Collections.Generic.List[string]]::new()
    foreach ($d in @($docs, (Join-Path $env:USERPROFILE 'Documents')) | Select-Object -Unique) {
        foreach ($f in 'PowerShell\Microsoft.PowerShell_profile.ps1', 'WindowsPowerShell\Microsoft.PowerShell_profile.ps1') {
            $p = Join-Path $d $f
            if (-not $list.Contains($p)) { $list.Add($p) }
        }
    }
    $list.Add((Join-Path $env:APPDATA 'nushell\config.nu'))
    return $list
}
function Save-Production([string]$when) {   # the preflight text and the manifest; true when both were collected
    $ok = $true
    try { [IO.File]::WriteAllText("$OutDir\preflight-$when.txt", (Get-Preflight), $Utf8) }
    catch { $ok = $false; [IO.File]::WriteAllText("$OutDir\preflight-$when.txt", "NOT COLLECTED: $_`n", $Utf8) }
    $code = Invoke-Bounded $PyReal @('-I', '-B', "$OutDir\tmp\manifest.py", $ProdState, "$OutDir\manifest-$when.jsonl") "$OutDir\tmp" (New-PyEnv) "$OutDir\tmp\manifest-$when" 1800
    Write-Log "manifest $when`: exit $code; $((Read-Text "$OutDir\tmp\manifest-$when\stdout").Trim())"
    if ("$code" -ne '0' -or -not (Test-Path -LiteralPath "$OutDir\manifest-$when.jsonl")) { $ok = $false }
    elseif ((Read-Text "$OutDir\tmp\manifest-$when\stdout") -notmatch 'files not read: 0') { $ok = $false; Write-Log "manifest $when`: some files were not read" }
    return $ok
}
function New-PyEnv { $h = New-SystemEnv; $h.TEMP = "$OutDir\tmp"; $h.TMP = "$OutDir\tmp"; $h.PYTHONUTF8 = '1'; return $h }

# --- the scratch worlds -----------------------------------------------------------------------------
function Write-Text([string]$path, [string]$text) { [IO.File]::WriteAllText($path, $text, $Utf8) }
function New-Dirs([string]$root, [string[]]$names) { foreach ($d in $names) { $null = New-Item -ItemType Directory -Path (Join-Path $root $d) -Force } }
function New-WorldEnv([string]$R, [string]$local) {
    $h = New-SystemEnv
    $h.Path = "$R\empty"; $h.HOME = "$R\home"; $h.USERPROFILE = "$R\home"; $h.LOCALAPPDATA = $local; $h.APPDATA = "$R\roaming"
    $h.TEMP = "$R\tmp"; $h.TMP = "$R\tmp"; $h.WS_STATE_DIR = "$R\state"; $h.WS_CONFIG_DIR = "$R\cfg"; $h.WS_NONINTERACTIVE = '1'
    $h.PYTHONDONTWRITEBYTECODE = '1'
    return $h
}
# The one yes or no before a start in world R: the binary's copy is the identified one; every path
# in the environment is inside the world; PATH is its empty directory; the program is the world's
# ws.exe or the interpreter; the working directory is inside the world.
function Test-Guard([string]$R, [hashtable]$h, [string]$program, [string]$cwd) {
    $bad = [Collections.Generic.List[string]]::new()
    if ((Get-Sha $Copy) -ne $Sha256) { $bad.Add("the binary's copy is not the identified one") }
    foreach ($k in @($h.Keys)) {
        $v = [string]$h[$k]
        if ($k -in 'Path', 'HOME', 'USERPROFILE', 'LOCALAPPDATA', 'APPDATA', 'TEMP', 'TMP', 'WS_STATE_DIR', 'WS_CONFIG_DIR', 'WS_OUT') {
            if (-not $v.StartsWith("$R\", [StringComparison]::OrdinalIgnoreCase) -or $v.Contains('\..')) { $bad.Add("$k is outside the world") }
        } elseif ($k -eq 'WS_REPO') {
            if ($v -ne $Tree -and $v -ne $TreeNoWs) { $bad.Add('WS_REPO is not one of the exports') }
        } elseif ($k -notin @($KeepSystem) + @('WS_NONINTERACTIVE', 'PYTHONDONTWRITEBYTECODE', 'WS_SHELL', 'WS_SELF', 'WS_NATIVE', 'WS_DISPATCH_DEPTH')) {
            $bad.Add("$k is not one of the world's variables")
        }
    }
    if (@(Get-ChildItem -LiteralPath $h.Path -Force).Count -ne 0) { $bad.Add("the world's PATH directory is not empty") }
    if ($program -ne $PyReal -and $program -ne $Copy -and -not $program.StartsWith("$R\", [StringComparison]::OrdinalIgnoreCase)) { $bad.Add("$program is not the world's ws.exe, the binary's copy or the interpreter") }
    if ($program -ne $PyReal -and (Get-Sha $program) -ne $Sha256) { $bad.Add("$program is not the identified binary") }
    if (-not $cwd.StartsWith("$R\", [StringComparison]::OrdinalIgnoreCase) -or -not (Test-Path -LiteralPath $cwd -PathType Container)) { $bad.Add('the working directory is not inside the world') }
    return $bad
}
# Invoke-World LABEL R PROGRAM WORDS ENV: one guarded start; returns @{ Code; Out; Err } (Code 'guard': nothing started).
function Invoke-World([string]$label, [string]$R, [string]$program, [string[]]$words, [hashtable]$h) {
    $dir = "$OutDir\cases\$label"
    $bad = @(Test-Guard $R $h $program "$R\home")
    if ($bad.Count) {
        $null = New-Item -ItemType Directory -Path $dir -Force
        Write-Text "$dir\guard" (($bad -join "`n") + "`n")
        return [pscustomobject]@{ Code = 'guard'; Out = ''; Err = ($bad -join '; ') }
    }
    $code = Invoke-Bounded $program $words "$R\home" $h $dir
    return [pscustomobject]@{ Code = "$code"; Out = (N (Read-Text "$dir\stdout")); Err = (N (Read-Text "$dir\stderr")) }
}

function Invoke-Cleanup {
    Write-Log "== cleanup of $W"
    if (-not $W -or -not (Test-Path -LiteralPath $W)) { Write-Log 'nothing to clean'; return }
    $now = @{}
    try { foreach ($e in (Get-Entries $W)) { $now[$e.Path] = Format-Entry $e } } catch { Write-Log "cleanup: the scratch root could not be listed whole ($_): what is not listed is kept" }
    $report = [Collections.Generic.List[string]]::new(); $removedF = 0; $removedD = 0; $gone = 0
    # Longest path first: whatever is under a directory comes before it.
    foreach ($path in @($script:Rec.Keys | Sort-Object { $_.Length } -Descending)) {
        $l = $script:Rec[$path]
        $kind = $l.Split("`t")[0]
        if (-not $path.StartsWith("$W\", [StringComparison]::OrdinalIgnoreCase) -and $path -ne $W) { $report.Add("kept (outside the scratch root, never touched): $path"); continue }
        if (-not $now.ContainsKey($path)) { $gone++; continue }
        if ($now[$path] -ne $l) { $report.Add("kept (changed since it was recorded): $path"); continue }
        try {
            if ($kind -eq 'd') { [IO.Directory]::Delete($path, $false); $removedD++ }
            elseif ($kind -eq 'f') {
                $fi = [IO.FileInfo]::new($path)
                if ($fi.IsReadOnly) { $fi.IsReadOnly = $false }
                [IO.File]::Delete($path); $removedF++
            } else { $report.Add("kept (a reparse point; this procedure makes none): $path") }
        } catch { $report.Add("kept ($($_.Exception.Message)): $path") }
    }
    if (Test-Path -LiteralPath $W) {
        try { foreach ($e in (Get-Entries $W)) { $report.Add("kept (left in the scratch root): $($e.Kind) $($e.Path)") } } catch { $report.Add("kept: the scratch root could not be listed ($_)") }
    }
    [IO.File]::WriteAllText("$OutDir\cleanup.txt", ($report -join "`n") + "`n", $Utf8)
    $n = "removed $removedF files and $removedD directories of what was recorded"
    if ($gone) { $n += "; $gone recorded entries were already gone" }
    Write-Log "cleanup: $n"
    if (Test-Path -LiteralPath $W) {
        Add-Check $false "cleanup removed everything this procedure made, and only that: kept entries are named in $OutDir\cleanup.txt ($n)"
        $script:Summary.Add('cleanup: entries kept (see cleanup.txt)')
    } else {
        Add-Check $true "cleanup removed everything this procedure made, and only that ($n; $W is gone)"
        $script:Summary.Add('cleanup: everything it made removed')
    }
}
function Stop-Run([string]$why) { throw "STOP: $why" }   # ends the main block; the cleanup and the record after still run

# ================================================================================================
Write-Log "stage 2.8a host acceptance, Windows: started $([DateTime]::UtcNow.ToString('yyyy-MM-ddTHH:mm:ssZ'))"
Write-Log "PowerShell $($PSVersionTable.PSVersion); $([Environment]::OSVersion.VersionString)"
$prodBefore = $false
try {
    # --- 0. the harness's own texts, the tools ---------------------------------------------------
    Write-Text "$OutDir\tmp\manifest.py" ((N $ManifestPy) + "`n")
    if ((Get-Sha "$OutDir\tmp\manifest.py") -ne $ManifestSha) { Stop-Run "the embedded manifest.py is not the one recorded ($ManifestSha): nothing was started" }
    Write-Text "$OutDir\tmp\mdiff.py" ((N $MdiffPy) + "`n")
    Write-Text "$OutDir\tmp\count.py" ((N $CountPy) + "`n")
    $script:PyReal = (Get-Item -LiteralPath $Python -Force).FullName
    $script:PySha = Get-Sha $PyReal
    $script:GitExe = (Get-Command git -CommandType Application -ErrorAction SilentlyContinue | Select-Object -First 1).Source
    if (-not $GitExe) { Stop-Run 'git is not on this session''s PATH: the checkout cannot be read' }
    $tar = Join-Path $env:SystemRoot 'System32\tar.exe'
    $ps51 = Join-Path $env:SystemRoot 'System32\WindowsPowerShell\v1.0\powershell.exe'
    $script:GitEnv = @{}; foreach ($n in [Environment]::GetEnvironmentVariables().Keys) { if ([string]$n -notlike 'GIT_*') { $script:GitEnv[[string]$n] = [Environment]::GetEnvironmentVariable([string]$n) } }
    Write-Log "git: $GitExe; tar: $tar; Windows PowerShell 5.1: $ps51; manifest.py $ManifestSha; mdiff.py $(Get-Sha "$OutDir\tmp\mdiff.py"); count.py $(Get-Sha "$OutDir\tmp\count.py")"
    $pv = Invoke-Bounded $PyReal @('-I', '-B', '-c', 'import sys, tomllib; print("%d.%d.%d" % sys.version_info[:3])') "$OutDir\tmp" (New-PyEnv) "$OutDir\tmp\python-version"
    $pyVersion = (Read-Text "$OutDir\tmp\python-version\stdout").Trim()
    if ("$pv" -ne '0' -or $pyVersion -notmatch '^3\.(1[1-9]|[2-9][0-9])\.') { Stop-Run "-Python is not 3.11 or newer with tomllib (it said '$pyVersion', exit $pv): nothing else was started" }
    Write-Log "interpreter: $PyReal ($pyVersion)"

    # --- 1. identity -------------------------------------------------------------------------------
    $bi = Get-Item -LiteralPath $Binary -Force -ErrorAction SilentlyContinue
    if (-not $bi -or $bi.PSIsContainer -or ($bi.Attributes -band [IO.FileAttributes]::ReparsePoint)) { Stop-Run "-Binary $Binary is not a plain file: nothing was started" }
    $got = Get-Sha $Binary
    if ($got -ne $Sha256) { Stop-Run "-Binary $Binary does not have the expected SHA-256 (it has $got): nothing was started" }
    Add-Check $true "the deployed binary is a plain file with the released SHA-256 ($Sha256): $Binary"
    $script:SummaryBin = "sha256 $($Sha256.Substring(0, 12))..."

    # --- 2. production, before -----------------------------------------------------------------------
    $script:ProdTried = $true
    $prodBefore = Save-Production 'before'
    if (-not $prodBefore) { Add-NotVerified "the production record before could not be collected whole ($OutDir\preflight-before.txt, manifest-before)" }

    # --- 3. the scratch root, the copies ----------------------------------------------------------------
    $rootItem = New-Item -ItemType Directory -Path "$OutDir\w"
    if ($rootItem.Attributes -band [IO.FileAttributes]::ReparsePoint -or @(Get-ChildItem -LiteralPath $rootItem.FullName -Force).Count) { Stop-Run 'the scratch root is not new, empty and plain: nothing was started' }
    $script:W = $rootItem.FullName
    New-Dirs $W @('rel', 'notice', 'lib')
    Copy-Item -LiteralPath $Binary -Destination "$W\rel\ws.exe"
    $script:Copy = "$W\rel\ws.exe"
    if ((Get-Sha $Copy) -ne $Sha256) { Stop-Run 'the scratch copy of the binary is not the identified one: nothing was started' }
    [IO.FileInfo]::new($Copy).IsReadOnly = $true
    $live = Join-Path $Checkout 'scripts\ws\ws.py'
    Copy-Item -LiteralPath $live -Destination "$W\notice\ws.py"
    $Shim = "$W\notice\ws.py"
    $shimSha = Get-Sha $Shim
    Add-Check ($shimSha -eq (Get-Sha $live)) "the deployed notice copied into scratch: $Shim, SHA-256 $shimSha, the checkout's file's"
    if ($CtrlSource) {
        # The recorded source, as it is or with CR LF line ends (a checkout made with core.autocrlf):
        # built from its LF text either way.
        Write-Text "$W\lib\ctrl.cs" (N ([IO.File]::ReadAllText($CtrlSource, $Utf8)))
        if ((Get-Sha "$W\lib\ctrl.cs") -ne $CtrlSourceSha) { Update-Record 'setup'; Stop-Run "-CtrlSource is not the recorded ctrl.cs ($CtrlSourceSha, line ends aside)" }
        $cmd = 'Add-Type -Path $env:S28A_CS_SOURCE -OutputAssembly $env:S28A_CS_OUTPUT -OutputType ConsoleApplication'
        $b64 = [Convert]::ToBase64String([Text.Encoding]::Unicode.GetBytes($cmd))
        $buildEnv = @{}; foreach ($n in [Environment]::GetEnvironmentVariables().Keys) { $buildEnv[[string]$n] = [Environment]::GetEnvironmentVariable([string]$n) }
        $buildEnv.PSModulePath = [Environment]::GetEnvironmentVariable('PSModulePath', 'Machine'); $buildEnv.S28A_CS_SOURCE = "$W\lib\ctrl.cs"; $buildEnv.S28A_CS_OUTPUT = "$W\lib\ctrl.exe"
        $bc = Invoke-Bounded $ps51 @('-NoProfile', '-NonInteractive', '-EncodedCommand', $b64) "$W\lib" $buildEnv "$OutDir\cases\build-ctrl" 180
        if (-not (Test-Path -LiteralPath "$W\lib\ctrl.exe" -PathType Leaf)) { Update-Record 'setup'; Stop-Run "ctrl.exe was not built (exit $bc; see $OutDir\cases\build-ctrl)" }
        $ctrlSha = Get-Sha "$W\lib\ctrl.exe"
        Add-Note "ctrl.exe built from ctrl.cs ($CtrlSourceSha) by Windows PowerShell 5.1's Add-Type: SHA-256 $ctrlSha"
    } else {
        if ((Get-Sha $CtrlExe) -ne $CtrlExeSha256) { Stop-Run "-CtrlExe does not have the given SHA-256 ($CtrlExeSha256)" }
        Copy-Item -LiteralPath $CtrlExe -Destination "$W\lib\ctrl.exe"
        Add-Note "ctrl.exe as given: SHA-256 $CtrlExeSha256"
    }
    Update-Record 'setup'

    # --- 4. the version ------------------------------------------------------------------------------
    $VerW = "$W\v"; New-Dirs $VerW @('home', 'local', 'roaming', 'state', 'cfg', 'tmp', 'empty')
    $r = Invoke-World 'version' $VerW $Copy @('--version') (New-WorldEnv $VerW "$VerW\local")
    if ($r.Code -eq '0' -and $r.Out.TrimEnd("`n") -eq $ExpectedVersion) {
        Add-Check $true "the binary says $ExpectedVersion"; $script:SummaryBin = "$ExpectedVersion, sha256 $($Sha256.Substring(0, 12))..."
    } else { Update-Record 'version'; Stop-Run "the binary does not say $ExpectedVersion (it said '$(Show $r.Out)', exit $($r.Code)): nothing else was started" }
    Update-Record 'version'

    # --- 5. the notice in front of the binary (shim-win.ps1's checks, the final message) ---------------
    $ShimW = "$W\shim"
    New-Dirs $ShimW @('home', 'local\workstation\bin', 'nolocal', 'roaming', 'state', 'cfg', 'tmp', 'empty', 'out', 'home\projects\app dir\.git')
    Write-Text "$ShimW\home\projects\app dir\.git\HEAD" "ref: refs/heads/main`n"
    Copy-Item -LiteralPath $Copy -Destination "$ShimW\local\workstation\bin\ws.exe"
    $ShimWs = "$ShimW\local\workstation\bin\ws.exe"
    $okShim = 0; $allShim = 0
    function Add-ShimCheck([bool]$ok, [string]$what) { $script:allShim++; if ($ok) { $script:okShim++ }; Add-Check $ok $what }
    function Invoke-Pair([string]$name, [string[]]$words, [hashtable]$extra = @{}) {
        $h1 = New-WorldEnv $ShimW "$ShimW\local"; foreach ($k in $extra.Keys) { $h1[$k] = $extra[$k] -replace '<SIDE>', 'direct' }
        $h2 = New-WorldEnv $ShimW "$ShimW\local"; foreach ($k in $extra.Keys) { $h2[$k] = $extra[$k] -replace '<SIDE>', 'shim' }
        $dr = Invoke-World "shim-$name-direct" $ShimW $ShimWs $words $h1
        $nr = Invoke-World "shim-$name-notice" $ShimW $PyReal (@('-I', $Shim) + $words) $h2
        return @($dr, $nr)
    }
    $dr, $nr = Invoke-Pair 'version' @('--version')
    Add-ShimCheck ($nr.Code -eq $dr.Code -and $nr.Code -eq '0') "the notice, --version: exit $($nr.Code), the binary started directly $($dr.Code)"
    Add-ShimCheck ($nr.Out -ceq $dr.Out -and $dr.Out.StartsWith($ExpectedVersion)) "the notice, --version: stdout the binary's ($(Show $dr.Out.Trim()))"
    Add-ShimCheck ($nr.Err -ceq "$Notice`n" + $dr.Err) "the notice adds exactly its one line to stderr ($(Show $nr.Err))"
    $odd = "$ShimW\no such dir ""quoted"" é 日本\"
    $dr, $nr = Invoke-Pair 'args' @('check-repo', $odd)
    Add-ShimCheck ($nr.Code -eq $dr.Code -and $dr.Code -ne '0') "the notice, check-repo on a path with spaces, quotes, non-ASCII and a trailing backslash: exit $($nr.Code), directly $($dr.Code) (not 0: the status passed on)"
    Add-ShimCheck ($nr.Out -ceq $dr.Out -and $nr.Err -ceq "$Notice`n" + $dr.Err) 'the notice, check-repo: stdout and stderr the binary''s, with the notice''s line first'
    Add-ShimCheck (($dr.Err + $dr.Out).Contains('no such dir "quoted" é 日本')) 'the odd path reached the binary whole (it names it)'
    $dr, $nr = Invoke-Pair 'empty' @('complete', '')
    Add-ShimCheck ($nr.Code -eq $dr.Code -and $nr.Out -ceq $dr.Out -and $nr.Err -ceq "$Notice`n" + $dr.Err) "an empty argument passed on: complete '' exit $($nr.Code) through the notice, $($dr.Code) directly, the same stdout"
    $proj = "$ShimW\home\projects\app dir"
    $dr, $nr = Invoke-Pair 'handback' @('open', '--cd', '--', $proj) @{ WS_OUT = "$ShimW\out\<SIDE>"; WS_SHELL = 'pwsh' }
    $hd = N (Read-Text "$ShimW\out\direct"); $hs = N (Read-Text "$ShimW\out\shim")
    Add-ShimCheck ($nr.Code -eq $dr.Code -and $nr.Out -ceq $dr.Out -and $nr.Err -ceq "$Notice`n" + $dr.Err -and $hs -ceq $hd) "the hand-back through the notice: open --cd exit $($nr.Code) (directly $($dr.Code)), the same stdout, the notice then the binary's stderr, the same WS_OUT ($(Show $hs))"
    Add-ShimCheck ($dr.Code -eq '0' -and $hd.StartsWith("cd`t") -and $hd.TrimEnd("`n").EndsWith('app dir')) "the binary started directly hands back a cd to the project through WS_OUT ($(Show $hd))"
    $h = New-WorldEnv $ShimW "$ShimW\nolocal"
    $r = Invoke-World 'shim-missing' $ShimW $PyReal @('-I', $Shim, '--version') $h
    Add-ShimCheck ($r.Code -eq '127' -and $r.Out -eq '' -and $r.Err -ceq "$Notice`nws: every command is the ws program's now, and $ShimW\nolocal\workstation\bin\ws.exe is missing: $Update puts it back`n") "no pointer: exit $($r.Code), the notice and the line naming the copy and the update ($(Show $r.Err))"
    $h = New-WorldEnv $ShimW "$ShimW\local"; $h.WS_SELF = 'C:\an\older\ws.exe'; $h.WS_NATIVE = 'resume'
    $r = Invoke-World 'shim-self' $ShimW $PyReal @('-I', $Shim, 'resume') $h
    Add-ShimCheck ($r.Code -eq '127' -and $r.Out -eq '' -and $r.Err -ceq "ws: this command is the ws program's now, and the one that started this (C:\an\older\ws.exe) is too old to have it: $Update brings it up to date, or open a new shell`n") "WS_SELF set: exit $($r.Code), refused naming that binary, the update and a new shell, no notice ($(Show $r.Err))"
    $h = New-WorldEnv $ShimW "$ShimW\local"; $h.WS_DISPATCH_DEPTH = '8'
    $r = Invoke-World 'shim-depth8' $ShimW $PyReal @('-I', $Shim, '--version') $h
    Add-ShimCheck ($r.Code -eq '70' -and $r.Out -eq '' -and $r.Err -ceq "ws: refusing to hand a command over again (8 hand-offs already): this is a bug in ws`n") "hand-off count 8: exit $($r.Code) ($(Show $r.Err))"
    $h = New-WorldEnv $ShimW "$ShimW\local"; $h.WS_DISPATCH_DEPTH = '7'
    $r = Invoke-World 'shim-depth7' $ShimW $PyReal @('-I', $Shim, '--version') $h
    Add-ShimCheck ($r.Code -eq '0' -and $r.Err -eq '' -and $r.Out.StartsWith($ExpectedVersion)) "hand-off count 7: exit $($r.Code), no notice (a hand-off is not the shell's), the binary answered"
    Update-Record 'shim'

    # --- 6. the interrupt (ctrl-check.ps1's cases) -------------------------------------------------------
    $okCtrl = 0; $allCtrl = 0
    function Add-CtrlCheck([bool]$ok, [string]$what) { $script:allCtrl++; if ($ok) { $script:okCtrl++ }; Add-Check $ok $what }
    $seen = @{}
    foreach ($case in @(
            @{ name = 'direct-ctrl-c'; mode = 'ctrl-c'; shim = $false }, @{ name = 'shim-ctrl-c'; mode = 'ctrl-c'; shim = $true },
            @{ name = 'direct-ctrl-break'; mode = 'ctrl-break'; shim = $false }, @{ name = 'shim-ctrl-break'; mode = 'ctrl-break'; shim = $true })) {
        $caseW = "$W\ctrl\$($case.name)"
        New-Dirs $caseW @('bin', 'local\workstation\bin', 'home', 'state', 'cfg', 'tmp', 'work')
        Copy-Item -LiteralPath "$W\lib\ctrl.exe" -Destination "$caseW\bin\mise.exe"
        Copy-Item -LiteralPath "$W\lib\ctrl.exe" -Destination "$caseW\driver.exe"
        Copy-Item -LiteralPath $Copy -Destination "$caseW\local\workstation\bin\ws.exe"
        $chain = if ($case.shim) { @($PyReal, '-I', $Shim, 'status') } else { @("$caseW\local\workstation\bin\ws.exe", 'status') }
        $psi = [Diagnostics.ProcessStartInfo]::new("$caseW\driver.exe")
        foreach ($a in @($case.mode, "$caseW\result.txt") + $chain) { $psi.ArgumentList.Add($a) }
        $psi.UseShellExecute = $false; $psi.CreateNoWindow = $true
        $psi.RedirectStandardOutput = $true; $psi.RedirectStandardError = $true; $psi.RedirectStandardInput = $true
        $psi.WorkingDirectory = "$caseW\home"
        $psi.Environment.Clear()
        $allow = New-SystemEnv
        $allow.PATH = "$caseW\bin"; $allow.USERPROFILE = "$caseW\home"; $allow.HOME = "$caseW\home"; $allow.LOCALAPPDATA = "$caseW\local"; $allow.APPDATA = "$caseW\home"
        $allow.TEMP = "$caseW\tmp"; $allow.TMP = "$caseW\tmp"; $allow.WS_STATE_DIR = "$caseW\state"; $allow.WS_CONFIG_DIR = "$caseW\cfg"
        foreach ($k in $allow.Keys) { $psi.Environment[$k] = $allow[$k] }
        [IO.File]::WriteAllText("$OutDir\cases\ctrl-$($case.name).env", (@($allow.Keys | Sort-Object | ForEach-Object { "$_=$($allow[$_])" }) -join "`n") + "`n", $Utf8)
        if ((Get-Sha "$caseW\local\workstation\bin\ws.exe") -ne $Sha256) { Add-CtrlCheck $false "$($case.name): the world's ws.exe is not the identified binary (nothing started)"; continue }
        $p = [Diagnostics.Process]::Start($psi)
        $p.StandardInput.Close()
        $out = $p.StandardOutput.ReadToEndAsync(); $err = $p.StandardError.ReadToEndAsync()
        if (-not $p.WaitForExit(90000)) { try { $p.Kill() } catch { }; Add-CtrlCheck $false "$($case.name): the driver did not end within 90 s (ended through its handle)"; continue }
        $p.WaitForExit()
        $line = if (Test-Path -LiteralPath "$caseW\result.txt") { (Get-Content -LiteralPath "$caseW\result.txt" -Raw).Trim() } else { '(no result)' }
        $fields = @{}; foreach ($kv in $line -split "`t") { $k, $v = $kv -split '=', 2; $fields[$k] = $v }
        $calls = if (Test-Path -LiteralPath "$caseW\work\mise.calls") { (Get-Content -LiteralPath "$caseW\work\mise.calls" -Raw).Trim() } else { '(none)' }
        $seen[$case.name] = $fields
        Write-Both "INFO: $($case.name): driver exit $($p.ExitCode); $(Show $line); mise asked: [$(Show $calls)]; chain stdout: [$(Show $out.Result.Trim())]; chain stderr: [$(Show $err.Result.Trim())]"
        $want = if ($case.mode -eq 'ctrl-c') { 3 } else { 4 }
        $f = { param($k) if ($fields.ContainsKey($k)) { $fields[$k] } else { '' } }
        Add-CtrlCheck ($p.ExitCode -eq 0 -and (& $f 'ready') -eq 'True' -and (& $f 'sent') -eq 'True') "$($case.name): the driver ran alone in its console, the child was ready, the event was sent"
        Add-CtrlCheck ((& $f 'seen') -eq $case.mode) "$($case.name): the native child received the $($case.mode) (it says: $(& $f 'seen'))"
        Add-CtrlCheck ((& $f 'ended') -eq 'True' -and (& $f 'exit') -eq "$want") "$($case.name): the chain ended with the child's own status $want (got $(& $f 'exit'))"
        Add-CtrlCheck ((& $f 'in_job') -eq 'True' -and (& $f 'job_active_after') -eq '0') "$($case.name): nothing of the chain is still running ($(& $f 'job_total') started, $(& $f 'job_active_after') left)"
        if ($case.shim) { Add-CtrlCheck ((N $err.Result) -ceq "$Notice`n") "$($case.name): the notice said its one line, and nothing else was said ($(Show $err.Result))" }
    }
    foreach ($m in 'ctrl-c', 'ctrl-break') {
        $dd = $seen["direct-$m"]; $ss = $seen["shim-$m"]
        if ($dd -and $ss) { Add-CtrlCheck ($dd['exit'] -eq $ss['exit'] -and $dd['seen'] -eq $ss['seen']) "${m}: the notice ends as the binary started directly does (exit $($ss['exit']) and $($dd['exit']), the child saw $($ss['seen']) and $($dd['seen']))" }
    }
    Update-Record 'ctrl'

    # --- 7. the export, the live checkout's files, the catalogue ------------------------------------------
    $gitArchive = Invoke-Bounded $GitExe @('--no-optional-locks', '-C', $Checkout, '-c', 'core.autocrlf=false', '-c', 'core.eol=lf', 'archive', '--format=tar', '-o', "$W\tree.tar", 'HEAD') $OutDir $GitEnv "$OutDir\cases\export-git" 300
    if ("$gitArchive" -ne '0') { Update-Record 'export'; Stop-Run "git archive HEAD of the checkout failed (exit $gitArchive)" }
    foreach ($t in 'tree', 'tree-nows') {
        $null = New-Item -ItemType Directory -Path "$W\$t"
        $tc = Invoke-Bounded $tar @('-x', '-f', "$W\tree.tar", '-C', "$W\$t") $OutDir $GitEnv "$OutDir\cases\export-tar-$t" 300
        if ("$tc" -ne '0') { Update-Record 'export'; Stop-Run "tar could not extract the export into $W\$t (exit $tc)" }
    }
    $script:Tree = "$W\tree"; $script:TreeNoWs = "$W\tree-nows"
    [IO.File]::Delete("$TreeNoWs\scripts\ws\ws.py")
    Update-Record 'export'
    $head = (Invoke-Git 'head2' @('rev-parse', 'HEAD')).Out.Trim()
    Add-Check ((Test-Path -LiteralPath "$Tree\scripts\ws\ws.py") -and -not (Test-Path -LiteralPath "$TreeNoWs\scripts\ws\ws.py")) "the checkout's HEAD ($head) exported twice with git archive: $Tree, and $TreeNoWs without scripts\ws\ws.py"
    foreach ($f in 'scripts\ws\ws.py', 'scripts\ws\actions.toml') {
        $sameBytes = (Get-Sha (Join-Path $Checkout $f)) -eq (Get-Sha (Join-Path $Tree $f))
        $sameText = (N ([IO.File]::ReadAllText((Join-Path $Checkout $f), $Utf8))) -ceq (N ([IO.File]::ReadAllText((Join-Path $Tree $f), $Utf8)))
        Add-Check $sameText "the checkout's $f is HEAD's$(if ($sameBytes) { ', byte for byte' } elseif ($sameText) { ', but for CR LF line ends (git''s core.autocrlf): the same text' } else { ': it DIFFERS' })"
    }
    $inTree = @{}
    foreach ($e in (Get-ChildItem -LiteralPath "$Tree\scripts\ws", "$Tree\tests\ws" -Recurse -Force)) { $inTree[$e.FullName.Substring($Tree.Length + 1)] = $true }
    $inTree['scripts\ws'] = $true; $inTree['tests\ws'] = $true
    $extra = [Collections.Generic.List[string]]::new()
    foreach ($sub in 'scripts\ws', 'tests\ws') {
        $base = Join-Path $Checkout $sub
        if (-not (Test-Path -LiteralPath $base)) { continue }
        foreach ($e in (Get-ChildItem -LiteralPath $base -Recurse -Force)) {
            $rel = $e.FullName.Substring($Checkout.TrimEnd('\').Length + 1)
            if (-not $inTree.ContainsKey($rel)) { $extra.Add($rel) }
        }
    }
    [IO.File]::WriteAllText("$OutDir\checkout-extra.txt", ($extra -join "`n") + "`n", $Utf8)
    # Python of ours beside the notice fails (what test_shim.py and check_ws hold: scripts/ws tracks
    # actions.toml and ws.py, and holds no other .py); a compiled cache whose source is gone, which
    # Python never loads, is noted (the owner's decision: the caches stay).
    $pySrc = @($extra | Where-Object { $_.StartsWith('scripts\ws\') -and $_.EndsWith('.py') })
    $tracked = ((Invoke-Git 'tracked' @('ls-files', '--', 'scripts/ws')).Out -split "`r?`n" | Where-Object { $_ }) -join ' '
    Add-Check ($pySrc.Count -eq 0 -and $tracked -ceq 'scripts/ws/actions.toml scripts/ws/ws.py') "the live checkout holds no Python of ours beside the notice: scripts/ws tracks $tracked and holds no other .py$(if ($pySrc.Count) { "; it has: $($pySrc -join ', ')" })"
    if ($extra.Count -gt 0) { Add-Note "the live checkout keeps $($extra.Count) entries under scripts\ws and tests\ws that the tree does not have ($($extra.Count - $pySrc.Count) of them no Python source: the ignored caches the update left; never run or loaded here; listed in $OutDir\checkout-extra.txt)" }

    $CatW = "$W\cat"; New-Dirs $CatW @('home', 'local', 'roaming', 'state', 'cfg', 'tmp', 'empty')
    $res = @{}
    foreach ($v in 'a', 'b') {
        $repo = if ($v -eq 'a') { $Tree } else { $TreeNoWs }
        foreach ($cmd in 'actions', 'help') {
            $h = New-WorldEnv $CatW "$CatW\local"; $h.WS_SHELL = 'pwsh'; $h.WS_REPO = $repo
            $words = if ($cmd -eq 'actions') { @('actions', '--json') } else { @('help') }
            $res["$v-$cmd"] = Invoke-World "cat-$v-$cmd" $CatW $Copy $words $h
        }
    }
    $okRuns = @($res.Values | Where-Object { $_.Code -eq '0' -and $_.Err -eq '' }).Count
    Add-Check ($okRuns -eq 4) "ws actions --json and ws help, on the export with ws.py and without it: each exit 0 with nothing on stderr ($okRuns of 4)"
    function Get-Normal([string]$t, [string]$repo) { foreach ($x in @($repo.Replace('\', '\\'), $repo.Replace('\', '/'), $repo)) { $t = $t.Replace($x, '<REPO>') }; return $t }
    foreach ($cmd in 'actions', 'help') {
        $a = Get-Normal $res["a-$cmd"].Out $Tree; $b = Get-Normal $res["b-$cmd"].Out $TreeNoWs
        Add-Check ($a -ceq $b -and $a.Length -gt 100) "ws $cmd`: the same with and without scripts\ws\ws.py ($($a.Length) characters, the export's path aside)"
    }
    $cc = Invoke-Bounded $PyReal @('-I', '-B', "$OutDir\tmp\count.py", "$Tree\scripts\ws\actions.toml", "$OutDir\cases\cat-a-actions\stdout", "$CatW\empty", 'pwsh', 'windows') "$OutDir\tmp" (New-PyEnv) "$OutDir\cases\cat-count"
    $counts = ((Read-Text "$OutDir\cases\cat-count\stdout") -split "`r?`n")[0]
    Add-Check ("$cc" -eq '0') "ws actions --json lists exactly the catalogue's entries that apply here, in its order, each from scripts/ws/actions.toml (os windows, shell pwsh, nothing on the world's PATH): $counts"
    $helpLines = @($res['a-help'].Out.TrimEnd("`n").Split("`n")).Count
    Add-Check ($res['a-help'].Out.Contains('ws reconcile') -and $helpLines -gt 20) "ws help prints the catalogue's cheatsheet ($helpLines lines, ws reconcile among them)"
    $catLine = if ($counts -match '^catalogue entries (\d+), applying here (\d+), listed (\d+)$') { "catalogue: $($Matches[3]) actions listed (the $($Matches[2]) of $($Matches[1]) that apply); help $helpLines lines; the same without ws.py" } else { "catalogue: $counts" }
    Update-Record 'catalogue'

    # --- 8. the deployed profiles and config.nu, read only (never dot-sourced or run) --------------------
    $tplPs = N ([IO.File]::ReadAllText("$Tree\dotfiles\windows\Documents\PowerShell\Microsoft.PowerShell_profile.ps1.tera"))
    $tpl51 = N ([IO.File]::ReadAllText("$Tree\dotfiles\windows\Documents\WindowsPowerShell\Microsoft.PowerShell_profile.ps1"))
    $tplNu = N ([IO.File]::ReadAllText("$Tree\dotfiles\windows\AppData\Roaming\nushell\config.nu.tera"))
    $wsFn = '(?ms)^function ws \{\n.*?^\}'
    $tplFn = [regex]::Match($tplPs, $wsFn).Value
    # With Documents redirected, PowerShell loads its profile from the redirected directory, where
    # bootstrap.ps1's Invoke-ProfileShim writes a loader that dot-sources the managed profile at the
    # literal %USERPROFILE%\Documents: the file must be that loader exactly, as the tree's bootstrap.ps1
    # has it, and the managed profile it names must be there (it is checked in its own turn).
    $tplLoader = [regex]::Match((N ([IO.File]::ReadAllText("$Tree\bootstrap.ps1"))), "(?ms)^    \`$loader = @'\n(.*?)\n'@`$").Groups[1].Value
    $literalDocs = Join-Path $env:USERPROFILE 'Documents'
    $canonical = Join-Path $literalDocs 'PowerShell\Microsoft.PowerShell_profile.ps1'
    $profLine = 'profiles:'
    foreach ($f in (Get-ProfilePaths)) {
        if (-not (Test-Path -LiteralPath $f -PathType Leaf)) { Add-Note "$f is not there"; continue }
        $t = N ([IO.File]::ReadAllText($f))
        $hits = @(($t -split "`n") | Select-String -Pattern $NamesWsPy | ForEach-Object { $_.Line.Trim() })
        Add-Check ($hits.Count -eq 0) "$f names no ws.py$(if ($hits.Count) { ': ' + ($hits -join ' | ') })"
        if ($f -like '*_profile.ps1' -and -not $f.StartsWith("$literalDocs\", [StringComparison]::OrdinalIgnoreCase)) {
            $okLoad = $tplLoader.Contains('Documents\PowerShell\Microsoft.PowerShell_profile.ps1') -and $t -ceq "$tplLoader`n" -and (Test-Path -LiteralPath $canonical -PathType Leaf)
            Add-Check $okLoad "$f`: Documents is redirected, and this is exactly the loader in the tree's bootstrap.ps1, which dot-sources the managed profile ($canonical, there)"
            $profLine += $(if ($okLoad) { ' the redirected loader;' } else { ' the redirected loader: FAILED (see results);' })
        } elseif ($f -like '*\WindowsPowerShell\*') {
            Add-Check ($t -ceq $tpl51 -and -not [regex]::IsMatch($t, '(?m)^function ws\b')) "$f`: the tree's Windows PowerShell 5.1 profile (it dot-sources the PowerShell 7 one), with no ws of its own"
        } elseif ($f -like '*\nushell\*') {
            $ok = $true
            foreach ($blk in '(?ms)^def ws-bin \[\] \{\n.*?^\}', '(?ms)^def --env --wrapped ws \[\.\.\.args: string\] \{\n.*?^\}') {
                $dep = [regex]::Match($t, $blk).Value; $tp = [regex]::Match($tplNu, $blk).Value
                if (-not $dep -or $dep -cne $tp) { $ok = $false }
            }
            $bin = [regex]::Match($t, '(?ms)^def ws-bin \[\] \{\n.*?^\}').Value
            $ok = $ok -and $bin.Contains('$env.LOCALAPPDATA | path join workstation bin ws.exe')
            Add-Check $ok "$f`: ws-bin and ws are the tree's config.nu.tera's, line for line; ws starts `$env.LOCALAPPDATA | path join workstation bin ws.exe"
            $profLine += $(if ($ok -and $hits.Count -eq 0) { ' config.nu starts the copy;' } else { ' config.nu: FAILED (see results);' })
        } else {
            $dep = [regex]::Match($t, $wsFn).Value
            Add-Check ($dep -and $dep -ceq $tplFn) "$f`: its ws function is the tree's profile template's, line for line (the one CI's windows-http and the Linux suite's PowerShell tests run)"
            $okStart = $dep.Contains("`$wsBin = Join-Path `$env:LOCALAPPDATA 'workstation\bin\ws.exe'") -and $dep.Contains('& $wsBin @args') -and -not [regex]::IsMatch($dep, 'mise -C \$env:USERPROFILE which|\$py\b')
            Add-Check $okStart "$f`: its ws starts %LOCALAPPDATA%\workstation\bin\ws.exe by its path (& `$wsBin @args), and asks mise for no interpreter"
            $profLine += $(if ($okStart -and $dep -and $dep -ceq $tplFn -and $hits.Count -eq 0) { ' PowerShell starts the copy;' } else { ' PowerShell: FAILED (see results);' })
        }
    }
    Add-Note 'the current PowerShell ws function is run against a stand-in in CI (windows-http: scripts\test-ws-completion.ps1, in both PowerShells, with an argument recorder at the copy''s path; it takes no binary) and, against the real binary, by the Linux suite''s test_commands.PowerShell (current and old functions); here it is checked read only, as the template''s text'
    $profLine = $profLine.TrimEnd(';')

    # --- 9. afterwards ---------------------------------------------------------------------------------
    $left = @(Get-Process | Where-Object { try { $_.Path -and $_.Path.StartsWith("$W\", [StringComparison]::OrdinalIgnoreCase) } catch { $false } })
    Add-Check ($left.Count -eq 0) "no process is left whose program is in the scratch root$(if ($left.Count) { " (left: $(($left | ForEach-Object { "$($_.Id) $($_.Path)" }) -join ', '))" })"
    Add-Check ((Get-Sha $PyReal) -eq $PySha -and (Get-Sha $Copy) -eq $Sha256 -and (Get-Sha $Binary) -eq $Sha256) 'the interpreter used, the deployed binary and its scratch copy are unchanged'
    $script:Summary.Add("notice: $okShim of $allShim checks; interrupt: $okCtrl of $allCtrl checks")
    $script:Summary.Add($catLine)
    $script:Summary.Add($profLine)
} catch {
    $msg = $_.Exception.Message
    if ($msg.StartsWith('STOP: ')) { Add-Check $false $msg.Substring(6); $script:Summary.Add($msg) }
    else { Add-Check $false "the procedure ran without an error of its own: $msg (at $($_.InvocationInfo.ScriptLineNumber))" }
}

Invoke-Cleanup
$prodAfter = $false
if ($script:ProdTried) { $prodAfter = Save-Production 'after' }
if ($prodBefore -and $prodAfter) {
    $pre = (N (Read-Text "$OutDir\preflight-before.txt")) -ceq (N (Read-Text "$OutDir\preflight-after.txt"))
    if (-not $pre) {
        $a = (N (Read-Text "$OutDir\preflight-before.txt")).Split("`n"); $b = (N (Read-Text "$OutDir\preflight-after.txt")).Split("`n")
        $diff = @(Compare-Object -ReferenceObject $a -DifferenceObject $b -CaseSensitive | ForEach-Object { "$($_.SideIndicator) $($_.InputObject)" })
        [IO.File]::WriteAllText("$OutDir\preflight-diff.txt", ($diff -join "`n") + "`n", $Utf8)
    }
    Add-Check $pre "the preflight (state directory, configuration, binaries, checkout, automation, records, profiles, the interpreter) is the same before and after$(if (-not $pre) { ": differences in $OutDir\preflight-diff.txt" })"
    $mc = Invoke-Bounded $PyReal @('-I', '-B', "$OutDir\tmp\mdiff.py", "$OutDir\manifest-before.jsonl", "$OutDir\manifest-after.jsonl", "$OutDir\manifest-diff.txt") "$OutDir\tmp" (New-PyEnv) "$OutDir\tmp\mdiff"
    $md = (N (Read-Text "$OutDir\tmp\mdiff\stdout")).TrimEnd("`n")
    foreach ($l in $md.Split("`n")) { if ($l) { Write-Both "MANIFEST: $l" } }
    if (-not $md.StartsWith('entries: ')) { Add-Check $false "the manifests could be compared (mdiff.py exit $mc; see $OutDir\tmp\mdiff)" }
    Add-Check ("$mc" -eq '0') "the state directory's manifest is the same before and after, every entry and every property$(if ("$mc" -ne '0') { " (exit $mc): EVERY difference above is a difference to investigate; none is set aside (the owner's exceptions were for one earlier run only); all of them in $OutDir\manifest-diff.txt" })"
    $same = $pre -and "$mc" -eq '0'
    $script:Summary.Add($(if ($same) { 'production: unchanged (preflight; manifest, every entry and property)' } else { 'production: DIFFERENCES to investigate (preflight-diff.txt, manifest-diff.txt)' }))
} else {
    Add-NotVerified 'production unchanged: a record could not be collected whole, so nothing is said'
    $script:Summary.Add('production: NOT VERIFIED')
}
Write-Log "finished $([DateTime]::UtcNow.ToString('yyyy-MM-ddTHH:mm:ssZ'))"
Complete-Run 0
````
