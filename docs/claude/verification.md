# Quick verification

> Recipes for verifying a change, grouped by subsystem. The rules they protect are in CLAUDE.md.
> Automated checks (`mise run lint` = `scripts/check-invariants.sh`, `bash scripts/check-templates.sh`,
> and the `lint.yml` CI jobs; lint also runs the hook and pin self-tests) cover most static invariants; the recipes below are what they don't.
> CI runs a job only when `scripts/ci-scope.sh` says the change reaches it (`printf '%s\n' <paths> | bash scripts/ci-scope.sh`
> prints the answer); locally `mise run lint` always runs everything. The ws suite's `skipped N: <reason>` notes
> say what a host without svn, bwrap, fzf or pueue didn't test.

## Host state and tools (read-only, no sudo)

- `MISE_ENV=<set> mise bootstrap plan --json | jq .summary` gives create/update/remove/unchanged
  counts (0/0/0/N on a stable host). `mise bootstrap status --missing` lists only rows needing
  attention. Sets: `linux` and `windows`. Safe unprivileged
  because there is no firewall table. Both refuse a dotfiles conflict like a real apply unless
  `--force-dotfiles` is passed.
- `mise run health` is the full report (config set and system steps, `miserc.toml`, pueued, python-env,
  dotfiles drift, dirty checkout); exit 1 on a hard failure. `mise tasks validate`
  catches malformed `#MISE` headers; `mise ls --missing` should be empty.
- Sandbox install plus capability gate (no sudo):
  ```
  MISE_CONFIG_DIR=$PWD MISE_DATA_DIR=/tmp/mise-sandbox MISE_STATE_DIR=/tmp/mise-sandbox-state \
    MISE_CACHE_DIR=/tmp/mise-sandbox-cache MISE_ENV=linux mise install \
    && MISE_DATA_DIR=/tmp/mise-sandbox tasks/verify-tools
  ```
  Expect `✓ verify-tools: N ELF binaries pass`. A failure means that tool needs an explicit
  `github:` `asset_pattern`. Set `GITHUB_TOKEN` to avoid API rate limits.
- Tools install path (after touching `mise-env.sh`, `mise-install.sh`, `verify-tools`, the rc guard
  block): `bash scripts/test-mise-install.sh` (PASS), then on a real host `mise doctor`
  (activated + shims_on_path yes) and `zsh -c 'command -v node'` resolving to the mise shim. A
  second `mise bootstrap --yes` is a fast no-op.
- `scripts/test-gen-tool-memory.sh` (in lint): the generated tool list against small inputs in scratch checkouts:
  the bytes and mode around the block, `--check`, each refusal (also through the editing hook), and this
  checkout's own list, byte for byte. By hand: `scripts/gen-tool-memory.sh --check`.
- Locks: never hand-edit. Regenerate from outside the checkout for the changed tools, then fold any
  `.mise/locks/` into `locks/` as `normalize_lock_sidecars` in `scripts/bump-versions.sh` does:
  `L=$(mktemp -d); ln -s ~/.config/mise "$L/mise"`, then
  `(cd /tmp && env -u MISE_CONFIG_DIR XDG_CONFIG_HOME="$L" MISE_ENV=linux mise lock --global --platform linux-x64 <tools>)`
  and the same with `MISE_ENV=windows … --platform windows-x64` for tools that install on Windows.
  `check-invariants.sh` verifies coverage.
- pueued: `systemctl --user cat dev.mise.pueued.service` has no `Environment=MISE_ENV=` line;
  `~/.config/mise/miserc.toml` has the right `env = [...]`; `systemctl --user is-active dev.mise.pueued`
  prints `active`.
- python-env: `mise run python-env && wpy -c "import textual, click, rich, httpx, pydantic, typer, polars, duckdb; print('ok')"`.
  A second run reuses the same generation (same path in "locked environment ready at ..."); `mise run python-env --rebuild`
  rebuilds from the committed lock. The env is built on `mise which python`. Both OSes use `scripts/tool-env.py` and
  `environments/python/uv.lock`; `python3 scripts/tool-env.py status` (exit 0 ok, 1 unpublished, 2 cleanup available)
  is the health row. Run `python3 scripts/test-tool-env.py` for failure recovery and
  `python3 scripts/test-tool-env-real.py` for scratch installs and TypeScript initialization. Never run `--clean` on a
  real host for a test: it deletes rollback generations and prunes runtimes.
- Fonts: `fc-list | grep -i 'jetbrainsmono nerd font mono' | wc -l` is 6 on native Linux hosts, 0 on
  WSL. Windows: 6 `JetBrainsMonoNerdFontMono-*.ttf` under
  `$env:LOCALAPPDATA\Microsoft\Windows\Fonts`.
- Misc after `wsa`: `tldr tar | head -1` prints a page (tealdeer cache seeded); `man ls | head` is
  bat-coloured; `ssh -G <host> | grep -iE 'serveralive|tcpkeepalive|connecttimeout'` shows 30/3/yes/10.
- `winterop` (after editing it): on WSL `winterop selftest` prints `selftest: PASS`; `winterop clip
  set X` then `clip get` round-trips. shellcheck and LF+0755 are covered by `check-invariants.sh`.
- Weekly `version-bumps.yml` PR: bumping a STRING pin drops its same-line and preceding comment;
  a TABLE pin's `.version` keeps both. Re-add comments that carried real information (asset-pattern
  rationale, glibc-floor note).

## Dotfiles

- `mise dot status` (`wss`) lists each entry with `applied`/`differs`/`missing`; `mise dot diff`
  (`wsd`) shows pending changes.
- **Never run `mise dot apply`/`mise bootstrap` against the real `$HOME` from an agent.** Use a
  scratch home: `SCRATCH=$(mktemp -d) && HOME="$SCRATCH" MISE_ENV=<set> mise dot apply --force --yes -- "<target>"`,
  inspect `$SCRATCH`, then `rm -rf "$SCRATCH"`. `--force` is needed when the target is an existing
  file (the single-entry form of `--force-dotfiles`). mise falls back to the account home's
  `~/.config/mise` when the scratch `HOME` has none, so from a worktree it silently renders the wrong
  checkout; `scripts/check-templates.sh` (`make_home`/`in_home`) shows the working pattern, or just
  run it. It renders every template individually for both token sets, syntax-checks, then
  bulk-applies; clean output ends `all rendered templates pass under every MISE_ENV set (linux windows)`.
- fastfetch finds `~/.config/fastfetch` through the passwd home, not `$HOME`: in a scratch home also set
  `XDG_CONFIG_HOME="$SCRATCH/.config"`, or it silently prints its default layout.
## Windows (`bootstrap.ps1`)

- Parse check under 5.1, the floor (no ternary, `??` or `&&`): copy the file to `%TEMP%\bs.ps1`, then
  `powershell.exe -NoProfile -Command 'Set-Location $env:USERPROFILE; $e=$null; [void][System.Management.Automation.Language.Parser]::ParseFile("$env:TEMP\bs.ps1",[ref]$null,[ref]$e); if($e){$e|%{$_.ToString()}; exit 1}else{"parse OK"}'`.
  A bare `ParseFile(...,[ref]$null)` prints ok even on errors. `mise run lint` checks the BOM and
  `${name}:` braces.
- Offline tests: each `scripts/test-*.ps1` runs under 5.1 and pwsh in the `windows-http` CI job, and
  PSScriptAnalyzer covers them in the `powershell` job. They load functions from the script's AST;
  those that reach `mise`, `winget`, the registry or the User environment stub them and refuse to run
  unless the stub is what would be called.

  | Test | Covers |
  |---|---|
  | `test-curl.ps1` | `Invoke-CurlRequest` |
  | `test-config-local.ps1` | `Set-ConfigLocalVar`, `Invoke-EnsureConfigLocal` |
  | `test-ssh-launchers.ps1` | SSH host parsing, the WT fragment, the Warp Tab Configs |
  | `test-mise-env.ps1` | `miserc.toml`; `Install-Mise` (rename-aside, keep-old, sha mismatch); the `config.windows.toml` guard; `-C` pinning; locked-environment delegation |
  | `test-winget-apps.ps1` | `Install-WingetApps` (`mise bootstrap --only packages`, pinned `-C`) and `Install-SshfsWin` (presence by `winget list`, no `--silent`, the UAC warning, `-SkipElevated`, exit codes) |
  | `test-python-fonts.ps1` | `Invoke-InstallNerdFonts` and `install-nerd-fonts.ps1` on fake TTFs (the Python env is `scripts/test-tool-env*.py`) |
  | `test-claude-settings-merge.ps1` | `claude-settings-merge.ps1` against the real seed and enforced files (an enforced hook event keeping another tool's live hooks, non-ASCII, bad JSON, no jq), `Invoke-ClaudeSettingsMerge`, the post-tools wiring |
- From WSL interop: copy `bootstrap.ps1`, `scripts/*.ps1` and `environments/` under
  `%TEMP%` (keep the `scripts\` layout: tests find the repo as their parent dir), `cd` to
  `%USERPROFILE%` and run each with `-NoProfile -ExecutionPolicy Bypass -File` under `powershell.exe`
  and `%LOCALAPPDATA%\Microsoft\WindowsApps\pwsh.exe`. powershell.exe 5.1 needs the Machine
  PSModulePath (`PSModulePath="$(powershell.exe -NoProfile -Command
  "[Environment]::GetEnvironmentVariable('PSModulePath','Machine')" | tr -d '\r')"
  WSLENV=PSModulePath/w powershell.exe ...`): the inherited pwsh 7 path makes 5.1 report
  "Get-FileHash is not recognized" (a false failure; CI is unaffected).
  Tests that need no `PSModulePath` run straight from `$(wslpath -w scripts/test-x.ps1)`. The
  WindowsApps `pwsh.exe` alias won't start from WSL; use `powershell.exe -NoProfile -Command "& pwsh
  -NoProfile -ExecutionPolicy Bypass -File '<path>' 2>&1 | Out-String -Width 300"`. PSScriptAnalyzer
  isn't installed on the laptop: in pwsh, `Save-PSResource -Name PSScriptAnalyzer -Path <%TEMP% dir>
  -TrustRepository`, prepend that dir to `$env:PSModulePath`, run `scripts/check-ps.ps1`, delete it.
- Live checks (the user runs `.\bootstrap.ps1`; then, in a new PowerShell window):
  - `$env:MISE_ENV` is empty and `miserc.toml` holds `env = ["windows"]`.
  - `Get-Command starship, jq, hx, nu, omp, opencode, DevToys.CLI, gh` resolve under
    `%LOCALAPPDATA%\mise\shims` (gh may be a machine-wide install).
  - `mise doctor` says `activated: yes` and `shims_on_path: yes`; `mise dot status` lists nothing
    unapplied; `mise bootstrap status` is clean.
  - `mise bootstrap packages status` lists the eight `config.windows.toml` apps as installed, and `winget --info` prints no settings warning.
  - `wpy -c "import sys, textual; print(sys.version)"` prints the `tools.python` version; there are six
    `JetBrainsMonoNerdFontMono-*.ttf` under `%LOCALAPPDATA%\Microsoft\Windows\Fonts`.
  - Windows Terminal opens Nushell, and so does Warp's `Nushell (compatibility)` tab.
  - The run installed no app that was present (no second DevToys or Zed); a second run reports
    "already installed"/"present" throughout.
  - Only a live host shows: a `$MiseVersion` bump with a Nushell tab open (`mise.exe` renamed to
    `*.old`), SSHFS-Win's UAC prompt(s) on a fresh host, Zed installing per-user from its
    machine-scope-only installer despite winget's user-scope preference, and a font bump replacing a loaded TTF.

## Claude settings merge

- `scripts/test-claude-settings-merge.sh` (in lint): the merge and its jq filter against the real seed and
  enforced files, writing a throwaway `CLAUDE_SETTINGS_MERGE_DEST`.
- To see what a merge would do to a real file: copy `~/.claude/settings.json` to a scratch path, run
  `CLAUDE_SETTINGS_MERGE_DEST=<copy> bash scripts/lib/claude-settings-merge.sh`, and diff the two with `jq -S`.
- Windows: `powershell -File scripts/test-claude-settings-merge.ps1` (from WSL, by the script's
  `\\wsl.localhost\<distro>\...` path, run from a `/mnt/c` directory).

## Kiri

- `scripts/test-kiri.sh` (in lint): the wrapper and `tasks/kiri` against a stand-in CLI in a scratch `HOME`.
- Windows: `powershell -File scripts/test-kiri.ps1` and the same under `pwsh` (from WSL: the script's
  `\\wsl.localhost\<distro>\...` path works). It never runs msiexec or reaches `%LOCALAPPDATA%\Kiri`.
- The wrapper against the real engine, without touching the real state file:
  `XDG_STATE_HOME=$(mktemp -d) dotfiles/local/bin/kiri-docker version` (Server: Kiri).
- Not covered by a test: the real MSI's silent install and Kiri's first-run window. Check on a host without Kiri.
- Engine experiments use throwaway names (`kirimig-*`) and remove them by name; never `docker system prune`.

## Lingering and clipboard tools

- `scripts/test-bootstrap.sh` G1-G16 (in lint): `enable_user_lingering` against a stub `loginctl`/`sudo`
  (`WORKSTATION_SYSTEMD_DIR`, `WORKSTATION_LINGER_TIMEOUT=1`), and `tasks/linger`. Never the real logind.
- `scripts/test-hx-build.sh` (in lint): `hx-build`'s choice of build and its rewritten compiler references, against
  stand-in cmake/meson/make. helix itself has no headless mode: drive `hx` in a pty with a scratch `XDG_CONFIG_HOME`.
- `scripts/test-clipboard.sh` (in lint): every branch of `tasks/clipboard` against fake sudo/rpm and
  `WORKSTATION_SHARE` / `WORKSTATION_OS_RELEASE` fixtures.
- Read-only on a real host: `loginctl show-user "$USER" -p Linger --value`; `mise run linger` and
  `mise run clipboard` change nothing where lingering is on and on WSL or a headless host.
- Not covered by a test: a real `enable-linger` (polkit's answer differs per host and systemd version; check on an
  EL8 host, systemd 239, as a user without sudo), and a real `dnf install` on a Fedora or EL desktop. Never
  `disable-linger` on a host in use to test it: its user services stop at the next logout.

## Docker Engine

- `scripts/test-docker-engine.sh` (in lint): every branch of `tasks/docker-engine` against fakes; sudo only logs.
- The key parser against the real key, no root: download `https://download.docker.com/linux/rhel/gpg` and run the
  task's `gpg --show-keys --with-colons | awk` line on it: `060A61C51B558A7F742B77AAC52FEB6B621E9F35 keys=1`.
- Not covered by a test: a real install. Check on a non-WSL EL8 and EL9 host with sudo (`mise run docker-engine`,
  then `docker run --rm hello-world` after a new login); never on a WSL distro.

## herdr-core

- Never the real core for a test: a scratch session in a short path (the socket path limit is 107 bytes):
  `T=/tmp/hct; mkdir -p $T/{run,state,config,bin}; chmod 700 $T/run; cp "$(mise where http:herdr-core)/herdr-core" $T/bin/;
  ln -s herdr-core $T/bin/hc`, then every command under
  `XDG_RUNTIME_DIR=$T/run XDG_STATE_HOME=$T/state XDG_CONFIG_HOME=$T/config HC_SESSION=t PATH=$T/bin:$PATH`
  (a custom runtime dir keeps it off systemd). Stop it with `hc server stop` when done.
- `hcs`: `hcs ws1 /usr` under a pty (Python's `pty.fork`), type `pwd`, send `\x1c` (ctrl+\): exit 0 and
  `[detached from ws1]`; again: the earlier output is replayed (`--history`). `hc ls` then lists `ws1`. A missing
  name is `hc get nope` exit 3; a taken one `hc run --name` exit 1 (`name_taken`), which `hcs` relies on.
- Passthrough: `printf '\033]52;c;aGVsbG8=\a'` in an attached shell must reach the pty's reader byte for byte
  (OSC 7, 2 and 777 too).
- `tasks/herdr-core`: run it with a scratch `HOME` and a stub `mise` whose `where` prints the real install dir
  (fresh copy and `hc` link; a second run says up to date; a link at the destination is left alone).
- Windows: `powershell -File scripts/test-herdr-app.ps1` (file:// fixtures, throwaway folders, `-NoPath`).
- On a host after `ws update`: `mise run health` shows the herdr-core row; `ssh -t <host> hcs main`, detach,
  reconnect lands in the same shell; in WezTerm the footer reads `<host> · hc:main` and Ctrl+Shift+T opens a
  shell of its own there.

## zellij

Not installed while its pins are commented out in `config.linux.toml`; these apply where it is.


- `copy_command` must stay unset (OSC 52 is the only clipboard path over SSH). Verify by yanking in a
  remote pane and pasting locally; zellij reads config at session creation, so `zellij kill-session main`
  first. `check_zellij_config` covers the theme name, KDL comments, `web_server`, tab-bar alias and
  `zellij setup --check`.
- zjstatus: loads from mise's install dir. Headless check: start a throwaway background session with
  the tracked config (`ZELLIJ_CONFIG_DIR=<temp copy of dotfiles/config/zellij> zellij attach
  --create-background <name>`), judge by zellij's log, not `dump-layout`
  (`grep -E "Loaded plugin|No such file" /tmp/zellij-$UID/zellij-log/zellij.log` must show
  `Loaded plugin '…/github-dj95-zjstatus/latest/zjstatus.wasm'`), then `zellij kill-session <name>`.
  On a host: `wsa`, `zellij kill-session main`, reattach, press `y` at the permission prompt.

## Warp (the primary Windows terminal)

After `bootstrap.ps1` and the dotfiles apply, restart Warp, then:
- It opens into AlmaLinux-9 (WSL zsh) with Catppuccin Mocha and JetBrainsMono NFM; the `+` menu lists
  exactly `WSL: AlmaLinux-9`, `Windows PowerShell`, `Nushell (compatibility)`. A hand-made Tab Config
  (name not starting `workstation-`) survives a bootstrap re-run; `workstation-*.toml` are rewritten.
- `mise dot status` drift on `settings.toml` after using Warp's Settings panel is expected; re-capture
  with `wsr`. Nushell in Warp is knowingly degraded (unsupported-shell banner); its home is WT.
- **Guard probe, run first:** in a Warp WSL tab, `echo $TERM_PROGRAM; env | grep -iE 'WARP|TERM_PROGRAM'; echo "$WSLENV"`.
  The probe, not documentation, is the source of truth.
  - `WarpTerminal` printed: guards are live. No starship prompt, no fzf Ctrl-T/Ctrl-R, no atuin
    Ctrl-R, no fzf-tab menu, but zsh-autosuggestions, syntax-highlighting, you-should-use and
    history-substring-search must all still work. If one is dead, a guard's `fi` was widened
    (`check_warp_guards` should have caught it).
  - Empty: the guards never fire. Fallback ladder, cheapest first: (a) widen the guard predicate to a
    `WARP_*` variable that does cross; (b) put the value in the launch command,
    `new_session_shell_override = { custom = "wsl.exe --distribution AlmaLinux-9 --cd ~ -- env TERM_PROGRAM=WarpTerminal zsh -l" }`
    (a config change; get sign-off); (c) drop the guards rather than ship dead code. Setting a
    user-scope `WSLENV` is not on the ladder: Warp overwrites rather than merges it
    (warpdotdev/Warp#6241).

## Windows Terminal (the compatibility path; must stay fully working)

After `bootstrap.ps1` and the dotfiles apply, restart WT, then:
- Catppuccin Mocha chrome and scheme, JetBrainsMono NFM 10.5, bar cursor. CTRL+SHIFT+T lands in
  Nushell. The dropdown lists local profiles plus one `SSH: <alias>` per concrete `Host` in
  `%USERPROFILE%\.ssh\config.local`, with no zellij-less duplicate (built-in `Windows.Terminal.SSH`
  stays disabled); an alias lands in that host's zellij `main` session.
- alt+shift+d / alt+shift+r split, alt+shift+arrows move focus, ctrl+shift+z zooms.
- A hand-made profile in `settings.json` and a foreign fragment (`Fragments\other-app\x.json`) both
  survive a bootstrap re-run; `Fragments\workstation\hosts.json` is rewritten (removed when
  config.local has no hosts). Offline: `scripts/test-ssh-launchers.ps1`.
- In a WSL tab, starship renders, atuin Ctrl-R works and fzf-tab completes. This is the regression
  check for the Warp guards: WT must behave as before Warp returned. A remote zellij pane shows
  exactly one OSC 133 prompt-zone set.
- Marks: `true` then `false` gives two coloured scrollbar marks; ctrl+up/down jump between prompts;
  alt+shift+d reopens the same WSL dir. alt+shift+b broadcasts to all panes.
- alt+shift+s lists the 7 "Snippet: …" entries and inserts without executing (if stable WT lacks
  `showSuggestions`, drop the action and its README row).
- Taskbar progress shows during `mise run lint` in a WSL tab and clears at the next prompt (needs
  Windows "Show animations"). `$env:WT_SESSION` is non-empty in pwsh; scroll a long output to confirm
  the effective historySize (record the real ceiling in CLAUDE.md if WT clamps below 100000).

## WezTerm (nightly; `WEZTERM_CONFIG_FILE` loads the checkout's `wezterm.lua`)

- Layout: `wezterm.lua` is the entry file; it prepends its own folder to `package.path`
  (WezTerm searches only `~/.config/wezterm` and `~/.wezterm`, config/src/lua.rs) and
  applies the modules beside it in order. WezTerm watches every `require`d file, so a module
  save reloads. A refactor that should change nothing: dump the returned config under the
  lint's stand-in before and after (same tables, same event names), and diff `show-keys`
  with `user-defined-N` masked (callback numbers follow creation order).
- Lint: `check_wezterm_config` runs the config and its handlers (footer, notices, tab marks,
  cheatsheet, quick selects, new tabs and splits, host aliases) under LuaJIT with a stand-in
  `wezterm` module; a new `wezterm.*` call or Pane method needs a stand-in there. It fails on
  a `.lua` beside `wezterm.lua` that nothing requires.
  `check_wezterm_term` compiles the terminfo; `scripts/test-term-fallback.sh` runs the rc
  fallbacks and `scripts/test-shell-marks.sh` the OSC 133/7/9/2 block (and bash's zellij
  tab-name hook keeping `$?`), under bash and zsh.
- Against the real nightly, from WSL (no GUI): copy the config to a Windows path, then
  `cd /mnt/c && <LOCALAPPDATA>/workstation/wezterm/current/wezterm.exe --config-file '<win path>' show-keys`.
  It exits 0 and prints the default keys even when the config fails to load (an unknown field
  included: `config_builder` turns it into an error), so check that a custom binding is listed
  (`ALT | CTRL l -> ShowLauncherArgs`) and that `SHIFT | CTRL LeftArrow` is not. Callbacks print
  as `EmitEvent("user-defined-N")`. `scripts/test-wezterm-config.ps1 -WezTerm <exe>` does this.
- Installer: `scripts/test-wezterm-nightly.ps1` under `powershell.exe` and pwsh, from a copy under
  `%TEMP%` (a UNC cwd breaks junction cleanup) with `dotfiles/config/wezterm` beside `scripts/`;
  its toast-id and environment keys (`-ToastKey`, `-EnvKey`) are throwaway HKCU paths. Never run
  it with the defaults from an agent: it writes the real User PATH and `WEZTERM_CONFIG_FILE`.
  A process started through a junction reports the junction path (Get-Process, CIM), so the
  in-use check opens each `.exe`/`.dll` for writing instead (a loaded image refuses); renaming
  the directory doesn't tell (it succeeds). The nightly zip's top folder is
  `WezTerm-windows-<version>`, and WezTerm re-uploads the same commit's build daily.
  The fake builds can't run, so the tests pass `-NoConfigCheck` except in the config-check
  cases; the check's pass path needs a real build: run the installer from a `%TEMP%` copy of
  `scripts/` and `dotfiles/config/wezterm` with throwaway `-Root`/`-ShortcutDir`/`-DataDir`
  and keys, over a fake older install (a `current` junction, `current.version` = `old`):
  this config installs; one with an unknown field is refused and `rejected.sha256` written.
- Source-checked on the nightly (e2a98e1b): a spawn's `cwd = '~'` reaches `wsl.exe --cd ~` as is
  (no Windows-side expansion), and a split or `SpawnTab` inherits the pane's cwd only within its
  domain; `wsl.exe --cd <missing dir>` prints an error and starts in `/`. A close with
  confirm asks unless the `mux-is-process-stateful` hook returns false, or (with no hook) every
  exe name in the pane's process tree is in `skip_close_confirmation_for_processes_named`. A
  middle-click on a tab always confirms, and `AlwaysPrompt` runs the same check for the window,
  so the hook returning false is the only way a middle-click closes without asking.
- A spawn can't change TERM: `apply_cmd_defaults` (config/src/config.rs) sets `config.term`
  after the spawn's `set_environment_variables`, so an ssh WezTerm starts always sends
  TERM=wezterm; `domains.ssh_launch`/`ssh_again` check on the host instead. On a host without
  the entry, a login zsh with TERM=wezterm echoes Backspace as a space (a pty probe with
  `HOME` pointing away from `~/.terminfo` reproduces it; with the check it's `\b...`).
- On a host after a full bootstrap: `infocmp wezterm | head -1` exits 0; in a WezTerm WSL tab
  `echo $TERM` prints `wezterm`, `sudo env | grep ^TERM=` prints `xterm-256color`, and `ls` is
  coloured. Nushell and PowerShell tabs show `xterm-256color`. `mise run health`'s wezterm rows
  cover the entry and, from WSL, the Windows nightly, Start Menu shortcut, toast id,
  `%APPDATA%\wezterm`, `WEZTERM_CONFIG_FILE` and PATH entry (via `winterop`).
- GUI-only (no headless check): the footer, tab colours/marks, notices, toasts, Ctrl+click and
  file links, Ctrl+triple-click, the + button's three clicks, the close prompt (Ctrl+Shift+W
  on an idle Nushell tab asks). In a launcher SSH tab: the host's
  colour and name, `hc:main` in a wide footer, Ctrl+Shift+F5 after `exit`, and `ll` then
  Ctrl+click on a file (helix opens over ssh), and Ctrl+Shift+T / Alt+Shift+D open another
  ssh to the host, while Ctrl+Alt+T opens Nushell locally in ssh's directory. In a WSL tab: `ssh` to a host (also one without this setup), and the tab
  and footer name it, then Ctrl+Shift+T opens WSL in `~`; after `exit` the tab is the
  distro again. Ctrl+Shift+P lists "Split pane down / right"; a palette pick no longer logs
  "Error while saving recents". A WSL tab at rest is its distro's colour (AlmaLinux-9: sky),
  not mauve; the previously active tab is underlined and Alt+0 returns to it.

## ws (palette, reconcile, workspaces)

- `bash scripts/test-ws.sh` (lint runs it): unit tests on scratch-home fixtures, one end-to-end run
  against the real mise in a scratch `HOME` (its own global config with the pre/post-dotfiles
  hooks), pty runs of the real fzf pickers, and the zsh/bash wrappers. `WS_STATE_DIR`,
  `WS_CONFIG_DIR` and `WS_REPO` redirect every path ws writes; tests set all three. The suite is
  `tests/ws`. The tests that run a command need a binary: `WS_BIN=$PWD/crates/target/debug/ws` (or
  a released one); the notice's (`test_shim.py`) also take `WS_RELEASED_0200` and
  `WS_RELEASED_0118`, scratch copies of those releases checked by SHA-256; without them they are
  skipped and counted, and `ws-ci.yml` runs them all. Every test is closed off by
  `helpers.Scratch` (scratch working directory, a PATH of its own programs, failing stand-ins for
  the tools ws may start, the system's directories, no tool or session settings); a test that runs
  a machine tool on purpose links it in with `Scratch.real`. Start every probe made by hand the
  same way, from a scratch working directory as well as a scratch `HOME`: an agent's shell starts
  in the live checkout. A fixture that
  puts the binary at a pointer path writes a script that starts it, never a link to it (a later
  stand-in written through the link overwrites the binary).
- The palette, its previews, dispatch and `ws health` (native from 0.1.14) without a terminal:
  `crates/ws/tests/phase2.rs` (`support/palette_cases.rs`: both implementations, case by case) and
  `tests/palette.rs` (refusals, picker answers, preview paths, who asks). `World::person(picks,
  typed)` puts a stand-in picker (`wsfake` as `fzf`, answering each call from `fzf.pick`, recording
  the rows offered and what the preview command printed for the pick) and only the world's own
  programs on PATH; the binary is told a person is there by `WS_DEBUG_TTY=1` (debug builds only;
  the Python, which asks nothing from stage 2.6c, was told by three lines that answered its
  `core.interactive`). With the real fzf on a pty:
  `tests/ws/test_fzf.py` (`Isolated`: scratch home, checkout, state, config, cwd and
  TMPDIR; PATH is the stand-ins, fzf and `/usr/bin:/bin`; the session is closed by the test,
  never by typing).
- Against the real home, read-only: `WS_STATE_DIR=$(mktemp -d) ~/.local/bin/ws reconcile --list`
  (a fresh state dir: every difference reads `?`, nothing is written to the real state).
  `ws actions` lists every action with the exact command; `ws open --list` the workspaces found.
- Nushell's `ws`: `scripts/test-config-nu.sh` with the pinned nu on PATH (CI's templates job; locally,
  unpack `nu-0.113.1-x86_64-unknown-linux-musl.tar.gz` into a temp dir), and `WS_BIN` for its
  checks of the dotfile commands (`ws-ci.yml` runs it that way). An interactive nu under a pty
  waits for a reply to its cursor query (`ESC[6n`): answer `ESC[5;1R` or it reads no input.
- PowerShell's `ws`: render the profile into a scratch home (`MISE_ENV=windows`, as
  check-templates.sh does), copy it under `%TEMP%`, and parse it with `powershell.exe` (the
  Windows section's recipe). On Windows itself, run `ws.exe help`/`actions`/`reconcile --list`
  (`%LOCALAPPDATA%\workstation\bin`) with `WS_STATE_DIR` set to a temp dir.
- A layout with startup commands: `ws::workspace::layout::inject` (`crates/ws/src/workspace/layout.rs`;
  the Python's `wslib.workspace.inject()` went at stage 2.4c, its module at 2.6c) on `~/.config/zellij/layouts/dev.kdl`, then
  `zellij attach --create-background <throwaway> options --default-layout <file>`; `action dump-layout`
  shows the `cwd` and the commands; kill and delete the session after.

## Deploying a ws release (the read-only preflight)

Before each host's ordinary update (`mise run update`, `mise run update-windows`), and again
immediately before it starts:
- **No unfinished dotfile operation:** `mise -C ~ dot history --pending` says "no history
  checkpoints recorded", there is no `operation.json` (`~/.local/state/mise/history/`, Windows
  also `%LOCALAPPDATA%\mise\history\`), and `mise -C ~ dot status` is up to date.
- **The tree and its records:** the tree is at the pin being replaced, and the WSL checkout's
  local changes equal their backup; the backup sets, the registry, `config.local.toml` and the
  shell history are noted.
- **No mise operation under way** (the owner's decision on #246, 2026-12-16):
  - a long-running program started through a mise shim (`mise x -- <program>`: an open
    Nushell, a language server, an MCP client) is a running tool, not a blocker;
  - stop if any other mise process is running (an install, `run`, `dot`, `bootstrap`, `use`,
    `upgrade` …), or if one cannot be classified with confidence (its command line unreadable);
  - never end an unrelated process to clear the way.

  Windows: `Get-CimInstance Win32_Process -Filter "Name = 'mise.exe'"`; only command lines
  matching `^"?mise(\.exe)?"? x -- ` are allowed, and an unreadable (`$null`) command line counts
  as not allowed. Linux: `ps -eo args=`, none whose first word ends in `/mise` or is `mise`.

Anything unexpected stops the deployment and is reported.

## mise 2026.9.9 behaviour this setup relies on

Verified against the installed binary in a scratch `HOME` (2026-09-29 simplification; the design
and plans are in git history before this section). Re-check one before relying on it after a mise bump.
- `miserc.toml`'s `env = [...]` selects the config set from any cwd, and for shims run under `env -i`
  (the pueued unit). An exported `MISE_ENV`, even an empty one, overrides it. `auto_env` is read from
  `miserc.toml` only (not `config.toml [settings]`); it's pinned `false` because the default flips in 2027.6.0.
- Tasks in the global config: `{{ config_root }}` is `$HOME`, hence `dir = "{{ xdg_config_home }}/mise"`.
  A task that `depends` on one defined only in a token-gated file fails with `task not found` where
  that file doesn't load. File tasks get `MISE_TASK_DIR`/`MISE_TASK_NAME`.
- Bootstrap hook names: `pre/post-packages`, `pre/post-repos`, `pre/post-dotfiles`, `pre/post-defaults`,
  `pre/post-user`, `pre/post-tools`, `final`. `post-packages` runs before dotfiles and tools, so a step
  that needs a mise tool goes in `post-tools` or `final`.
- Removing a `[dotfiles]` entry doesn't delete the file it deployed.
- A `[bootstrap.services.<name>]` table in `config.local.toml` replaces the declared one; fields
  don't merge. Measured 2026-11-08: `enabled = false` alone loses `scope = "user"` and reads as a
  system unit (`unknown service:<name> unit not found`). The whole table with `enabled = false`
  and `state = "stopped"` gives `create user-service:<name> … stopped (not at login)`.

## Claude Code mods

- Tests: `claude plugin test .claude/skills/<mod>`; `claude plugin validate --strict` lists
  what a mod hooks and calls. Lint runs both on a copy (`check_claude_mods`).
- Types: the API's declarations are written beside a mod only when an interactive session loads it
  (`--plugin-dir`), as `.claude-plugin/types/` plus a `tsconfig.json` (git-ignored here); then
  `tsc -p <mod>`. Without them, type-check with the tsconfig in the header of the
  `plugin-authoring` skill's `types/claude-code.d.ts`, kept outside the mod folder.
- Headless: `claude -p "/ship"` in the checkout (or with `--plugin-dir .claude/skills/workstation-ship`) must refuse
  (origin `sdk`). Lint-fold end to end: `claude -p "<run bash scripts/check-invariants.sh and
  repeat the tool result verbatim>" --model haiku --plugin-dir …/workstation-lint-fold
  "--allowedTools=Bash(bash scripts/check-invariants.sh)"` (the `=` keeps `--allowedTools` from
  swallowing the prompt); the session's JSONL keeps the whole run in `toolUseResult.stdout`.
- The band: `COLORTERM=truecolor TERM=xterm-256color timeout 20 script -qfc "stty cols 200 rows 50;
  claude --plugin-dir …/workstation-sync" <log>`, then strip the escapes and look for `workstation `.
- Project scope: a repo's `.claude/skills/<mod>` loads as `Scope: project` with no `enabledPlugins`
  entry, but only in a trusted workspace. To check in a scratch repo, give a throwaway
  `CLAUDE_CONFIG_DIR` a `.claude.json` of `{"projects":{"<repo>":{"hasTrustDialogAccepted":true}}}`,
  then `claude plugin list` there.
