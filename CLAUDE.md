# CLAUDE.md

`workstation` provisions Linux hosts and one Windows host with mise: tools
(`[tools]`), host state (`[bootstrap.*]`, applied by `mise bootstrap`), and dotfiles (`[dotfiles]`,
`mise dot`). This checkout **is** mise's global config dir: `~/.config/mise`, or
`%USERPROFILE%\.config\mise` on Windows. User docs: `README.md`. Verification recipes:
`docs/claude/verification.md`.

## Working rules

- **Memory:** project memories go in `.claude/memory/<slug>.md` plus a one-line entry in
  `.claude/memory/MEMORY.md` (committed). Never write to `~/.claude/projects/*/memory/`
  (`memory-routing-guard.sh` denies it). Use a host-global location only when the user asks for
  cross-project scope, and say so in the reply.
- **History first:** before changing a tricky area, run `git log --oneline -- <path>` and
  `git log -p -S '<symbol>' -- <path>`. Most rules here exist because the opposite broke.
- **Docs travel with behaviour:** a user-facing change updates `README.md` in the same commit.
  Claude-internal files (`CLAUDE.md`, `docs/claude/`, `.claude/`) and version bumps don't.
- **The checkout is live config:** `mise use -g`, `mise settings set`, `mise dot add`/`wsr`, `wse` and
  `mise bootstrap` write tracked files here. Commit or revert first; `wsu`'s `git pull --ff-only`
  fails on a dirty tree.
- **Checks:** `mise run lint` (`scripts/check-invariants.sh`; CI and the pre-commit hook run it; `tasks/lint`
  checks the worktree it is run from via `scripts/lib/lint-root.sh`, mise's own checks still read the live config) and
  `bash scripts/check-templates.sh`. Add a check for any new mechanically checkable rule.
- **CI scope:** `lint.yml`'s `scope` job runs `scripts/ci-scope.sh` on the changed paths; every other job reads
  its output (`!= 'false'` under `!cancelled()`, so a failed scope job runs everything). A test that starts
  reading a new path gets that path in its scope plus a case in `scripts/test-ci-scope.sh`; an unlisted path
  runs everything. A new `scripts/test-*` must be run by `lint.yml` or `check-invariants.sh`, and a new `.ps1`
  listed in `scripts/check-ps.ps1` (`check_ci_coverage`). `scripts/test-ws.sh` runs one test class per process
  (`scripts/ws/tests/run_parallel.py`): ws tests must not share state outside their scratch homes.
- **Task names** must not collide with mise built-ins (`mise fmt` is one; ours: `mise run fmt`).
- **Real `$HOME`:** agents never run `mise dot apply`, `wsa` or a bulk `mise bootstrap` against the
  real `$HOME` or host. Render into a scratch `$HOME` (`docs/claude/verification.md`) and hand real
  applies and sudo steps to the user.

## Layout

| File | Loads on | Holds |
|---|---|---|
| `config.toml` | every host | both-OS tools (Windows-only ones carry `os = ["windows"]`), `~/.claude` and atuin dotfiles, `[vars]` |
| `config.linux.toml` | Linux | Linux toolbelt and dotfiles, dnf batch, `/etc/wsl.conf`, the `pre-packages` (EPEL/CRB) to `final` hooks, the `enable-el-repos` task, the pueued service |
| `config.windows.toml` | Windows | Windows-only dotfiles; winget GUI apps (`[bootstrap.packages]`) |
| `config.local.toml` | every host, git-ignored | per-host `[vars] name/email/sudo` and overrides |

Token sets: Linux `linux`, Windows `windows` (from `scripts/lib/mise-env.sh` and `bootstrap.ps1`).

`scripts/ws/`: `ws` (palette, `ws reconcile`, `ws open`), Python 3.11+ stdlib on mise's Python, one
program behind each shell's `ws`; `actions.toml` is the one catalogue (palette and `wsh`).

Locks: `mise.lock`, `mise.linux.lock`, plus `locks/**` sidecars. Tasks: files in `tasks/` carry logic; one-line wrappers are `[tasks]` in `config.toml`.
mise always discovers them from the real home; `MISE_CONFIG_DIR` doesn't redirect them.

## Invariants

**Provisioning**
- `bootstrap.sh` is a thin seed; its only pin is `MISE_VERSION`/`MISE_SHA256`. Tools are mise pins,
  host state is `[bootstrap.*]` tables, procedural steps are tasks in `tasks/`. Don't add install
  logic to `bootstrap.sh` or duplicate platform-specific dependency installers.
  `scripts/tool-env.py` owns the Python/LSP environments on both OSes.
- Sudo-needing tables (dnf, `[bootstrap.files]`) live only in `config.linux.toml`; without sudo
  they're skipped with `--skip packages,files` (`vars.sudo`, decided by `bootstrap.sh`). A WSL-only
  step checks `is_wsl` at run time.
- `[bootstrap.*]` and `[dotfiles]` tables merge by union across loaded files. Declare each item once,
  in the file whose token gates it.
- Hooks are `mise run <task>` (or `a ::: b`); before the tools phase `mise run --skip-tools <task>`,
  or it installs every tool before dnf (node needs dnf's libatomic). A hook name in several loaded
  files runs every one. Exception: Linux's literal `post-dotfiles` line (the chmods, then
  `mise run --skip-tools dotfiles-baseline`), each command with its own `|| true` (`sh -o errexit`).
- Both OSes keep `pre-dotfiles` (`dotfiles-snapshot[-win]`) and `post-dotfiles`
  (`dotfiles-baseline[-win]`): ws reconcile's backups and baseline (`check_bootstrap_config`
  pins them). `post-dotfiles` never fails a bootstrap. `pre-dotfiles` fails it for one reason
  only: a file the apply would overwrite couldn't be backed up (`ws baseline snapshot` exits 3,
  `cli.STOP_APPLY`; the tasks pass 3 through and turn anything else into 0, the Windows one with
  `if errorlevel 3 if not errorlevel 4`). Before mise's Python exists, or when its check can't
  run, it says `no pre-apply backup` and the apply goes ahead. `WS_BACKED_UP=1` skips it: wsa and
  reconcile set it after backing up themselves (and stopping if they can't).
- Linux-only steps hang off `config.linux.toml`'s `final` hook (vcpkg, fonts, wezterm-terminfo…):
  a full `mise bootstrap` only, never `--only dotfiles`.
- dnf installs in one batch, so one unresolvable name fails the run. Only add names verified on EL8
  and EL9; one some releases lack goes in `tasks/optional-packages`. `ShellCheck` is capitalised;
  `fswatch`, `entr` and `cockpit-networkmanager` don't resolve.
- No `[bootstrap.linux.firewall]` table: it makes `mise bootstrap plan`/`status` re-exec with sudo,
  which breaks `mise run health`. No `[bootstrap.user] login_shell` either: it needs `chsh`.
  `bootstrap.sh`'s `set_login_shell` uses `sudo usermod`, or `sss_override` + an sssd restart for a
  directory (SSSD) account (not in /etc/passwd), which `usermod`/`chsh` can't change.
- `[vars]` pins (`vcpkg_version`, `zjstatus_zellij_floor`) reach
  tasks through `#MISE env={X="{{ vars.x }}"}`.
- Node has no postinstall. `environments/lsp/package.json` + npm's generated lock own the
  language servers; TypeScript and ts-ls stay siblings. `environments/python/pyproject.toml`
  + uv's generated lock own scripting libraries. `scripts/tool-env.py` builds each generation
  in a new directory (never in place, even one missing its `.complete`), removes it if the build
  fails, and publishes launchers only after its check passes; never move a built venv. Each
  launcher is replaced atomically, the set isn't: a failed write can leave earlier launchers on
  the new generation and `current.json` on the old until a rerun. It rewrites a file only when
  its content changes, and on Windows retries a rename for at most 1 s, only for WinError 5/32:
  Check Point's on-access scan opens each file as it closes and blocks the rename.
- Both OSes run tool-env from post-tools, including routine updates. Never automatically
  prune runtimes: old generations can still use them. `mise-install.sh`'s disk check, when short of room, prunes superseded
  versions of every tool but node, python and uv (`free_superseded`). The one other cleanup is the explicit
  `tool-env --clean` (sync, delete non-published generations, then `mise prune` only if every
  deletion succeeded; otherwise exit 1). `tool-env.py status` is health's "dependency envs" row.
  Windows update also calls bootstrap's `-MaintenanceOnly` path for fonts and user
  integrations, without app installs or prompts.
- Never hand-edit `mise*.lock` or `locks/**`. Regenerate them with `mise lock` (recipe:
  `docs/claude/verification.md`). `config.toml` sets `locked = true`: installs never rewrite locks
  (each OS's mise mangles the other's entries; a dirty tree breaks `wsu`). Lock-file-off installs
  pass `MISE_LOCKED=0`.
- `tasks/verify-tools` (the `post-tools` hook) checks every mise-installed ELF runs on this host;
  `disk-budget.yml` checks them against EL8's glibc 2.28. Fix: a musl `github:` asset, else `conda:`.
- vcpkg stays a task: `[bootstrap.repos]` can't shallow-clone or update. The C/C++ toolbelt
  spans dnf, mise and vcpkg on purpose; don't unify it.
- `/dev/tty` reads in `bootstrap.sh` and `tasks/bootstrap` are load-bearing under `curl | bash`.
- After `git pull`, `bootstrap.sh`, `bootstrap.ps1`, `tasks/update` and `scripts/update.ps1` re-exec
  the pulled copy of themselves (guard: `WORKSTATION_BOOTSTRAP_PULLED` / `WORKSTATION_UPDATE_PULLED`;
  update.ps1's `-Pulled`), so no old code runs against the new tree. Keep the pull before anything a change could affect.
- systemd lingering is one function, `bootstrap.sh`'s `enable_user_lingering`, with two callers: `main()` (after
  `resolve_system_steps`, before `apply`, not under `SYSTEM=yes`) and `tasks/linger` on the `final` hook, which is how
  `mise run update` reaches it (`WORKSTATION_LINGER_CHECKED` stops a repeat in one run). It never prompts
  (`loginctl --no-ask-password`, then `sudo -n`, each under `timeout`), believes only the `Linger` property read back,
  and returns 0 on every path. Never a unit or timer for it, never logind, polkit, sudoers or `KillUserProcesses`
  (`check_linger_clipboard`). herdr-core tries to enable lingering itself; pueued and ws-agent serve need it too.
- `tasks/clipboard` (`post-packages`): `wl-clipboard` where a Wayland session file is installed, `xclip` where an X11
  one is (`/usr/share/{wayland-sessions,xsessions}/*.desktop`, or a live `XDG_SESSION_TYPE`; never `DISPLAY`, which
  `ssh -X` sets on a server). Nothing on a headless host or WSL; `[vars] clipboard = "yes"|"no"` overrides. Never
  names in the dnf batch (EL8 has no `wl-clipboard`; the batch loads on servers and WSL), never a new repository,
  `strict=0`, exit 0. helix, nvim and zsh stay on OSC 52 whatever is installed; herdr-core has no native clipboard
  code (OSC 52 passthrough), the herdr TUI uses the native tools only in a local session.
  Tests: `scripts/test-clipboard.sh` (lint), `test-bootstrap.sh` G1-G16; never the real logind or dnf.
- WSL detection is `bootstrap.sh`'s `is_wsl()`; tasks reach it (and `config_get`) via `scripts/lib/bootstrap-fn.sh`.

**`MISE_ENV` and sudo**
- One catalogue for every host; the full toolbelt, including specialist tools, installs by default.
  Only cht.sh (its site's outages) stays lazy;
  `check_tool_environments` refuses any other `lazy = true`.
  `scripts/lib/mise-env.sh --write` writes the git-ignored
  `miserc.toml` (`env = ["linux"]`); `bootstrap.ps1` writes `["windows"]`. Every mise process reads it;
  nothing exports `MISE_ENV` (`bootstrap.sh`, `bootstrap.ps1` and `tasks/update` unset it; CI and
  `check-templates.sh` may pin one). `check_layout` holds the three-file, OS-token layout.
- `vars.sudo` (`config.local.toml`) is written only by `bootstrap.sh`; missing means yes.
- Every `ws*` command and `bootstrap.ps1` pin `mise -C` to the home directory. mise finds its config by walking up from
  the cwd, so an unpinned run from `/mnt/c/...` manages the wrong checkout. `wsa` (`ws apply`) also refuses unless
  `mise dot status --json`'s `.files[0].origin.config_root` is the pinned root (unknown proceeds).

**Dotfiles**
- `template` for the `.tera` sources, `copy` for everything else, never `symlink`/`symlink-each`
  (a directory symlink replaces the whole directory, deleting unmanaged files).
- A file a tool writes itself gets an edit entry (`line`, or a `block` from a `tera` source), not
  `copy` (it refuses to overwrite). mise 2026.9.9 has no `merge`; lint refuses it.
- One undefined variable or failing `exec()` in any template aborts the whole apply, so guard every
  `vars.*` with `is defined` or `default()`.
- Directory `copy` entries keep `exclude = [".vendor", ".gitkeep"]`. `copy` on a directory leaves
  unmanaged files in it alone.
- Deployed files are copies, so a live edit under `$HOME` doesn't reach the repo on its own:
  - `wsr` (`mise dot add --changed`) records file entries but skips directory entries.
  - For a directory entry, `mise dot add <the directory>` replaces (doesn't merge) the source.
  - `mise dot apply` silently overwrites edits that were never recorded. `wsa` checks
    `mise dot status` for drift and asks first.
- Disabling an inherited entry needs `enabled = false` **and** the `mode` again.
- A host's first apply needs `--force-dotfiles`. `bootstrap.sh` and `bootstrap.ps1` pass it only while
  `dotfiles-first-apply-done` is absent (`~/.local/state/workstation/`; Windows `%LOCALAPPDATA%\workstation\`).
- The `post-dotfiles` hook is the only thing that sets these modes:
  - `~/.ssh`, `~/.claude`: 700
  - `~/.ssh/config`: 600
  - source `dotfiles/ssh/config.tera`: 600, so mise stops reporting a mode diff
- `~/.claude/settings.json` isn't a dotfile. `scripts/lib/claude-settings-merge.sh` (Windows:
  `scripts/claude-settings-merge.ps1`, same jq filter, from the post-tools hook) merges three layers:
  `settings.seed.json` (only where a key is absent) → the live file → `settings.enforced.json`
  (always wins). Change cross-host keys in the enforced file. The filter is one file both run,
  `scripts/lib/claude-settings-merge.jq` (PowerShell 5.1 can't pass its quotes as an argument). Arrays are
  replaced wholesale, except a hook event the enforced file defines: its groups first, then the live groups
  that aren't a copy of one and whose commands don't run `~/.claude/hooks/*` or `~/.claude/notify.sh`
  (ours: an older enforced entry must not outlive its removal), so another tool's hooks stay (trail's
  `PreToolUse`). Keep our hook commands under those two paths. The enforced file still adds no hook
  event: a global command hook ships as the `workstation-orchestration` plugin.
  Tests: `scripts/test-claude-settings-merge.sh` (lint), `scripts/test-claude-settings-merge.ps1`.
- trail (`npm:@trailhq/trail-code`, the renamed graft) is opt-in per account: nothing of ours runs `trail init`.
  Once it has (`~/.claude/helpers/graft-hooks.cjs` exists, trail's own name), `tasks/claude` runs
  `scripts/lib/trail-install-record.sh`, which points `~/.trail/install.json`'s `claudeDist` at the pinned
  install: the hooks find trail by that absolute path, and mise's `trail` shim doesn't lead into the package.
  trail gives Claude Code no MCP server, so the enforced allow list has only `Bash(trail:*)`. The postinstall
  is `env -u DO_NOT_TRACK trail telemetry disable`: with the variable set that command saves nothing.
  `GRAFT_NO_STATUSLINE` and `~/.graft/` are trail's names, not leftovers. Test: `scripts/test-trail-install-record.sh` (lint).
- The status line is ccline (`github:Haleclipse/CCometixLine`, the static build on Linux): the enforced
  command is `~/.claude/ccline/ccline` with no `refreshInterval`, its config the `copy` entry
  `~/.claude/ccline/config.toml` (`check_claude_config`). Never plain `ccline`: a session whose PATH
  lacks the install directory runs mise's shim, 1.5 s of CPU a refresh against 10 ms. `tasks/claude`
  links the binary to mise's `latest`; Windows copies it (`scripts/claude-skills.nu`). `state/` beside
  it is ccline's own: never managed. No setup task and no `ccline -c` in a script: its Claude Code page rewrites `settings.json`.
  No `cmd` segment before a release carries upstream `1749ff8` (2.0.1 shares its cache across
  sessions), no `ccline mod install`, no `subagentStatusLine`.
- `/etc` files come from `configs/` via `[bootstrap.files]`. Today that is only `/etc/wsl.conf`, which
  keeps `appendWindowsPath=false` and stays LF-only (CRLF corrupts it). `[dotfiles]` owns `$HOME` only.
- helix's `config.toml` and `languages.toml` are one source for both OSes. What only Linux can run (the `space m` keys: sh,
  `hx-build`, lazygit; the gdb debugger for C and C++) sits between `# >>> linux-only` and `# <<< linux-only` lines, which
  the two Windows templates drop; that text appears nowhere else in those files (`check_helix_config`, `check-templates.sh`).
  The c and cpp debugger blocks are the same text. Test: `scripts/test-hx-build.sh` (lint).
  Its C/C++ server is clice on both OSes (`language-servers = ["clice"]`, as Zed and `workstation-lsp`); the clangd
  stanza stays, unused, for a project's `.helix/languages.toml`.
- `dotfiles/ssh/config.tera` gates SSH multiplexing out on Windows (its OpenSSH lacks it).
- zsh plugin order in `dotfiles/zshrc.tera`: fzf-tab after `compinit` → autosuggestions →
  syntax-highlighting → history-substring-search last. `bashrc.tera` carries PARITY NOTEs for what
  bash can't do.
- Only WezTerm sends `TERM=wezterm` (fallbacks: `check_wezterm_term`, `test-term-fallback.sh`).

**Windows**
- Never render Windows targets with Linux mise (`os()` is its OS).
- `bootstrap.ps1` pins only mise; CLI tools are mise tools, GUI apps winget
  `[bootstrap.packages]` (not SSHFS-Win: UAC). No User `MISE_ENV`; it stops before `mise bootstrap` unless `config.windows.toml` loads.
- Nushell runs via mise's `nu.exe` shim (`Install-Mise` renames a running `mise.exe`); `nu-init` (post-tools) writes vendor/autoload.
- PowerShell 7 (`powershell`, a mise pin in `config.toml`) runs everything but `bootstrap.ps1`'s start: Windows PowerShell 5.1 does the clone, mise and that pin (`Install-Pwsh`), then `Get-HandoverShell` runs the checkout's `bootstrap.ps1` on pwsh by its real path. The `.ps1` tasks and `update-windows` run `pwsh`; those scripts say `#Requires -Version 7.0`. `bootstrap.ps1` itself stays parseable by 5.1 (no ternary, `??` or `&&`). Still on `powershell.exe`, on purpose: BurntToast's install (a child with `PSModulePath` cleared; `notify.sh` starts 5.1 from WSL), the font logon task, Nushell's `adminpw`, and `ws-agent.cmd` where no pwsh is found.
- `scripts/test-*.ps1` test Windows (CI `windows-http`, on pwsh; `test-curl`, `test-mise-env` and `test-ws-agent-forward` on 5.1 too).
- `ssh-keygen -N`: `''` on PowerShell 7.3+, `'""'` on 5.1. Under 7.3+ the old form sets a two-character passphrase (measured on 7.7.0).
- Scripts never write WT's tracked `settings.json`: SSH launchers → a WT fragment;
  Warp's `workstation-*.toml` are runtime.
- Warp is primary; WT is compat (default terminal, Nushell).
- `TERM_PROGRAM != WarpTerminal` rc guards must never wrap a plugin `source` (`check_warp_guards`).
- `ws-agent` on Windows (`dotfiles/windows/local/bin/ws-agent{,.ps1,.cmd}` -> `~\.local\bin`) forwards to WSL:
  `wsl.exe [-d <distro> --cd <dir>] -- [env CLAUDECODE=1] ws-agent --argv-b64 <base64>`. `wsl.exe --` goes through
  the login shell and PowerShell 5.1 drops quotes for native programs, so arguments cross only as that one word
  (`agent.decode_argv`); the Git Bash script sets `MSYS_NO_PATHCONV`. Keep the bash and PowerShell copies in step
  (`test_agent_winforward.py`, `scripts/test-ws-agent-forward.ps1`).
- Windows PowerShell 5.1 whose parent isn't PowerShell (pwsh → mise → `powershell`: every post-tools task under a `wsu` typed in pwsh 7; anything started from WSL) inherits pwsh's `PSModulePath` and can't load `Get-FileHash` or `Get-AuthenticodeSignature`. A script that calls either resets it to the Machine value (`check_ps_module_path`, which skips `#Requires -Version 7` scripts): `bootstrap.ps1`.

**herdr-core (`hc`)**
- Kept shells on Linux hosts are herdr-core's (`http:herdr-core` in `config.linux.toml`, static, checksum in
  `mise.linux.lock`; `version_list_url` lets the bumper see releases). zellij, zjstatus and the herdr TUI are
  commented-out pins: their configs, `zs`/`zr`, and `ws open`'s zellij mode stay, and `check_pins` wants zellij and
  zjstatus back together or not at all.
- `tasks/herdr-core` (the `final` hook) copies mise's binary to `~/.local/bin/herdr-core` (+ an `hc` link): the core is
  a systemd user service started from that path, and `hc update` / the app's `hc machine update` rewrite it in place,
  which must never touch a mise install. An existing copy is swapped with `herdr-core update --from` (terminals keep
  running); a newer one is left alone; never a link to mise's `latest`.
- `~/.local/bin/hcs [name|--new] [dir]` is the one attach-or-start: `hc run --bg --keep --no-parent` (a taken name is
  the "already there" answer), then `hc attach --history`. The three SSH launchers run `hcs main` (WezTerm
  `domains.ssh_launch`, the WT fragment and Warp configs in `bootstrap.ps1`); WezTerm's new tab/split from an SSH tab
  runs `hcs --new` (`ssh_again(argv, true)`), a reconnect keeps `hcs main`. Change them together
  (`test-ssh-launchers.ps1`, `check_wezterm_config`).
- herdr-core draws nothing and passes OSC 52/7/2/777 through (measured); a terminal's environment is the core's, not
  the caller's, so `ws open` types an editor export and `--run` into a new shell (`workspace._open_hc`). `HC_TERMINAL_ID`
  marks "inside": no nested attach. `ws open` picks hc, then zellij (`workspace.mux`: `WS_MUX`, projects.toml `mux`);
  ws tests that fake zellij set `WS_MUX=zellij`.
- Scrollback is `history_mb` (megabytes of a terminal's memory; no setting in lines, and none in the app), read when
  a terminal starts: 2048 in both `dotfiles/config/herdr-core/config.toml` (Linux, `copy`) and the Windows template
  (`herdr_core_check` holds them equal and at least 1700). Measured on 0.1.22: 8 bytes a column a line, 1.65 KB at
  200 columns, all of it the core's resident memory; about 3,000 lines without the setting.
- Tests and experiments never use the real core: `HC_SESSION` plus scratch `XDG_RUNTIME_DIR`/`XDG_STATE_HOME`/
  `XDG_CONFIG_HOME` in a short path (the socket path limit is 107 bytes).
- Windows: `scripts/herdr-app.ps1` (post-tools) installs the Herdr app and herdr-core only when missing, from
  `releases.herdr.dev/{app,core}/latest.json` (URL under `<prefix><version>/`, SHA-256; releases aren't always
  Authenticode-signed, so no signer check), and runs nothing it downloads; both then update themselves. It also adds
  the WSL distro as the machine `wsl` (`--via "wsl.exe -d <distro> -e sh -c"`, never `--install`: the distro's hc
  is mise's) unless a machine named `wsl` or with that `--via` exists; its tests use a stand-in `.cmd` and the
  whole-script runs pass `-NoWsl`, so a real core's machines are never touched. Other machines are the app's own state. This PC's shell is herdr-core's, not the app's: the `template` dotfile `%APPDATA%\herdr-core\config.toml` sets `shell` to mise's `nu.exe` shim by absolute path (the app has no shell setting; a `space.new` with no `argv` gets the core's; `check-templates.sh`'s `herdr_core_check`). Its look is seeded, never enforced: the theme file is a `copy` dotfile, and `Set-Look` adds `theme`/`font`/`ui_font` to the app's `settings.json` (the app writes that file) only where absent; tests pass a throwaway `-ConfigDir`. The `workstation` layout and its mods are `copy` dotfiles: `tabs-timer`, `spaces-compact`, `agents-compact` and `pane-marks` are clones made in the app (the status marks are the same code in three of them: change them together); `markdown`, `zed` and `sessions` are ours (`sessions/list.py` stays Python 3.6-parseable: it runs on EL8 hosts) (`layout.clone`, `mod.clone`): never edit Herdr's shipped layouts or mods (replaced on every start), and re-clone per each mod's `.vendor` to follow a newer Herdr.

**Kiri (containers)**
- Kiri is the container engine on Windows and WSL: its window and engine on Windows (the engine in Kiri's own WSL
  distro `kiri`), reached from the WSL distro through Kiri's Windows CLI. No Docker Engine in a WSL distro, no Docker
  Desktop, no winget entry (Kiri has none). A Linux host that isn't WSL gets Docker Engine (below).
- Windows: `scripts/kiri.ps1` (post-tools `kiri-win`) installs it only when `%LOCALAPPDATA%\Kiri\kiri-win.exe` is
  missing and a WSL distro is registered: the feed `download.runkiri.com/latest-windows-<arch>.json` (`version`, `url`,
  `sha256`; the URL must be exactly `<base>/Kiri-<version>-<arch>.msi`), SHA-256 checked, then `msiexec /i ... /qn
  /norestart`. The MSI is unsigned and per-user (no UAC); it is the one hook that runs a download. Kiri updates itself.
  First-run setup is a window with no CLI: the script only reports `setup.json`'s `done`. Never enable `kiri k8s` or
  `kiri share`, never pick a development distro for the engine.
- WSL: `dotfiles/local/bin/kiri-docker` (POSIX sh) execs `%LOCALAPPDATA%\Kiri\bin\docker.exe` with `DOCKER_CONTEXT`
  defaulting to `kiri` and the Compose variables added to `WSLENV`; the path comes from cmd.exe once and is cached in
  `~/.local/state/workstation/kiri-docker`. `tasks/kiri` (`final`) links `~/.local/bin/docker -> kiri-docker` only on
  WSL, with Kiri's CLI found, no `dockerd` on PATH and nothing else at that path. Never a TCP `DOCKER_HOST`, never a
  second engine in the distro, never a socket relay of our own (`check_kiri`).
- Measured on 0.2.2: the Linux docker CLI can't use the `npipe://` context (the contexts directory may be shared with
  Windows; that changes nothing); `/mnt/c` bind mounts work, a path in another distro mounts an empty directory;
  all WSL distros share one network namespace, so a dockerd anywhere sets FORWARD policy DROP and Kiri's bridge and
  outbound traffic stops while published ports (a userspace proxy) keep working. The fix is dockerd disabled and
  `wsl --shutdown`, never a firewall rule of ours.
- Neither script migrates or removes anything: moving a Docker Engine's workloads is the person's (README: Containers).
- Tests: `scripts/test-kiri.sh` (lint; a stand-in `KIRI_DOCKER`, a scratch `HOME`, a tools-only PATH so a runner's
  dockerd isn't seen) and `scripts/test-kiri.ps1` (CI `windows-http`; file:// feed, a `.cmd` stand-in for msiexec):
  never the real install, state file or engine.

**Docker Engine (Linux hosts that aren't WSL)**
- `tasks/docker-engine` (`post-packages`, so only where the host has sudo): Docker's repository
  (`configs/docker/docker-ce.repo` -> `/etc/yum.repos.d`), the five `docker-ce` packages, `systemctl enable --now
  docker.service`, and `gpasswd -a <user> docker` (not `usermod`: SSSD accounts). Never on WSL (`is_wsl` first: a
  dockerd there breaks Kiri), never names in the dnf batch (it loads on WSL, and they don't resolve without the
  repository), never `daemon.json` or a TCP listener (`check_docker_engine`).
- Docker's release key is downloaded, its fingerprint compared with the pin in the task (exactly one key in the file),
  then written to `/etc/pki/rpm-gpg/RPM-GPG-KEY-docker-ce`; the repo file's `gpgkey` is that `file://`, so dnf imports
  nothing it fetched itself. This repo file is the one `/etc` file a task installs instead of `[bootstrap.files]`,
  because that table applies on WSL hosts too.
- sudo runs only when a step has work; everything else is one line. Skipped: `sudo = "no"`, a release that isn't
  RHEL-family, `podman-docker` present. Every outcome exits 0.
- Tests: `scripts/test-docker-engine.sh` (lint): fakes for sudo/rpm/systemctl/getent/id/curl/gpg, a stub
  `WORKSTATION_BOOTSTRAP_FN`, `WORKSTATION_ETC` and `WORKSTATION_OS_RELEASE` fixtures. Never a real install.

**zellij** (not installed: see herdr-core; these hold wherever it is)
- `copy_command` stays unset, because OSC 52 is the only clipboard path over SSH. `web_server` stays
  off. zjstatus loads from mise's install dir (`check_zellij_config`); no copy step.
- Never add `zellij-autolock` or an unmaintained plugin untested against the pinned zellij. Judge
  whether a plugin loaded from zellij's log, not `dump-layout`.

**ws (`scripts/ws`)**
- One catalogue: `actions.toml` feeds the palette and `wsh` (`ws help`) in all four shells; never
  put a cheatsheet back in an rc file (`check_ws`). ASCII only (PowerShell 5.1 consoles).
- Workflow logic lives in ws, not in the four profiles: every shell's `wsa` is one line calling
  `ws apply` (`wslib/apply.py`; `check_ws`). A profile keeps only what a child process can't do:
  change directory, fill the prompt, complete, bind keys. `ws apply` asks only when content
  would be lost (`dotfiles.at_risk`, the same rule the pre-apply backup uses); a check that
  can't run warns and applies. After a yes it re-runs the whole check (mise re-renders
  templates, so their variables count), backs up itself and stops on any change or failed
  backup. Backup sets are claimed by an exclusive `mkdir` (`-N` on a collision), never a
  check-then-create. In nu 0.113 a failing external ends the def, so config.nu's
  `ws` catches ws.py's failure, cleans up, then re-raises it (`$failed.raw`).
- The picker returns an action id; the argv comes from the catalogue or mise's task list. A `change`
  action prints its command and asks. Shell functions are inserted on the prompt, never run by ws.
- Reconcile never copies a rendered template over its `.tera` source, never `mise dot add`s a
  directory, never imports a file only the live directory has, and backs up before it overwrites.
  Without a baseline it says so instead of guessing. It never commits. A template's render is
  `mise dot diff` applied to the live file, each hunk read by its header's line counts (content
  can look like a `---` header); a patch that doesn't apply exactly is "can't render".
- The baseline store copies private files (`~/.ssh/config`): its directories 0700, its files
  0600 (`core.private_dir`, `atomic_write(..., PRIVATE)`); `baseline.secure` tightens an old one.
- A Store keeps changes (and their blobs) in memory; only `save()` writes, holding `baseline.lock`
  (flock / msvcrt) while it re-reads, merges, writes and cleans up, never across a prompt. An index
  ws can't use is never overwritten unseen: damaged is kept as `baseline.json.damaged-*` at the
  next save (blob cleanup pauses while one exists), another version or home is read-only.
- A reconcile Plan carries the fingerprints (`core.fingerprint`: sha256 + st_mode, or missing) of
  every file its Item read (live, source; a template's `.tera`, not its variables); `execute`
  refuses if any changed, and backs up the bytes it checked. (`ws apply`'s recheck, above, goes
  through mise's render, so there a template's variables count too.)
- Baselines, backups and the workspace registry are host state (`core.state_dir()`); per-host
  preferences are `~/.config/workstation/projects.toml`. Startup commands come only from there or
  `--run`, never from a project.
- `ws.py` stays parseable by EL8's python3.6 and imports `wslib` only after its version check
  (`check_ws`), so an early hook prints a message instead of a SyntaxError.
- Tests: `scripts/test-ws.sh` (lint runs it: fixtures in scratch homes, real mise and fzf when
  present); `scripts/test-config-nu.sh` covers Nushell's `ws`.
- `ws agent` (`wslib/{agent,jobs,agent_exec,agent_registry,vcs,engines,agent_sandbox,agent_checks,agent_events}.py`,
  phase 2b's `agent_{serve,sources,admit,triage,inbox,disk,ui}.py`;
  `ws-agent` in `~/.local/bin` for hooks, the agents' tools and pueue): queued headless jobs in pueue group
  `agents` (parallel 2, one per engine via `engines.slot`), one private working copy per job at the base
  recorded at `run`, a patch at the end; never a write upstream.
  - Engines (`engines.py`): Claude Code and Codex behind one interface (argv from a `Confinement`, output →
    `Outcome` ok/transient/usage_limit/auth/error with the structured report). A repository's `engines` list is
    the only set its code may reach (Codex = OpenAI: the person adds it). Transient → same session after
    15/60/240 s; usage limit → cooldown and the next allowed engine, or `waiting`.
  - The job sandbox (`agent_sandbox.wrap`, bwrap) is the read boundary: `$HOME` and `/tmp` are throwaway layers
    with the tools and the engine's own state bound back, other jobs, every registered copy and `[sandbox] hide`
    are hidden, `/mnt`, `/media`, `/home` and `/root` are blank (`BLANK`; triage's scratch also `/srv`, `/var/tmp`;
    the resolver files come back read-only, `NETWORK_FILES`: WSL's `/etc/resolv.conf` links into `/mnt/wsl`), it
    has its own PID namespace (nothing a check forks outlives it), an empty `/run/user/<uid>` (the session
    bus and editors' control sockets live there: `systemd --user` would start anything asked of it), a worktree's `.git` is read-only. The engine's own sandbox nests inside it for commands (Claude:
    `sandbox` settings; Codex: workspace-write, `--ignore-rules`). No working sandbox → no job, never phase-1
    confinement. git in a job only reads (`GIT_OPTIONAL_LOCKS=0`; ws-agent stages); the svn shim refuses server
    writes; `.claude/.cc-writes` is engine bookkeeping, never in a patch.
  - `exit.json` carries `kind`, `status`, `engine`, `checks`, `review`; job.json `engine` + `history`. State:
    closed > cancelled > a live run (`run.pid`) > exit.json (needs-you for question/blocked, waiting for a usage
    limit) > pueue. claude/codex run in their own process group (`timeout` setpgids itself): PDEATHSIG, `cancel`
    kills the group.
  - Checks (`agent_checks.py`) run by ws-agent in the job sandbox (no network unless `--network`, bounded tail,
    no engine login), with `fix_rounds` resumes; `--review E` is a fresh read-only session into review.json.
  - `thread.jsonl` holds `tell`/`answer` messages (delivered by id, after the turn) and reports; a message that
    lands while a job finishes requeues it under `queue_lock`. `interrupt` posts the message, drops an `interrupt`
    flag in the job directory and signals the engine's group (INT, then TERM, then KILL); the executor sees the flag
    when the turn ends and resumes the same session with the message (`INTERRUPTED` note first). Events (`agent_events.py`) feed the plugin's
    UserPromptSubmit hook and `notify.sh` (detached, `NOTIFY_NO_MODAL`).
  - `serve` (`agent_serve.py`; the `dev.mise.ws-agent-serve` user unit in `config.linux.toml`, PATH via
    `/usr/bin/env`, held by `check_bootstrap_config`): one per host (`serve.lock`), a tick every 30 s.
    - It recovers `interrupted` jobs (≤ 2 each: `auto_resumes`, counted before the enqueue) and requeues
      `waiting` ones once an engine is out of cooldown.
    - Then it polls each source. Each step catches its own failure.
    - It never starts a paused group. A session may only run `serve --once`.
  - Sources (`agent_sources.py`) only read, with the person's credentials:
    - SVN: `info --xml`, then `log -v` past the cursor.
    - GitHub: `gh api` GETs (≥ 60 s or `X-Poll-Interval`). The commit comes from `git ls-remote origin`, then
      `git -c gc.auto=0 fetch --no-write-fetch-head --refmap= origin <ref>` and `cat-file -e`; `origin` must
      still be the slug. A request whose base fails 3 times goes to the inbox (`Candidate.note`, no base).
    - State is `agent-serve/sources.json`; each writer patches its own entry under a lock. No cursor means
      start at HEAD or now (no backlog). `handled` stops repeats.
    - `watch`/`github` start the cursor (afresh when the source is new or was off); `unwatch`/`ungithub` and
      `disallow` forget it.
    - serve keeps what a poll returned in `agent-serve/pending.json` until each is handled (the cursor has
      moved past them): a serve killed mid-batch handles them next tick.
  - Candidates:
    - Each passes `agent_admit`: still allowed, not off, author or login listed, not seen, ≤ 10 jobs a day per
      source.
    - An inferred one then goes to `agent_triage`: haiku with `--tools ""`, `--strict-mcp-config` and
      `--safe-mode`, inside `agent_sandbox.wrap_scratch`. Any failure is `ask`.
    - Act mode plus accept, or an explicit request, goes to `queue_job` (the one path `run` and `accept` use
      too). The rest goes to the inbox (`agent_inbox`, `<state>/agent-inbox/<sha256(cid)[:10]>.json`, 0600).
    - With disk under 10 GiB or 15 % (`agent_disk`), or over the cap, no source job starts: it waits in the inbox.
    - A waiting job is requeued only once `engines.select` finds an engine that can run it.
    - A job with an `origin` runs Claude with `--setting-sources user --strict-mcp-config`: measured, a copy's own
      `.claude/settings.json` hooks otherwise run in the job. A source job's title stays out of its prompts and
      event lines. Triage's `rule` reaches a prompt only if it's one of the watch's rules.
  - `cancel`, `retry` and `close` reload and re-check the job under `queue_lock`, as serve does.
  - Publishing (`agent_publish.py`) is the only code that writes to a server, and only what `[repo.*.publish]`
    names (`publish-to`, refused in a session; an unknown mode reads `off`).
    - Every write goes through `allowed()`: succeeded, once per job and kind (`result/published.json`), and for
      `auto` a source job with `checks: pass`, never SVN, ≤ 5 a day per source, ≤ 3 tries.
    - It only creates: a comment (`gh api --method POST`), a new `ws-agent/<id>` branch plus `gh pr create --draft`,
      a new SVN branch (`svn copy` then commit; manual, the person's own job only).
    - The draft PR's commit is built with plumbing on a throwaway `GIT_INDEX_FILE` (`read-tree`, `apply --cached`,
      `commit-tree`) and pushed to the remote's URL: a push to `origin` would write a remote-tracking ref.
    - A draft PR goes out only if the job's base is an ancestor of the target branch at origin (never a fork's
      commits or unpushed local ones); the push is `--no-follow-tags --recurse-submodules=no
      --force-with-lease=<ref>:` to the push URL. A patch touching `.github/` needs `--allow-workflows`, never auto.
    - The cap counts jobs (not writes, never the job itself); only serve's failures count toward `MAX_TRIES`;
      a reviewer's `concerns` blocks auto; when serve gives up (`gave_up`) it notifies once, in fixed words.
      The person's `pre-push` hook is honoured (never `--no-verify`). A failed PR lookup is a failure, never
      the default branch.
    - `auto` covers only jobs that finished after it was switched on (`publish.since`), never with the queue
      paused, and never re-posts a comment whose earlier attempt may have reached GitHub (`attempting`).
    - The SVN branch is one revision: checkout `url@rev`, `svn patch --strip <depth>` (dry run first), then
      `svn copy <wc> <branch URL>`. `svn_branch_problem` (set time and publish time) refuses trunk and watched trees.
    - Notes (phase 4: `ack`, `question:<finished>`, `stopped`; `note_due`/`post_note`, serve's `converse` step)
      are auto-only, for a GitHub request's job newer than `publish.since`; `note: true` keeps them out of the
      daily cap; they start at `publish.notes_since` (set when ack/questions is switched on), and an ack only
      for a job with no exit.json yet. An unconfirmed comment (`held_back`) blocks the job's later comments
      until `publish <id> --seen` (`mark_seen`); serve notifies once. `stopped` needs the job's `stop-requested`
      mark and is posted by the converse step (never while paused).
    - With `github.follow` the person's own login posts ws-agent's comments: each posted id is kept
      (`remember_posted`, the source's `posted`), and `AGENT_LINE` (anchored to the fixed openings, so a quote
      reply still counts) covers one whose reply was lost. A plain follow-up must be unedited, newer than the
      job, and not from an app or bot (`_plain_follow_up`, `_automated`). `/agent stop` is matched before the
      live check: on a thread with no job it is dropped, never a request. `poll_github` returns
      `(job, text, login, "tell" | "stop")`, each handled on its own by serve.
    - Following a pull request (part B): publishing a draft PR calls `agent_sources.remember_pr` (the source's
      `prs` and the PR's number in `threads`). With `github.follow`, `poll_github` also returns `"ended"` (merged
      or closed: serve closes the job) and `"ci"` (failed check runs on the pushed commit, once per commit,
      `CI_ROUNDS` per job, log tails in the job's `input/`; told as `gh:checks`), and reviews / review comments
      as `"tell"`. `push_update` adds one commit whose parent is the last pushed one, with
      `--force-with-lease=<ref>:<last>`; a different tip marks the record `theirs` for good. `MAX_UPDATES` 5.
      `ls` shows `delivered` for a succeeded job with a PR (display only: `jobs.state` is unchanged).
    - A job's own directory is writable from inside its sandbox (checks run the repository's code there), so
      nothing that decides a write, and nothing ws-agent writes blind, lives in it: the publish record, its
      lock, the temporary index, the SVN publish checkout and the stop / follow-limit marks are in
      `jobs.private_dir(<id>)` (`<state>/agent-private/<id>`, 0700). What must be written into the job
      directory goes through `core.write_in` (no link followed: CI log tails) or `O_NOFOLLOW` (`jobs.post`).
      What is read from it to be passed on (posted in a comment, shown in the panel: the patch, manifest,
      report, exit record, thread, log) goes through `core.read_in` (`jobs.result_bytes` / `result_json`): a
      link the job left there reads as nothing, never as the file it points to.
    - `push_update` asks GitHub first (`_own_pull_request`: open, head is `ws-agent/<id>` of this repository),
      records `pushing` before the push (a tip equal to it is its own, finished on the next run, never
      "theirs"), counts serve's failures (`update_tries`, `MAX_TRIES`, one notice), and under auto keeps
      `publish.updates_since` and the reviewer's verdict. A quiet pull request is read every `PR_READ_EVERY`
      seconds, at once when its issue row or a comment shows in the poll; reviews and review comments are
      remembered per pull request (`reviews_seen`, `comments_seen`), never in `handled`.
    - Inferred GitHub candidates (part C): `github.infer` (`issues`, `ci`) with `github.rules`; `explicit=False`,
      so they go through `agent_admit` and `agent_triage` like SVN revisions (`_settings_for` passes the
      source's rules; the rule kept is `_same_rule`'s, never triage's wording). Their ids say so: `u<number>`
      for an issue, `ci<sha12>` for a commit (`agent_sources.unasked`): no ack, no question in the thread, no
      plain follow-up, and only listed logins' comments in the prompt (`_thread_text(only=)`). Never a pull
      request row, never a body ws-agent wrote. CI: read every `PR_READ_EVERY` s from `ci_since` (reset by a
      fresh start or by switching `ci` off), one candidate per commit and only for the branch's tip pushed by
      a listed login (checked before anything is downloaded); a run that can't be read is retried `CI_TRIES`
      times and never stops the read. serve appends each candidate's fate and each write to
      `agent-serve/decisions.jsonl` (`record_decision`, bounded; `ws-agent history`). An event whose job is
      closed, cancelled or no longer asking isn't shown to a session (`agent_events._over`).
    - Posted text is fixed wording; model text and file names sit in a code fence longer than any backtick run
      in them (`fenced()`), where GitHub renders nothing; a source job's title never appears. The engine never publishes: this runs after the job, outside the sandbox.
  - Someone else's words (log messages, comments, triage output):
    - quoted between `<untrusted>` tags (`agent_inbox.defuse`);
    - printed through `printable`;
    - never in an event line, since those reach live sessions.
  - `ui` (`agent_ui.py`) is fzf with `--with-shell 'bash -c'`, and no `)` inside an `execute(...)`.
  - `panel` (`agent_panel.py`, static files in `wslib/panel/`; refused in a session): a Unix socket in
    `$XDG_RUNTIME_DIR/ws-agent` (0700), never TCP; `panel open` relays `127.0.0.1:<port>` to it, or runs
    `panel serve` on a fleet host through `ssh -L <local socket>:<remote socket>` (key and port on stdin, ends
    with stdin). The relay lets in this uid only (`peer_uid` from /proc/net/tcp; under WSL a peer the table
    doesn't list is the Windows browser, measured). The key travels in the address's fragment, lives in the
    page's `sessionStorage` and is sent as `X-WS-Key`: never a cookie (cookies go to every local port). Every
    API request needs it and the printed `Host`; a POST also the `Origin`, `X-WS-Panel` and JSON. A refusal
    closes its connection (an unread body would be parsed as the next request). `socket_path` uses only a
    directory that is this user's alone and no link. Routes are a
    fixed list: reads, and `tell|interrupt|cancel|retry|close` / `accept|dismiss` run as `ws-agent` subprocesses
    (`run_cli`); never `run`, `allow`, a source or publish setting, or `publish`. The page inserts text with
    `textContent` only and loads nothing from elsewhere (CSP `default-src 'none'`; `test_agent_panel` greps for it).
  - `fleet` (`agent_fleet.py`; `[fleet] hosts`, set only by `fleet add/remove`, refused in a session): pull-only
    over the person's SSH (`ssh -o BatchMode=yes -- <host> 'bash -lc "ws-agent ..."'`, arguments `shlex`-quoted,
    hosts matched against `agent_registry.HOST` so none reads as an option). Remote text goes through `printable`.
    `_on <host> <words>` runs one command on a listed host for `ui --fleet`'s keys.
  - `allow`/`disallow` refuse under `CLAUDECODE=1` (and the secret guard denies editing agents.toml); `run` and
    `tell` refuse under `WS_AGENT_JOB`. Tests use fake pueue/claude/codex (`tests/agent_helpers.py`) and patch
    `agent_sandbox.wrap`/`probe` (subprocess tests go through `no_sandbox_ws`), except the real-bwrap tests in
    `test_agent_sandbox`/`test_agent_checks`; never the real pueued or a real model.

## File care

- **LF + git mode 100755:**
  - `scripts/*.sh`, `scripts/lib/*.sh`, every `tasks/*` file (mise silently skips a non-executable
    task), `.claude/hooks/*.sh`
  - executable dotfiles: `dotfiles/claude/hooks/*.sh`, `dotfiles/claude/notify.sh`,
    `dotfiles/local/bin/{batpipe,winterop,zcc,zc++,ws-agent,hcs,kiri-docker,hx-build}`
  - Repair: `sed -i 's/\r$//' <f>`; `git update-index --chmod=+x <f>`.
  - First-party shell must be `shfmt -i 2`-clean (`mise run fmt`) and gitleaks-clean.
  - Quote bash associative-array keys: shfmt rewrites an unquoted `[a-b]` as arithmetic.
- **`dotfiles/claude/skills/workstation-lsp/.lsp.json` must be strict JSON.** A `//` comment silently fails
  all 12 servers, and `claude plugin validate` (`check_lsp_plugin`) tolerates it. Check with
  `python3 -m json.tool`; put notes in `SKILL.md`.
- **Every other file under `dotfiles/` is 100644** (`check_dotfiles_mode`): `copy`/`template`
  propagate the source's exec bit into `$HOME`.
- **UTF-8 with BOM:** `bootstrap.ps1` and `scripts/install-nerd-fonts.ps1` (PowerShell 5.1 needs it).
  - Restore: `[IO.File]::WriteAllText($p, $text, [Text.UTF8Encoding]::new($true))`.
  - In double-quoted strings write `${name}:`; a bare `$name:` is a drive-qualified parse error.
- **Vendored (re-download at the pinned tag, never hand-edit):**
  - the five zsh plugin dirs and `zsh-shift-select.zsh`
  - `_cht.sh`, a rolling snapshot
  - `dotfiles/local/bin/batpipe`: re-apply the 2-line patch recorded in its `.vendor`
  - `gef.py`: stay on GEF 2024.06 (`/usr/bin/gdb` has Python 3.6 on EL8; newer needs 3.10)
  - Catppuccin themes in `dotfiles/config/<tool>/` (see each `.vendor`)
  - `dotfiles/claude/skills/gob/`: gob's skill at the gob pin's tag; `bump-versions.sh` re-vendors it
    with the pin. Linux only: `config.toml`'s `~/.claude/skills` entry excludes it.
- **Generated blocks (never edit inside):**
  - `<!-- TOOLS:START/END -->` in `dotfiles/claude/CLAUDE.md`, from `scripts/gen-tool-memory.sh`
  - `disk-budget.toml`, from `.github/workflows/disk-budget.yml`
- **Parity pairs (change them together):**
  - `zshrc.tera` ↔ `bashrc.tera` (their `ws()` bodies differ only in `WS_SHELL` and the prompt
    insert: `check_ws`)
  - config.nu's `ws` ↔ the PowerShell profile's `ws`
  - `zshenv.tera` ↔ the shims block in `bashrc.tera`
  - the Nushell `config.nu.tera` ↔ PowerShell profile `ws*`/`g*` aliases
  - script flags ↔ their completions (`_bootstrap.sh`, `completions.bash`, `config.nu.tera`'s flag
    record)
- **Values recorded in several places (checked by `check_pins`):**
  - mise: `bootstrap.sh`, `bootstrap.ps1` `$MiseVersion`, `min_version`
  - `VCPKG_ROOT`: the rc files ↔ `tasks/vcpkg`
  - zellij ≥ `zjstatus_zellij_floor`; TypeScript major ≤ 5
  - the gob pin ↔ the `tag:` in `dotfiles/claude/skills/gob/.vendor`
  - `scripts/bump-versions.sh` covers each via `COUPLED_AUTO` or `EXCLUDE`.
  - Its `NO_SLSA` lists tools that publish no provenance but carry a file mise misreads as SLSA
    (jcode's `release-provenance.json`); they are locked alone with `MISE_GITHUB_SLSA=false`. A
    real provenance refusal (ouch's) is never bypassed this way.
  - A bumped release that lacks a platform the lock had (jcode 1.1.x: no Windows build) is put back and
    listed under "refused" (`drop_incomplete_bumps`), then both platforms are locked again; one such
    release must not fail the week's run. `scripts/test-bump-lock-retry.sh` covers it.
- **Never hand-edit:**
  - deployed `$HOME` targets: edit the source, e.g. via `wse`
  - `/etc` copies

## Hooks

Repo hooks (`.claude/settings.json`) source `lib.sh` (JSON in/out; fail open). Lint runs `test-hooks.sh`.
- `post-edit-guard.sh` repairs CRLF, exec bits and `.ps1` BOMs.
- `parity-reminder.sh` names the other half of zshrc/bashrc or the Nushell/PowerShell profiles.
- `memory-routing-guard.sh` denies home-dir memory writes.
- `sync-tool-memory.sh` regenerates the TOOLS block after a `config*.toml` edit.
- `session-context.sh` (SessionStart) reports drift, host, miserc tokens, `sudo=no`, exported `MISE_ENV`, WSL interop, tools.
- `session-end-notify.sh` (SessionEnd) notifies when the repo or dotfiles are dirty.

Global hooks (`dotfiles/claude/hooks/` → `~/.claude/hooks/`, via `settings.enforced.json`):
- `secret-guard.sh` denies reading or editing private keys, `*.pem`, `*.key`.
- `dangerous-command-guard.sh` denies fork bombs, raw-device writes, `mkfs`. It asks before
  `rm -rf` of `/` or `~`, `curl | bash`, force-push.
- Both match command *text*, so a commit message naming a pattern is screened.

Global plugin `dotfiles/claude/skills/workstation-orchestration/` (enabled in `settings.enforced.json`): two
command hooks. SessionStart runs `ws-agent context` → the `[orchestration]` line the routing policy (`## Orchestration`
in `dotfiles/claude/CLAUDE.md`) reads; UserPromptSubmit runs `ws-agent events` → lines for jobs that finished
since the session's last prompt (files only, never pueue). Read-only, fail-open, 3 s. The only plugin with hooks
allowed under `dotfiles/claude/skills` (`check_claude_mods`: command hooks only, no modules).
`dotfiles/claude/notify.sh` doubles quotes for PowerShell (a job title can't inject), and `NOTIFY_NO_MODAL=1`
(ws-agent) never falls back to the blocking MessageBox.

Mods (function-hook plugins in `.claude/skills/workstation-{sync,ship,lint-fold}/`): project scope, loaded as
`<name>@skills-dir` only in a session in this checkout once it's trusted. Never under `dotfiles/claude/skills`
(that copy loads in every session) or in `settings.enforced.json` (`check_claude_mods`):
- `workstation-sync`: the band above the prompt in this checkout (host/Windows vs `origin/main`, drift, PR checks).
- `workstation-ship`: `/ship`, which merges only from the person's own prompt (`origin.kind` composer/bridge).
  Stale checks (main moved): it runs `gh pr update-branch` once, then waits (`sleep` via `$.process.run`: a
  `$.clock.sleep` spends the hook's budget) up to 20 min for checks and for the head's workflow runs to finish.
  Files a workflow commits to main go in its `GENERATED` set (`check_claude_mods` holds `disk-budget.toml` there).
  A checkout switch or pull that changes a mod's folder reloads that mod mid-command and refuses its
  later `$` calls, so `/ship` runs nothing after merging a PR that changes `.claude/skills/workstation-ship/`.
- `workstation-lint-fold`: folds a passing `check-invariants.sh` run in a Bash result; the transcript keeps it whole.
- The engine reads a module's source: `$` may only be passed to functions declared at the top of the
  file, so module state that hooks share lives at module level and resets in `session.start`.
- `check_claude_mods` runs `claude plugin validate --strict` and `claude plugin test` on a copy of
  each; tests answer `$.process.run`/`$.fs.read` hooks with `{ value }` and stand in for
  `session.start` and the `AbovePrompt` bottom. Recipe: `docs/claude/verification.md`.
