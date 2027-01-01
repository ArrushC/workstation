# workstation

Dev-environment provisioning for Linux hosts (native and WSL), plus Warp and Windows Terminal on Windows. One command per host installs the tools, system packages, `/etc` files, services and dotfiles.

## What this is

One entry script per OS (`bootstrap.sh`, `bootstrap.ps1`) installs a pinned mise (mise.jdx.dev) and hands off to it. mise owns runtime and CLI versions, dotfiles and declared host state. Locked Python and language-server dependencies have dedicated environments; native agent installers, vcpkg and Windows integration tasks retain their own installation roles. **This checkout is mise's global config directory**: `~/.config/mise` on Linux, `%USERPROFILE%\.config\mise` on Windows.

| Piece | Role |
|---|---|
| `bootstrap.sh` / `bootstrap.ps1` | Seed mise, decide system steps, run provisioning and platform integrations. |
| mise tools | CLI/runtime pins in `config.toml` / `config.linux.toml`; the full toolbelt installs by default. |
| Dependency environments | `environments/python/uv.lock` and `environments/lsp/package-lock.json`; one cross-platform installer (`scripts/tool-env.py`) runs after tools on bootstrap and update. |
| `mise bootstrap` | Host state from `[bootstrap.*]` tables: dnf packages, `/etc` files, services, repos, dotfiles, then the tools and the `bootstrap` task. |
| `mise dot` (`[dotfiles]`) | Personal config under `$HOME`, templated per machine. Every deployed file is an independent copy, never a symlink into the checkout. |
| starship, zsh plugins, fzf, zoxide | Prompt, completion, fuzzy find and directory jumping. |
| herdr-core (`hc`) | Shells that keep running on the remote host, so a dropped SSH tab loses nothing; the Herdr app on Windows lists and opens the same ones. |
| helix | Modal editor and `$EDITOR`, unless the shell inherits one, as a `ws open` workspace's panes do (`dotfiles/config/helix`). It uses Catppuccin Mocha with the mauve accent, and clice as its C/C++ language server (below). clang-format runs on save only where the project has a `.clang-format`. Files auto-save 3 s after an edit, and yanks copy over OSC 52 on Linux (the Windows clipboard on Windows). On Linux `space m` adds a build, lazygit and yazi, and `space G` debugs with gdb (below). |
| Warp, Windows Terminal, WezTerm | The Windows terminals (see [Terminals](#terminals-warp-windows-terminal-and-wezterm)). |

Nothing is pushed anywhere and there is no host list: each host keeps itself current with `ws update`.

## One setup, two OS files

Every host installs the whole toolbelt its OS declares, specialist tools included. One Linux tool stays lazy and installs the first time its command runs: cht.sh, so an outage of its download site can't stop a bootstrap. `mise install --include-lazy` installs it too. Three tracked config files hold it, plus the git-ignored `config.local.toml` for per-host values, and miserc.toml (git-ignored, written by `scripts/lib/mise-env.sh` on Linux and `bootstrap.ps1` on Windows) picks the OS file:

| File | Loads on | Holds |
|---|---|---|
| `config.toml` | every host | tools for both OSes (Windows-only and Linux-only entries carry `os = [...]`), `[vars]` pins, cross-platform dotfiles |
| `config.linux.toml` | Linux | the Linux toolbelt, dnf packages, `/etc/wsl.conf`, hooks, Linux dotfiles |
| `config.windows.toml` | Windows | Windows dotfiles, winget GUI apps |
| `config.local.toml` | every host, git-ignored | name, email, `sudo`, `clipboard`, per-host overrides |

**System steps and sudo.** dnf packages, `/etc` files and zsh as the login shell need sudo. `bootstrap.sh` checks once: cached sudo or a password prompt that succeeds means they run; a failed prompt saves `sudo = "no"` in `config.local.toml`, and from then on `bootstrap.sh`, `mise run update` and `ws update` skip them (`mise bootstrap --skip packages,files`) while everything user-level still installs. An unattended run with no terminal skips them for that run only. To apply them later, get sudo and re-run `./bootstrap.sh`. `mise run health` shows the state in its "system steps" row.

**Lingering (Linux).** systemd normally stops your user services when your last login session ends: a dropped VPN, a closed SSH connection or a suspended laptop is enough. Lingering keeps your user manager running without a session and starts it at boot, so herdr-core's kept shells (its `hc-serve-*` and `hc-hold-*` units) and pueued (`dev.mise.pueued`) carry on. `bootstrap.sh` turns it on for your account, with or without sudo and without ever prompting: it tries `loginctl enable-linger` as you, then `sudo -n`, and believes only the `Linger` property it reads back. Where neither is allowed it warns, names the command and carries on; an administrator runs `sudo loginctl enable-linger <user>` once. A host set up before this gets it from its next `ws update` (the `final` hook's `linger` task runs the same step). Local and directory (SSSD, AD, LDAP) accounts work alike. Nothing else changes: not `KillUserProcesses`, logind, polkit or sudoers.

```bash
loginctl show-user "$USER" -p Linger --value   # yes / no
loginctl enable-linger "$USER"                 # on  (sudo loginctl enable-linger <user> where that is refused)
loginctl disable-linger "$USER"                # off (the next bootstrap or ws update turns it on again)
```

It is a file under `/var/lib/systemd/linger`, so it survives reboots and needs no timer. Two things to know: lingering keeps services alive across a logout, not processes across a reboot (after one, the enabled units start again, and a kept shell comes back as a fresh shell); and your enabled user services now start at boot and use memory and CPU with nobody logged in.

**Clipboard tools (Linux desktops).** A Linux host with a desktop gets `wl-clipboard` (`wl-copy`, `wl-paste`) where a Wayland session is installed and `xclip` where an X11 one is (GNOME, KDE Plasma and the rest; `tasks/clipboard`, the `post-packages` hook, so it needs sudo). Neovim's native providers, coding agents, the herdr TUI and scripts use them to reach the desktop's clipboard. "A desktop" means a session file in `/usr/share/wayland-sessions` or `/usr/share/xsessions`, so it is found when you provision over SSH with nobody logged in graphically. A headless server gets neither: over SSH there is no display for them to talk to, and the clipboard that matters is your terminal's, reached through OSC 52 (helix, nvim and the zsh selection keys stay on OSC 52 everywhere, and herdr-core only passes it through). WSL gets neither as well: OSC 52 and `winterop clip` reach the Windows clipboard. `clipboard = "yes"` under `[vars]` in `config.local.toml` installs both anywhere, `"no"` neither. The packages come from the distribution or EPEL, never a new repository; EL8 has `xclip` but no `wl-clipboard`, which is skipped there with a note, and a failed install never stops the bootstrap.

**A compiler without sudo (Linux).** Every Linux host also gets mise's zig, which adds only `zig` to PATH, so a host's own gcc always wins. Neovim builds its parsers with it when there is no `cc`. `CC=zcc CXX=zc++` uses it for your own builds: clang-based, targeting glibc 2.28, with LLVM's libc++ and no AddressSanitizer. cmake, ninja and make stay dnf-only, because mise copies would shadow dnf's. A no-sudo host that lacks them adds e.g. `cmake = "4.4.4"` to its `config.local.toml`, then runs `cd ~ && mise lock --global --platform linux-x64 cmake && mise install`, which writes the git-ignored `mise.local.lock`.

## Repo layout

```
bootstrap.sh, bootstrap.ps1   entry points (Linux; Windows, no admin)
config.toml, config.linux.toml, config.windows.toml
                              mise tool pins, [vars] pins, [dotfiles] entries,
                              host state as [bootstrap.*] tables (Linux)
config.local.toml             git-ignored: this host's name, email, sudo
mise.lock, mise.linux.lock, locks/
                              generated lockfiles; never hand-edit
tasks/                        file tasks with real logic (bootstrap, health, update, ...);
                              one-line wrappers are [tasks] in config.toml / config.linux.toml
scripts/, scripts/lib/        checks (check-invariants.sh, check-templates.sh), helpers, tests
dotfiles/                     every deployed source under its real name
  *.tera                      templates (zshrc, bashrc, zshenv, gitconfig, ssh/config, ...)
  config/                     ~/.config/*: starship, helix, nvim, zellij, zsh plugins, ...
  claude/                     ~/.claude/*: CLAUDE.md, hooks, skills, settings seed and enforced keys
  local/bin/                  ~/.local/bin: batpipe, winterop, zcc, zc++
  windows/                    the Windows-only sources
configs/wsl/wsl.conf          source of /etc/wsl.conf ([bootstrap.files], not [dotfiles])
docs/claude/, .claude/        notes, hooks and settings for Claude Code
docs/windows/application_list.md   apps to hand-install on a fresh Windows machine
```

Dotfile modes: `template` for the `.tera` sources, `copy` for everything else, on every platform. A directory source carries `exclude = [".vendor", ".gitkeep"]`. `~/.claude/settings.json` is not a dotfile entry: a jq merge (`scripts/lib/claude-settings-merge.sh`; on Windows `scripts/claude-settings-merge.ps1`, with the same filter) combines `dotfiles/claude/settings.seed.json`, the live file and `settings.enforced.json`, the last winning. Hooks are the exception: where the enforced file sets a hook event, its hooks run first and the hooks another tool added to the live file (trail's, for one) are kept after them. `ws update` runs it on both OSes.

## Setup

### Linux

Prerequisites: `curl`, `git`, `tar` (a single preflight lists every missing one at once), and free space in `$HOME` for the tools: the `linux` figure in [`disk-budget.toml`](disk-budget.toml) plus 1 GB, less the current versions already installed (about 8.5 GB fresh; none when every tool is installed; superseded versions an update replaces don't count; when every missing tool was installed here before, twice the size of those earlier installs plus 1 GB, if that is less). Without it the tools step stops before installing anything and lists the largest folders in your home; `WORKSTATION_SKIP_DISK_CHECK=1` overrides. RHEL-family EL8 and EL9 are supported (tested on AlmaLinux 9.8 and RHEL 8.10). On EL8, `bear` isn't packaged and is skipped; plain `gdb` is pwndbg's bundled GDB 17 on every host, so GEF gets a modern gdb there too. Then, on the host:

```bash
curl -fsSL https://raw.githubusercontent.com/ArrushC/workstation/main/bootstrap.sh | bash && \
exec zsh   # or: source ~/.bashrc, if you can't chsh on this host
```

The repo is public, so no token or SSH key is needed. `GITHUB_TOKEN` is optional: mise uses it to lift GitHub's 60-requests/hour anonymous API limit. To use a (public) fork, change `DOTFILES_REPO` at the top of `bootstrap.sh` (`$DotfilesRepo` in `bootstrap.ps1`). Your git name and email are asked once and stored in `config.local.toml`.

What `bootstrap.sh` does:

1. Preflight: `curl`, `git`, `tar`.
2. Clone this repo to `~/.config/mise` (or pull it), then carry on in the checkout's own `bootstrap.sh`, so a pull's changes apply in the same run.
3. Install the pinned, sha256-verified mise into `~/.local/bin`.
4. Ask your name and email once (saved in `config.local.toml`) and decide the system steps (sudo; see above).
5. Turn on systemd lingering for your account, so user services outlive your last logout (with or without sudo; see above).
6. Write the token set to `miserc.toml`, then run `mise bootstrap --yes` (packages, `/etc` files, services, repos, dotfiles, the tools, the `bootstrap` task, then the Linux-only `final` hook in `config.linux.toml`: vcpkg, `claude`, fonts, which skips itself under WSL, WezTerm's terminfo entry and the rest). The tools come from its `pre-tools` hook (`scripts/lib/mise-install.sh`: the disk check, then `mise install`), after the dnf batch, because node needs dnf's `libatomic` to start. The first run passes `--force-dotfiles` ([why](#mise-dot-apply--mise-bootstrap-refuses-with-refusing-to-overwrite-existing-files-use---force)).
7. With sudo: set zsh as the login shell: `sudo usermod -s` for a local account, or, for a directory (AD/LDAP) account served by SSSD, a per-host `sss_override` (installing `sssd-tools`) and an `sssd` restart.

It is idempotent; re-run any time. Copy your SSH key from a client with `ssh-copy-id <user>@<host>`.

| Flag | Meaning |
|---|---|
| `--reinstall` | Wipe the cloned repo (including `config.local.toml`, so name and email are asked again), then re-bootstrap. Prompts first. Installed tools, deployed dotfiles, SSH keys and system packages are kept. |
| `--yes`, `-y` | Skip the `--reinstall` confirmation. |
| `--help`, `-h` | Usage. |

Running `--reinstall` from inside the repo is refused (the script would delete itself); run it from outside, with the script in memory:

```bash
curl -fsSL https://raw.githubusercontent.com/ArrushC/workstation/main/bootstrap.sh | bash -s -- --reinstall
```

`mise run check-updates` runs `mise outdated --bump` for every pinned tool, `dnf check-update` on Linux hosts, and `git ls-remote` for the `[vars]` pins. Tools tracking `latest` (the `pypi:` tools) are reported as rolling. It only reports; the weekly bump workflow (see [Adding things](#adding-things)) does the bumping.

**Extras.** On native (non-WSL) Linux hosts the `fonts` task installs JetBrainsMono Nerd Font Mono to `~/.local/share/fonts/JetBrainsMonoNerdFontMono/` (needed for glyphs in starship, eza, lazygit, yazi, helix); WSL hosts skip it because Windows Terminal reads Windows-registered fonts. The Claude Code installer, plugins and settings merge run from `tasks/claude`, a `final` hook in `config.linux.toml`, so they run on Linux hosts only and only on a full `mise bootstrap` (not `ws apply`). Re-run with `mise run fonts` or `mise run claude`.

### Windows

The Windows host is a client. No admin is needed: everything installs under your user profile (`%LOCALAPPDATA%\workstation`, mise's `%LOCALAPPDATA%\mise`, the User PATH, CurrentUser PSGallery, HKCU fonts). One best-effort exception: SSHFS-Win depends on WinFsp, a kernel driver, so its first install raises UAC (two prompts on a host without WinFsp: one for WinFsp, one for SSHFS-Win); decline them or pass `-SkipElevated` and everything else still completes.

Prerequisites: Git (the script hard-fails with a link if it is missing; `winget install Git.Git`), a working `curl.exe` (`curl.exe --version`), and room on the drive holding `%LOCALAPPDATA%` for the tools: `disk-budget.toml`'s `windows` figure plus 1 GB, less the current versions already installed (none when every tool is installed; when every missing tool was installed here before, twice the size of those earlier installs plus 1 GB, if that is less; an update short of room first removes the superseded versions of ordinary tools, never node, python or uv; `$env:WORKSTATION_SKIP_DISK_CHECK = '1'` overrides). The script starts on Windows PowerShell 5.1 (every Windows has it) only to clone the repo and install mise and mise's pinned PowerShell 7, then runs everything else, and every later `ws update`, on that PowerShell 7; you don't need one installed. Windows HTTP downloads use `curl.exe` with redirects, retries and checked exit codes.

```powershell
$f = "$env:TEMP\bootstrap.ps1"; curl.exe -fsSL --retry 3 -o $f https://raw.githubusercontent.com/ArrushC/workstation/main/bootstrap.ps1
if ($?) { powershell -NoProfile -ExecutionPolicy Bypass -File $f }
```

Paste both lines into PowerShell. The script runs in its own Windows PowerShell process with the execution policy bypassed for that process only, so it works on a machine still at the default `Restricted` policy, and a failure leaves your window open with the error. Flags go at the end of the second line (`... -File $f -SkipKeyGen`). Re-run the same two lines any time, or `.\bootstrap.ps1` from the clone if your execution policy allows scripts.

What `bootstrap.ps1` does:

1. Preflight: require `curl.exe` and git (it never installs Git).
2. Clone this repo to `%USERPROFILE%\.config\mise` (or pull it), then carry on in the checkout's own `bootstrap.ps1`, so a pull's changes apply in the same run.
3. Install the pinned, sha256-verified mise into `%LOCALAPPDATA%\workstation\mise`. mise is the only version `bootstrap.ps1` pins; every CLI tool is a mise pin in `config*.toml`.
4. Write `miserc.toml` (`windows`), ask once for your git name and email, check that mise loads `config.windows.toml` (it stops otherwise: the Windows dotfiles and apps would be skipped silently), and run `mise bootstrap --only dotfiles,tools`: the dotfiles, every CLI tool (gh, Starship, Helix, Nushell, jq, OpenCode, omp, jcode, Codex, DevToys CLI, Node, Go, uv, gopls, ccline, oh-my-mermaid, archify) and the locked dependency environments (the language servers and `wpy`). The first run passes `--force-dotfiles`.
5. During the tools phase, the `post-tools` hook builds the locked Python and language-server environments (`mise run tool-env-win`) and refreshes the shims. It never reinstalls Node for a language-server change and never prunes the runtimes older generations still use. After a successful tools phase, bootstrap adds mise's shims dir to the User PATH. A changed `.wslconfig` prints the `wsl --shutdown` reminder. `mise bootstrap`'s `post-tools` hook (`config.windows.toml`) runs `mise run nu-init`, which regenerates Nushell's init files (starship, mise, zoxide, atuin) in `%APPDATA%\nushell\vendor\autoload`, so `ws update` refreshes them too. The same hook merges `~/.claude/settings.json` (`scripts/claude-settings-merge.ps1`), so a change to `settings.enforced.json`, such as the theme or a plugin, reaches Windows with `ws update`. Its `mise.nu` builds on each session's own PATH rather than the PATH `mise activate nu` saw, so Nushell finds what its terminal passes down, as PowerShell does.
6. Install the missing GUI apps: `mise bootstrap --only packages` installs `config.windows.toml`'s `[bootstrap.packages]` winget list (Windows Terminal, Warp, Obsidian, DevToys, DBeaver, WinSCP, Beyond Compare, Zed; latest, checked against the winget manifest's sha256, each self-updating). winget's own `settings.json`, a tracked dotfile, prefers per-user installers; Zed's only installer is machine scope but installs per-user, without admin. An app counts as installed when `winget list --id <Id> --exact` finds it. DevToys is the Microsoft Store build (`9NBN8W1DS547`). Then SSHFS-Win (UAC). Without winget (App Installer) the step warns and skips.
7. Generate the Warp Tab Configs (local shells plus one per SSH host) and the Windows Terminal SSH fragment, and install the PowerShell profile loader when Documents is redirected.
8. Install BurntToast and Claude Code (native installer, self-updating; `~\.local\bin` goes on the User PATH), merge `~/.claude/settings.json` again (for `-SkipToolInstall`, which runs no hook) and seed `settings.local.json`.
9. The tools hook has already built `wpy` from `environments/python/uv.lock`. Install the Nerd Font (mise's `github:ryanoasis/nerd-fonts`, registered per-user by `scripts/install-nerd-fonts.ps1` with a logon task that re-activates it).
10. Prompt for an SSH key, then print [docs/windows/application_list.md](docs/windows/application_list.md) as a hand-install checklist.

Restart the shell afterwards so the new profile loads. Nushell is the default local shell (in Windows Terminal, Zed and the Herdr app, all through mise's shim, `%LOCALAPPDATA%\mise\shims\nu.exe`); PowerShell stays for .NET/COM/registry tasks. Zed's SSH remote terminals use the remote's login shell instead: Zed sends its settings to the remote, so the Nushell setting sits under its `"windows"` key. Nushell's command-line colours match zsh's on the Linux hosts (commands green, unknown commands red, quoted strings yellow, flags peach, paths underlined): `autoload/syntax-highlight.nu` overrides the vendored Catppuccin theme's, and lint keeps the two in step. One gap: Nushell gives every argument of an external command (`ssh`, `git`) one colour, so its flags and quoted strings stay plain where zsh colours them. atuin's own background jobs don't light starship's jobs gear (`scripts/nu-init.nu` labels them). Both shells carry the zsh toolbelt (`ws help` lists it):
- `z`/`zi` (zoxide), `l`/`la`/`ll`/`lt`/`lta`/`ltl` (eza), `y` (yazi), `fssh` (pick an SSH host from `~/.ssh/config` and the files it `Include`s, so `config.local`'s too; the same on Linux) and `hide`
- Ctrl-R history search (atuin, local only; each shell's earlier history is imported once), Up/Down for history starting with what's typed (in Nushell that includes what other tabs ran: its own history is SQLite), Alt-. for the previous line's last word
- Ctrl-T to insert a file and Alt-C to cd into a directory (fzf, with bat/eza previews)
- Nushell: Tab opens a completion menu with descriptions for about 1,000 CLIs (carapace, after `bootstrap.ps1`'s own flags), as wide as the pane allows, so a long path shows the part that differs; an alias completes as its expansion, so `gco <Tab>` offers branches, and `ws edit`/`ws diff` complete the tracked targets; Ctrl-O edits the command line in Helix; a command that isn't found but mise installs is named, with the way out; `ls` shows timestamps as `ll` does
- Speed: `nu-init` writes both shells' tool init after every tools phase, and mise's prompt hook runs only when a config file, an installed tool or a `MISE_*` variable changes (`WORKSTATION_MISE_GATE=0` turns that check off), so a prompt costs milliseconds rather than a `mise.exe` start
- PowerShell: `gc`/`gp`/`gl` run git (PowerShell's built-in aliases are removed first), and the prompt shows a failed command's exit code

`rm` goes to the Recycle Bin (`rm --permanent` skips it). The theme is Catppuccin Mocha, vendored into `%APPDATA%\nushell\autoload\`; `ls`, eza and the completion menu use the Linux hosts' `LS_COLORS` (from `dotfiles/dircolors`), and PowerShell's command line has zsh's colours.

| Flag | Meaning |
|---|---|
| `-RepoPath <dir>` | Clone somewhere other than `%USERPROFILE%\.config\mise`. |
| `-MaintenanceOnly` | Only the per-user integrations (Warp Tab Configs, Windows Terminal fragments, the profile loader, the Claude settings merge and `settings.local.json` seed, the Nerd Font): no clone or pull, no mise, tools or winget apps, no prompts. `ws update` runs it after a successful `mise bootstrap`. |
| `-SkipKeyGen` | Skip the SSH-key prompt. |
| `-SkipToolInstall` | Skip mise, the mise tools phase, the winget GUI apps, the Python env and Claude Code (assume present; the post-tools hook, which runs nu-init, the Neovim plugins, the archify skill copy and the WezTerm nightly install, doesn't run either). |
| `-SkipDotfiles` | Clone and install tools but do not apply dotfiles. On a host's first run this also skips winget's `settings.json` (the per-user preference), so the GUI apps install with winget's default scope. |
| `-SkipBurntToast` | Skip the BurntToast PowerShell module install. |
| `-SkipNerdFonts` | Skip the Nerd Font install. |
| `-SkipElevated` | Skip SSHFS-Win/WinFsp, the one UAC prompt. Warp's VC++ runtime dependency can also raise UAC on a host without that runtime; this flag does not cover it. |
| `-Reinstall` | Wipe the cloned repo, then re-bootstrap. Prompts unless `-Yes`. |
| `-Yes` | Skip confirmation prompts (`-Reinstall`). |

`-Reinstall` from inside the repo is refused, since the script would delete itself; the download above runs a copy from `%TEMP%`, so put `-Reinstall` at the end of its second line.

**Optional GUI tools (not installed).** [dnGrep](https://github.com/dnGrep/dnGrep) (a grep GUI with search and replace) and [LogExpert](https://github.com/LogExperts/LogExpert) (a tabbed log viewer with tail-follow; it needs the .NET 10 Desktop Runtime) are portable mise tools whose pins are commented out in `config.toml`. To bring one back, uncomment its pin and its entry in `bootstrap.ps1`'s `$MiseShortcuts` (the Start Menu shortcut), and for dnGrep the `Invoke-DnGrepConfig` call (it points dnGrep's settings at `%APPDATA%\dnGREP`, since dnGrep otherwise keeps them beside the exe in mise's versioned directory). Their `mise.lock` entries are kept, so no relock is needed at the same versions.

**Health and updates.** There is no report mode in `bootstrap.ps1`. Use `mise doctor`, `mise bootstrap status` and `mise dot status` for the tools, host state and dotfiles. `ws update` applies dotfiles, updates the full toolbelt, synchronizes the locked Python/LSP environments, and reuses bootstrap's user integrations (fonts, shortcuts, terminal launchers and settings). GUI app installation/upgrades remain explicit. The GUI apps are `config.windows.toml`'s `[bootstrap.packages]`: `mise bootstrap packages status` lists them as installed or missing, `mise bootstrap packages apply --manager winget` installs the missing ones, and `mise bootstrap packages upgrade --manager winget` updates them. To add one, add a `"winget:<Id>" = "latest"` line (the Id from `winget search`).

A mise version bump reaches Windows through `ws update`'s pull, but the installed mise is then older than `config.toml`'s `min_version` and refuses the new config, and so does every mise shim, including Windows Terminal's Nushell. Re-run `.\bootstrap.ps1` from a Windows PowerShell window (`powershell`, not a shell started through a mise shim) to install the new mise.

Windows Terminal's `settings.json` (Catppuccin Mocha, Nushell default profile) is a tracked `copy` dotfile deployed straight to the Store package's `LocalState`. Warp's `settings.toml` and `keybindings.yaml` (`%LOCALAPPDATA%\warp\Warp\config\`) and theme (`%APPDATA%\warp\Warp\data\themes\`) are tracked too. Both apps rewrite their own files, so record changes made in their UIs with `ws record`. The generated parts are separate: Warp `workstation-*.toml` Tab Configs in `%APPDATA%\warp\Warp\data\tab_configs\`, and the Windows Terminal fragment under `%LOCALAPPDATA%\Microsoft\Windows Terminal\Fragments\workstation\`. Your own Tab Configs and profiles are never touched.

**SSH host launchers.** Every concrete `Host` alias in the git-ignored `~/.ssh/config.local` becomes an `SSH: <alias>` Warp Tab Config and Windows Terminal profile that runs `ssh -t <alias> hcs main` (the host's kept herdr-core shell; see [herdr-core](#herdr-core) below; the host needs this repo's `ws update` first, which installs `hc` and `hcs`). Patterns and `!` negations are skipped. WezTerm lists the same hosts in its launcher, and CTRL+ALT+S there adds, edits or deletes one without opening the file (see [Terminals](#terminals-warp-windows-terminal-and-wezterm)). Re-run `.\bootstrap.ps1` after a change, by hand or from WezTerm, then restart Warp or Windows Terminal.

Example: `Host build1` with `HostName build1.example.com` in `%USERPROFILE%\.ssh\config.local`.

### WSL

WSL distros are ordinary managed Linux hosts, reached through the AlmaLinux-9 profile in Windows Terminal or Warp (or `wsl.exe`). `bootstrap.sh` detects WSL (`$WSL_DISTRO_NAME`, `/proc/version`) and the rest of the flow is unchanged. Inside the distro:

```bash
sudo dnf install -y curl git tar python3 python3-pip    # RHEL / AlmaLinux / Fedora
sudo apt install -y curl git tar python3 python3-pip   # Debian / Ubuntu
curl -fsSL https://raw.githubusercontent.com/ArrushC/workstation/main/bootstrap.sh | bash
```

Run it where you have sudo (the usual case); without it the system steps, `/etc/wsl.conf` included, are skipped. Two files configure WSL and the repo owns both:

- `/etc/wsl.conf` (per-distro: systemd, automount, interop, default user, `appendWindowsPath=false`): deployed on Linux hosts by `config.linux.toml` from `configs/wsl/wsl.conf` (on a non-WSL host nothing reads it).
- `%USERPROFILE%\.wslconfig` (VM memory, CPU, networking, all distros): deployed on the Windows host by a `copy` dotfile from `dotfiles/wslconfig`. It enables `autoMemoryReclaim=gradual` and pre-opts into `sparseVhd=true`.

Both need `wsl --shutdown` from a Windows terminal to take effect. `bootstrap.ps1` prints that reminder when `.wslconfig` changes; on Linux, remember it yourself after a `/etc/wsl.conf` change. WSL tabs open in `~` because the WSL Terminal fragment launches `wsl.exe -d AlmaLinux-9 --cd ~`. Every tracked shell exports `COLORTERM=truecolor`, so 24-bit color works in Windows Terminal. Keep long-lived work in a zellij session.

### Containers (Docker Engine on Linux, Kiri on Windows and WSL)

`docker`, `docker compose` and `docker buildx` are the commands everywhere; what answers them depends on the host.

**A Linux host that isn't WSL** gets Docker Engine. `ws update` (the `post-packages` hook, `tasks/docker-engine`) adds Docker's dnf repository, installs `docker-ce`, `docker-ce-cli`, `containerd.io` and the buildx and compose plugins, enables and starts `docker.service`, and adds you to the `docker` group so `docker` works without sudo from your next login (`newgrp docker` for the current shell). That membership is root on the host. Docker's release key is checked against a pinned fingerprint before anything is installed, and the repo file names that local key. It asks for sudo only when something is missing; a host bootstrapped without sudo (`sudo = "no"`), one that isn't RHEL-family, and one where `podman-docker` already answers to `docker` are left alone, each with a line saying so. The daemon's own configuration is yours: the task never writes `/etc/docker/daemon.json`. On EL8, `containerd.io` conflicts with the `runc` that podman and buildah bring: remove those first, or the install stops with dnf's message and the bootstrap carries on.

**A Windows host and its WSL distro** use Kiri instead. [Kiri](https://runkiri.com) is the container engine on a Windows host: a window (containers, images, volumes, Compose projects) over an engine that runs in a WSL distro of its own, `kiri`. It serves the Docker API, so `docker`, `docker compose` and `docker buildx` are the commands, on Windows and in the WSL distro. No Docker Desktop and no Docker Engine in the distro.

**Windows.** On a host with a WSL distro, the post-tools hook (`bootstrap.ps1`, `ws update`) installs Kiri per-user, with no UAC prompt, only when it is missing (`scripts/kiri.ps1`: it reads Kiri's release feed, checks the MSI against the feed's SHA-256 and runs it silently; Kiri's installers aren't code-signed yet, so that checksum is the check). From then on Kiri updates itself. Its first-run setup is a window and can't be scripted: open Kiri once from the Start menu and choose **Kiri Linux** as its distro (its own small one, never your development distro). Until that is done the hook prints `kiri: open Kiri once to finish its setup`. The hook never switches on Kiri's Kubernetes or sharing. If it can't install, it prints `kiri: Kiri was not installed: <reason>` and the bootstrap carries on.

**WSL.** Kiri 0.2.2 gives other distros no socket, and a Linux docker client can't open its named pipe (`\\.\pipe\kiri`). So in the distro `docker` is `~/.local/bin/kiri-docker`, which runs Kiri's own Windows CLI through WSL interop on the `kiri` context. `ws update` in the distro makes the link (`tasks/kiri`, the `final` hook) once Kiri is installed on Windows; on a Linux host that isn't WSL it does nothing. What differs from a Linux client:

- **Bind mounts and Compose projects sit on a Windows drive** (`/mnt/c/...`). Kiri can't see the distro's own filesystem: it mounts an empty directory for a Linux path, with no error.
- **Compose reads Windows' environment.** Only variables named in `WSLENV` cross; the wrapper adds `DOCKER_CONTEXT`, `COMPOSE_PROJECT_NAME`, `COMPOSE_PROFILES` and `COMPOSE_FILE`. For a `${MY_VAR}` in a compose file: `export WSLENV=MY_VAR:$WSLENV`.
- **Nothing listens on `/var/run/docker.sock`.** A program that opens the socket itself (lazydocker, dive, Testcontainers) doesn't reach Kiri from the distro.
- **A process with a bare PATH** (a systemd unit, cron) doesn't find `~/.local/bin/docker`: name it in full.

**A WSL distro that already runs Docker Engine.** The repo never installs one there, but an older setup may have. `tasks/kiri` then leaves `docker` alone and says so: moving containers, images and volumes is yours to decide, and `kiri-docker` reaches Kiri meanwhile. The two engines can't share a WSL session, though: every distro uses one network stack, and dockerd's iptables rules (FORWARD policy `DROP`) drop the traffic of Kiri's bridges, so Kiri's containers reach neither each other nor the internet while published ports still answer. To move over:

1. Save what the old engine holds: `docker save` the images you built, and for each volume `docker run --rm -v <volume>:/v:ro <image> tar --numeric-owner -C /v -cpf - .` into a file outside both engines, with the containers that write to it stopped.
2. Load them into Kiri: `kiri-docker load < image.tar`; `kiri-docker volume create <the same name>`, with Compose's `com.docker.compose.project` and `com.docker.compose.volume` labels for a Compose volume, then pipe the archive into `kiri-docker run --rm -i -v <volume>:/v <image> tar --numeric-owner -C /v -xpf -`.
3. `kiri-docker compose up -d` in each project (on `/mnt/c`). Published ports work at once; to test container networking before the old engine is gone, `sudo iptables -I DOCKER-USER -i kiri+ -j ACCEPT` and the same with `-o kiri+` (both vanish with the WSL session).
4. `sudo systemctl disable --now docker.service docker.socket containerd.service`, `wsl --shutdown` from Windows, and remove the packages (`sudo dnf remove docker-ce docker-ce-cli containerd.io docker-buildx-plugin docker-compose-plugin docker-ce-rootless-extras`). The next `ws update` links `docker`.

A file a container keeps outside its volumes (a key in its writable layer, say) doesn't travel with the volume: `docker diff <container>` on the old engine lists them.

### Terminals (Warp, Windows Terminal and WezTerm)

Warp is the day-to-day Windows terminal and opens into AlmaLinux-9 (WSL zsh). Its "+" menu (CTRL+ALT+L) lists the generated Tab Configs. Windows Terminal stays fully configured because Warp cannot run Nushell (its supported shells are PowerShell, WSL2 and Git Bash) and cannot take Windows' default-terminal role. Warp skips the shell-side fzf, atuin, starship, shift-select and fzf-tab wiring (`TERM_PROGRAM=WarpTerminal`), since its own editor handles those. The pane mnemonics follow zellij's pane mode (d = down, r = right) so muscle memory transfers between local panes and SSH plus zellij.

| Warp | Action |
|---|---|
| ALT+SHIFT+D / R | Split pane down / right |
| ALT+SHIFT+arrows | Move between panes |
| CTRL+SHIFT+Z | Toggle pane maximize |
| CTRL+= / - / 0 | Font size bigger / smaller / reset |
| CTRL+R | Command history search |
| CTRL+↑/↓ | Select previous / next block |
| ALT+↑/↓ | Jump between bookmarked blocks |
| CTRL+SHIFT+P | Command palette |
| CTRL+ALT+L | Tab Config palette |

| Windows Terminal | Action |
|---|---|
| ALT+SHIFT+D / R | Split pane down / right |
| ALT+SHIFT+arrows | Move pane focus (shadows the default resize) |
| CTRL+SHIFT+Z | Toggle pane zoom |
| CTRL+= / - / 0 | Font size bigger / smaller / reset |
| CTRL+C / CTRL+V | Copy / paste (CTRL+C with no selection still sends SIGINT) |
| CTRL+SHIFT+F | Find in the scrollback (regex) |
| CTRL+↑ / ↓ | Previous / next prompt mark |
| ALT+SHIFT+B | Broadcast input to every pane in the tab |

Windows Terminal's profiles are also reachable from the `wt` CLI, e.g. `wt -w 0 nt -p "PowerShell"` (new tab, current window), `wt -p "AlmaLinux-9"` (new window in the WSL distro). zsh and bash send prompt marks (OSC 133) and the working directory (OSC 7) in every terminal but Warp, over ssh too (and under WezTerm a `user@host:dir` title), plus OSC 9;9 for Windows Terminal; Nushell sends the marks and OSC 9;9 (OSC 7 in WezTerm), and PowerShell the working directory. Long commands show taskbar progress under Windows Terminal and WezTerm (a tab mark there). zellij keeps all of these to itself.

WezTerm (the nightly build its project recommends, per-user without UAC: `scripts/wezterm-nightly.ps1` downloads it only when WezTerm publishes a new build and installs it only when that build's version is new (WezTerm rebuilds the nightly daily), checks it against WezTerm's published SHA256, refuses a build that can't load this config (keeping the installed one), keeps the Start Menu shortcut on `%LOCALAPPDATA%\workstation\wezterm\current`, puts that folder on the User PATH for the `wezterm` CLI, creates `%APPDATA%\wezterm` for the command palette's recent commands, and registers WezTerm's toast id, without which Windows drops its notifications) loads `dotfiles/config/wezterm/wezterm.lua`, and the modules it links beside it (appearance, wsl, sshconfig, domains, status, tabs, actions, keys), straight from the checkout through `WEZTERM_CONFIG_FILE`, so a save in any of them or a `ws update` reloads it: Catppuccin Mocha with the mauve accent (the cursor too: a bar that fades out and back in, solid while you type), JetBrainsMono NFM 10.5, Nushell first, Windows Terminal's keys above, and no title bar (move the window with CTRL+SHIFT+drag or WIN+drag). WSL tabs start in `~`. CTRL+SHIFT+T, the `+` button and splits open in the current tab's folder, or in `~` when a WSL tab's folder isn't in the distro (before its first prompt, or after an `ssh`), and in an SSH tab they run its `ssh` again (CTRL+ALT+T opens a local shell there instead, in the folder `ssh` started from); middle-clicking `+` lists the tabs and right-clicking it opens the launcher. The tab bar sits at the bottom. Its right end is a footer: COPY, SEARCH or RESIZE while those modes run, an SSH tab's host (and its zellij session, in a wide window) or the host a WSL tab has ssh'd to, the pane's line count, the battery and the time. An SSH tab (the launcher's, or `ssh` typed in a tab) is named after its host and takes that host's colour, one per machine whether it's reached by its `~/.ssh/config.local` alias or its real name (a WSL tab that has run `ssh` there too, even to a host without this setup that only sets a `user@host` title); a WSL tab otherwise takes its distro's colour. The tab you were on before is underlined: ALT+0 goes back to it, as closing a tab does. A tab is marked when its bell rang while you were elsewhere, with OSC 9;4 progress, or with a dot for output you haven't seen; a BEL also flashes the cursor. Each pane keeps a million lines of scrollback (CTRL+SHIFT+K clears one). CTRL+SHIFT+H lists every key, including CTRL+ALT+L for the launcher (Nushell, PowerShell, cmd, AlmaLinux-9 and an `SSH: <host>` entry per `~/.ssh/config.local` host that attaches zellij), CTRL+ALT+S for those SSH hosts (type to filter; pick one to connect to it in a new tab, edit it or delete it, which asks first, or add one: you're asked in turn for its name, its address as `[user@]host[:port]` and an optional note, the comment under its `Host` line, each prefilled when editing; Esc saves nothing. Only that host's lines change: its other settings, your comments and the rest of the file stay as they are, a new host goes before any `Host *` or `Match` block, and the launcher lists the change at once), CTRL+UP / DOWN (SHIFT too) to jump between prompts, CTRL+SHIFT+E to rename a tab, CTRL+SHIFT+W to close one (closing a tab or the window never asks), CTRL+SHIFT+S for a fuzzy tab list, ALT+0 for the previous tab, CTRL+SHIFT+Q to pick a pane by letter, ALT+SHIFT+S for resize mode, CTRL+SHIFT+F5 to reconnect an SSH tab, CTRL+SHIFT+A to copy the whole scrollback, CTRL+SHIFT+O to open it in helix, CTRL+SHIFT+G to pick a `file:line` on screen and open it in helix, and CTRL+SHIFT+Y to pick a commit SHA into the prompt. With the mouse, a selection is copied (the footer says so), CTRL+click opens a link (a `file://` one from `l` or `ll` opens in helix on the machine that printed it), SHIFT+click does too inside zellij, and CTRL+triple-click copies one command's output. Copy and paste are CTRL+SHIFT+C (or CTRL+INSERT) / V, so CTRL+V still reaches the shell or editor. Apps that ask for kitty's keyboard protocol (helix) get it. Under WezTerm, `~/.claude/notify.sh` raises Claude Code's toasts through WezTerm (OSC 777), which skips the pane you're looking at, even from a host over ssh. WezTerm sends `TERM=wezterm`, whose terminfo entry adds truecolor, undercurl and the OSC 52 clipboard over `xterm-256color`; a full bootstrap compiles it into `~/.terminfo` on every Linux host (`tasks/wezterm-terminfo`). Where the entry is missing, `xterm-256color` stands in: zshrc and bashrc switch to it, `sudo` runs with it (root can't see `~/.terminfo`), `ssh` asks the host first (BatchMode, so a host that wants a password gets `xterm-256color` until a multiplexed connection exists; `command ssh` skips the check), the launcher's SSH entries check on the host, as does an SSH tab's `ssh` run again from WezTerm (a new tab, a split or CTRL+SHIFT+F5; one without a remote command runs a login shell after the check), and Nushell and PowerShell switch to it because Windows has no terminfo database. `mise run health` reports the entry, and on a WSL host also the Windows nightly, its Start Menu shortcut, its toast id, `%APPDATA%\wezterm`, `WEZTERM_CONFIG_FILE` and the PATH entry; the weekly version-bump PR re-vendors the entry when WezTerm changes it.

### Shell prompt and completion

Starship draws the prompt. At the zsh prompt, SHIFT+arrows select text (SHIFT+←/→ by character, CTRL+SHIFT+←/→ by word, SHIFT+HOME/END to line ends, type to replace, BACKSPACE to delete, ALT+W / CTRL+W / CTRL+Y copy / cut / paste, copy also reaching the system clipboard over OSC 52). Five pinned, vendored plugins load from `~/.config/zsh/plugins/`:

| Plugin | What it does |
|---|---|
| zsh-autosuggestions | Greyed suggestion from history; → or End accepts |
| zsh-syntax-highlighting | Live command coloring (Catppuccin Mocha) |
| fzf-tab | Tab becomes an fzf picker with bat/eza previews; `<` / `>` switch groups |
| zsh-history-substring-search | Type part of a command, ↑ / ↓ walk matches |
| zsh-you-should-use | Reminds you of an alias after you type the long form |

Key map: Ctrl-R atuin history · ↑/↓ substring search · → accept suggestion · Tab fzf completion · Shift+arrows select · Ctrl/Alt+←/→ by word · Delete, Insert, Home/End · PageUp/PageDown history starting with what's typed, in bash too. Words stop at `/`, `-` and `.`, as in bash and Nushell; Ctrl-W deletes back to a space. Directory navigation: `z`/`zi` (zoxide), `br` (broot), `y` (yazi), `nn` (nnn). atuin and the plugins are zsh-only; bash keeps system completion and readline history search on ↑/↓, and `br`/`y`/`nn` work in both.

The repo's own scripts complete their flags: `bootstrap.sh` in zsh and bash, `bootstrap.ps1` in Nushell (kept in step by `scripts/check-invariants.sh`).

**Greeting (Linux).** A new terminal window or SSH login prints a [fastfetch](https://github.com/fastfetch-cli/fastfetch) summary in Catppuccin Mocha: the distro logo beside system (OS, kernel, OS age, uptime, load, IP), software (shell, python / node / go versions), hardware (CPU, memory and swap bars) and storage (`/`, `/home`, the Windows C: drive) groups, about 30 ms. Plain `fastfetch` prints the same. It stays quiet in zellij panes, nested shells, Claude Code and piped output, and drops the logo below 105 columns. Turn it off with `WORKSTATION_FASTFETCH=0` in `~/.zshrc.local` (or `~/.bashrc.local`); change the layout with `ws edit ~/.config/fastfetch/config.jsonc`.

**Themes.** Everything draws in Catppuccin Mocha with a mauve accent. That covers the prompt, zellij, zsh highlighting, fzf, delta, helix, `ls` colours and fastfetch; bat, eza, yazi and atuin on both OSes; and btop, lazygit, lazydocker, glow, k9s, gitui, tv and broot on Linux. The theme files are vendored under `dotfiles/config/<tool>/`, with provenance and bump steps in each `.vendor`. A tool's own config file stays the tool's: mise adds one line to it (bat, btop) or a marked block (atuin `[theme]`, lazygit and lazydocker `gui:`, tv `[ui.theme_overrides]`). Put your own settings under those keys in the block's source in `dotfiles/config/<tool>/`, not in a second copy of the key in the live file, which is a parse error. k9s and glow are selected by `K9S_SKIN` and a `glow -s` alias in the rc files, and broot by `tasks/broot-skin` on a full bootstrap. A theme you pick inside btop is replaced by Mocha again on the next apply.

## Daily use

`ws <command>` is the primary interface. The same workflow commands exist in bash and zsh on Linux and in Nushell and PowerShell on Windows (`dotfiles/zshrc.tera`, `dotfiles/bashrc.tera`, and the Windows profiles):

| Command | What it does |
|---|---|
| `ws edit <path>` | `mise dot edit`: edit a dotfile's source (`ws edit ~/.zshrc`, `ws edit $PROFILE`) |
| `ws diff` | `mise dot diff`: preview pending changes to `$HOME` |
| `ws apply` | Apply tracked state to `$HOME` (`ws apply`, the same program in every shell). A file the apply would overwrite that was edited here since the last deploy (whether or not the repo changed too), or that differs with no baseline to say which side changed, is shown with its diff first, and `ws apply` asks; it refuses when it can't ask. After a yes it checks again: if one of those files changed while it waited, another became at risk, or what would replace one changed (for a template, mise renders it again, so its `.tera` file or a variable it uses), nothing is applied and you review it afresh. Then it backs the files up itself and applies only if that worked; a few milliseconds still pass between that last check and mise's write. A repo change you haven't edited past, a mode difference, a missing file or an entry whose source is missing (mise then stops the whole apply) applies without asking. It also refuses if mise resolved a config root other than your home, and if something of the wrong kind is in the way (a directory where the repo has a file, or a file where it has a directory): mise would replace that whole, so move it aside first. A template mise can show no text diff for (a live file that isn't valid UTF-8) is asked about without a diff, and a yes then covers whatever mise writes there. It says which way its check went: `checked N managed file(s): no local edit would be overwritten`, or a warning that the check couldn't run (`mise dot status` failed, a file couldn't be read), in which case it applies anyway, as `ws apply` always has, and mise reports the real problem. A refusal exits 1 in every shell; otherwise `ws apply` exits with mise's status. Before mise's Python is installed `ws apply` can't run, and says so with the raw command. The raw `mise bootstrap --only dotfiles --yes` skips the check and overwrites without asking; its `pre-dotfiles` hook backs up what it would overwrite first, and stops the apply if it can't (below). |
| `ws record` | `mise dot add --changed`: record an edited copy-mode file back to its source |
| `ws status` | `mise dot status`: every managed file and its state. In Nushell and PowerShell it is a table of `target`, `mode` and `state` to filter (`ws status \| where state == differs`); an argument goes to mise's text output instead (`ws status --json`) |
| `ws update` | `mise run update`: `git pull --ff-only --prune` (dropping the `origin/*` branches GitHub no longer has, such as a merged PR's), then `mise bootstrap`, which installs the tools too (system steps per the saved `sudo`) |
| `ws help` | Print the workstation cheatsheet (the `ws*` commands, shell shortcuts and per-host files), from the same catalogue `ws` searches |
| `ws` | The searchable palette, `ws reconcile` (review dotfile changes) and `ws open` (project workspaces): see [below](#ws-the-palette-dotfile-reconciliation-and-project-workspaces) |

Workstation configuration commands pin `mise -C` to the host's own home, so it acts on this host's checkout from any directory. (mise finds its config root by walking up from the current directory, and a stray `.config/mise` on that path, such as a Windows drive mount under WSL, would otherwise be managed instead.) `ws apply` also refuses if mise resolves a different config root. The Windows versions cover what differs there: `ws update` is the same pull plus a dotfiles-and-tools bootstrap, and mise itself and the GUI apps are left to `bootstrap.ps1`.

Compatibility shortcuts still forward to the same commands; they contain no workflow logic:

| Shortcut | Canonical command |
|---|---|
| `wse` | `ws edit` |
| `wsd` | `ws diff` |
| `wss` | `ws status` |
| `wsr` | `ws record` |
| `wsu` | `ws update` |
| `wsa` | `ws apply` |
| `wsh` | `ws help` |

`ws --help` lists subcommands. `ws help` prints the cheatsheet for this shell and `ws actions [--json] [words]` every action this host can run and what it runs (both from `scripts/ws/actions.toml`; a faulty entry is named on stderr). `ws <command> --help` explains a command; for mise-owned
operations it shows mise's help. Completion uses the shared command registry: Tab after `ws` in zsh,
bash, Nushell and PowerShell asks `ws complete` for subcommands, flags, project names and dotfile targets
(Windows PowerShell 5.1 offers no flags: it never asks a completer about a word beginning `-`). Linux updates
run the existing `update` mise task; Windows uses `update-windows`, which pulls and then runs
`mise bootstrap --only dotfiles,tools`. Flags pass through. `ws health --report` runs the mise
health task without the interactive repair picker.

**Editing dotfiles.** A deployed file is an independent copy. Editing `~/.claude/CLAUDE.md` (by hand or by an agent) does not touch `dotfiles/`, and the next `ws apply` overwrites it unless you record it first. Either edit the source with `ws edit <path>`, or record a live edit: `ws record` for a file entry, and for a directory entry (`~/.claude/agents`, `~/.claude/commands`, `~/.claude/hooks`, `~/.claude/skills`, `~/.config/zellij`, `~/.config/zsh/completions`, `~/.config/gdb`, `~/.local/bin`) name the directory itself, because `--changed` does not look inside them:

```bash
mise dot add ~/.claude/agents
```

`mise dot add <directory>` replaces the source directory's contents (a source-only `.gitkeep` drops out, which is harmless once the directory has real files). `ws reconcile` records one file inside a directory entry instead, and says which side changed. Then commit and push:

```bash
cd ~/.config/mise && git add -A && git commit -m "update zshrc" && git push
```

**Per-machine overrides** (untracked, sourced last): `~/.zshrc.local` (or `~/.bashrc.local`), `Microsoft.PowerShell_profile.local.ps1` on Windows, and `~/.ssh/config.local` on both.

Example: `export GOPATH="/opt/go"` in `~/.zshrc.local`.

**Health and updates.** `mise run health` prints one row per check with the exact repair command: the config set and the system steps, `mise bootstrap status --missing`, toolbelt completeness (only cht.sh is lazy: `mise install` skips it and its first run installs it), free disk space where mise installs tools (a warning below 2 GB), `miserc.toml`, pueued, python-env, extras (Claude Code, vcpkg, fonts), the zjstatus plugin, WezTerm (the terminfo entry; from WSL, the Windows nightly and its toast id), the login shell, dotfiles drift, and a dirty checkout (which would block the next `ws update`). `ws health` runs the same report, then offers the repair action for each failing or warning row (it asks before changing anything). `mise run check-updates` is the update scan. To update another host, SSH in (`ssh -t`, since dnf and `/etc` files can prompt for sudo) and run `ws update` there.

**Re-provisioning by hand.** `mise bootstrap` works from any directory because this checkout is mise's global config:

```bash
mise bootstrap --yes                   # full re-provision
mise bootstrap plan                    # dry run: print the plan, change nothing
mise bootstrap status --missing        # read-only: only what's missing/drifted
mise bootstrap --only packages --yes   # narrow to one phase
```

`plan` and `status` never need sudo. Only the packages phase and the `/etc` files it writes elevate (mise re-execs itself with sudo, one password prompt for the whole dnf batch).

**Runtimes.** Node, Go, uv, Python, the language servers and everything else come from mise. Interactive shells see them via `mise activate`; non-interactive ones (`ssh host cmd`, IDEs) via the shims exported from `~/.zshenv` and `~/.bashrc`. In zsh, mise's hook re-runs only when something it reads changes: a project config file between the current directory and `/`, the global config, the installed tools, trusted configs or a `MISE_*` variable. So `cd` outside a project skips the ~100 ms it costs to re-resolve every tool. `WORKSTATION_MISE_GATE=0` in `~/.zshrc.local` restores mise's own hooks. `mise install <tool>` installs one, `mise uninstall <tool>` removes one.

**Python env.** `wpy script.py` (or `#!/usr/bin/env wpy`) runs the shared scripting environment on mise's Python. Requirements are exact pins in `environments/python/pyproject.toml`, with transitive dependencies in `uv.lock`. Bootstrap and `ws update` synchronize the same lock on Linux and Windows. Installations build at a new generation path and smoke-test imports before publishing `wpy`, `textual` and `typer` launchers. If the build or smoke test fails, the launchers and the published generation are left as they were. Each launcher is replaced atomically, but the set isn't: if writing one fails, earlier ones may already run the new, checked generation while `current.json` still names the old one. Every generation stays on disk either way; rerun the sync (`mise run tool-env`, Windows `mise run tool-env-win`) to finish publishing, and it reuses the checked generation. Rebuild from the same lock:

```bash
mise run python-env --rebuild   # Linux: repair from the committed lock
```

Superseded generations stay for rollback: reverting a lock change (same runtime and `tool-env.py`) republishes its kept generation without a download. Updates also leave the previous mise runtimes installed, because a kept generation may still run on them. Reclaim both once the new environments work: `mise run tool-env --clean` (Windows: `mise run tool-env-win --clean`) syncs, deletes every generation but the published one, then runs `mise prune`. If a generation can't be deleted (usually something still runs from it on Windows), it names it, exits 1 and skips `mise prune`, so the generations left on disk keep their runtimes; run it again later. `mise -C ~ x -- python3 ~/.config/mise/scripts/tool-env.py status` (the health report's "dependency envs" row) says what is published and what `--clean` would remove.

<a id="herdr-core"></a>**herdr-core (`hc`).** Each Linux host keeps its shells in [herdr-core](https://github.com/herdrdev/herdr-core), a small per-user service: a shell there outlives the terminal, the SSH connection and the app that showed it. It replaced zellij and the herdr TUI.

- **Connect:** `ssh -t <user>@<host> hcs main` (what the SSH launchers run). `hcs [name]` attaches to the kept shell of that name, starting it first when there is none; `main` is the default. CTRL+\ detaches and leaves it running. Typing `exit` ends it.
- **More than one:** herdr-core draws nothing, so the terminal's own tabs and splits are the panes. In WezTerm, a new tab or split from an SSH tab is a shell of its own on that host (`hcs --new`). Bare `hc` lists every live terminal and attaches to the one you pick; `hc ls` only lists.
- **Projects:** `ws open` gives each project a kept shell of its own, in its directory (below).
- **Scrollback and clipboard:** `hcs` prints the shell's last 1000 lines when it attaches (`HCS_HISTORY` changes that), so the terminal can scroll back over them; `hc read main --lines 5000 | hx` opens more in helix. Each terminal keeps about a million lines: `history_mb = 2048` in `~/.config/herdr-core/config.toml` (Windows: `%APPDATA%\herdr-core\config.toml`). herdr-core's limit is memory, not lines: a line costs about 1.65 KB at 200 columns, so a terminal that has printed a million lines holds about 1.7 GB of the core's memory until it ends; lower the number on a host short of memory. It applies to terminals started afterwards. The Herdr app has no scrollback setting of its own and shows what the core keeps. OSC 52 copies, the working directory (OSC 7), titles and notifications pass through to the terminal.
- **Something that should keep going:** `hc run --bg --name build mise run build`, then `hc attach build` or `hc read build --lines 200`.
- **After a reboot** (or a stopped core) a kept shell comes back as a fresh shell under the same name; the programs that ran in it don't. The bootstrap turns on lingering so the core outlives your last logout (herdr-core tries it too); where neither may, `hc server status` says so and names the `loginctl enable-linger` command ([Lingering](#one-setup-two-os-files)).
- **Install:** mise pins the release (`http:herdr-core`, checksum in `mise.linux.lock`) and `mise run herdr-core` (the `final` hook) copies it to `~/.local/bin/herdr-core` with `hc` beside it, swapping a running one without ending its shells. `mise run health` has a row for it.

**Herdr app (Windows).** [Herdr](https://herdr.dev) is the desktop app over the same terminals. The post-tools hook (`bootstrap.ps1`, `ws update`) installs it and herdr-core for Windows per-user, with no UAC prompt, only when they are missing (`scripts/herdr-app.ps1`: it checks each download against the SHA-256 in Herdr's release manifest and runs nothing it downloads); from then on the app updates itself and keeps herdr-core current. Open it from the Start menu. The same hook adds the WSL distro (AlmaLinux-9) to herdr-core as the machine `wsl`, with no SSH server (`hc machine add --via 'wsl.exe -d AlmaLinux-9 -e sh -c' --name wsl`), unless a machine already reaches it; the distro needs its own `ws update` first (that installs `hc` there), and until then the step prints why and tries again at the next run. Add a Linux host in the app's add-machine dialog (it lists the hosts in your SSH config), or with `hc machine add <ssh host>`. A host's `main` shell is then the one the SSH launchers attach. The hook also gives the app its look: the Catppuccin Mocha theme (`~/.config/herdr-app/themes/catppuccin-mocha.json`, a tracked dotfile) and JetBrains Mono everywhere: the Nerd Font build for terminals (`JetBrainsMono NFM`) and the plain one for the panels, where the layout's own mods draw it a step smaller so rows keep their size. They are written to the app's `settings.json` as `theme`, `font` and `ui_font` only where a key is absent, so whatever you choose in the app's Settings stays (a theme picked in the app's theme menu also wins). More tracked dotfiles add a `workstation` layout: Herdr's main layout with three clones of Herdr's mods. The tab bar (`mods/tabs-timer`) shows on each tab how long its agent has been working (`42s`, `7m`, `1h 05m`); the Spaces and Agents lists (`mods/spaces-compact`, `mods/agents-compact`) show one short line per row, the name alone; the secondary text (repo and branch, machine and detail) shows when you hover the row. The tab bar, the Agents list and each pane's header (`mods/pane-marks`) share one set of status marks: a braille spinner while an agent works, a breathing red mark when it needs you, a green check when it finished unseen, a crescent moon when idle. In the sidebar the icons move too: Claude Code's mascot acts out its agent's state, each agent to its own rhythm and with a different act from its neighbours: eight per state: working (wandering, at a laptop, pacing in thought, juggling, an idea bulb, searching with a magnifying glass, running flat out, turning cogs), needing you (hopping, waving under a `!`, a `?`, shaking with warning lights, ringing a bell, an hourglass, fretting, waving a red flag), idle (asleep, television, meditating, headphones, coffee, reading, stargazing, sunbathing in shades) and finished while you were elsewhere (party hat, fireworks, confetti, a cheer, a trophy, a balloon, a crown, dancing), and other agents' icons move the same way. A space's avatar is an 8x8 pixel sprite in its colour (37 of them: 15 from [herdr-pixel-spaces](https://github.com/pilmokim/herdr-pixel-spaces) and 22 of ours; ALT+click steps to the next) and each sprite has a character of its own (the coffee steams, the rocket burns, the cloud rains, the terminal's cursor blinks, the frog leaps) played to the space's state: at rest when idle, in full while an agent works, agitated under a red light when one needs you, and springy among gold glints when one finished. Three more mods come with the layout: CTRL+click a `.md` path in a terminal to read it rendered in a pane beside it (`mods/markdown`, files on other machines too); CTRL+click any other path in a terminal on an SSH host or the WSL distro to open it in Zed on Windows at that line (`mods/zed`; the palette's *Open this folder in Zed* opens the terminal's folder); and the palette's *Resume a Claude Code session* (`mods/sessions`) lists the saved sessions on the shown space's machine, this folder's first, and reopens one in a new tab with `claude --resume`. A space, tab or split opened under *This Computer* starts Nushell, not PowerShell: the tracked `%APPDATA%\herdr-core\config.toml` sets herdr-core's `shell` to mise's `nu.exe` shim (terminals already open keep their shell; spaces on an SSH host or the WSL distro use that machine's own; for PowerShell in one tab, type `pwsh`). Choose the layout once per host with CTRL+SHIFT+L or `herdr-app do layout.switch --name workstation`; Herdr never updates a clone, so each stays at the version it was cloned from until it is re-cloned (the `.vendor` beside each). The other machines and the rest of the app's settings are its own state; the repo leaves them alone (`hc machine rm wsl` removes that one; the next `ws update` adds it back). If it can't install, it prints `herdr: ... was not installed: <reason>` and the bootstrap carries on.

**Zellij (not installed).** zellij, its zjstatus bar and the herdr TUI are commented out in `config.linux.toml`; their configs stay tracked and deployed (`~/.config/zellij`, `~/.config/herdr/config.toml`), and the `zs` / `zr` functions, layouts and `ws open`'s zellij mode still work wherever zellij is installed. To bring it back: uncomment the `zellij` and `github:dj95/zjstatus` pins (both; `herdr` for the TUI), run `mise lock` and `ws update`, and set `mux = "zellij"` in `ws open --prefs` if `ws open` should use it. The rest of this paragraph and the zellij entries under Troubleshooting describe that setup. Connect with `ssh -t <user>@<host> zellij attach --create main`. `zs` attaches to (or creates) the `main` session, `zs <session>` a named one, `zs <session> dev` (or `zellij -l dev`) opens an editor pane left with terminal and run panes compact right, and `zs <session> ops` puts btop on top with lazyjournal and a shell below. The layout applies only when the session is created. `ws open` does this per project, in the project's directory, with a session of its own for each worktree (below). `zr <cmd>` runs a command in a floating pane (`zr lazygit`; bare `zr` gives a floating shell). The top bar is the zjstatus plugin (mode badge, numbered tabs, session name); the first session on a host asks once for its permission (press Y). Sessions, including 10 000 lines of scrollback, survive a reboot under `~/.cache/zellij/`; the config warns that this cache may hold secrets and is protected only by being user-owned and mode 700 (drop `serialize_pane_viewport` if you do not want that). Config changes need a new session: `zellij kill-session main`, then reattach.

| Bind | Action |
|---|---|
| CTRL+S | Session mode (manager, detach) |
| ALT+S | Scroll mode, then `/` to search |
| ALT+1…9 | Jump to that tab |
| ALT+H/J/K/L | Move focus between panes |
| CTRL+G | Lock / unlock (passes every key to the pane; use it in helix) |
| CTRL+T then S | Broadcast input to every pane in the tab |

Tabs rename themselves to the current directory's basename on `cd`; set `WORKSTATION_ZELLIJ_TAB_NAMES=0` in `~/.zshrc.local` to opt out.

**pueue.** The pueue daemon runs as a per-user systemd unit (`dev.mise.pueued`, declared in `config.linux.toml`): `systemctl --user status dev.mise.pueued`. With lingering on (the bootstrap enables it: [Lingering](#one-setup-two-os-files)) it keeps running after your last logout and starts at boot; without it, it stops with your last login session.

**gdb (Linux).** Plain `gdb ./a.out` is pwndbg's bundled GDB 17 (first on `PATH`) with GEF, `pwndbg ./a.out` is pwndbg, `/usr/bin/gdb` is the system gdb (16 on EL9, 8.2 on EL8), `gdb -nx` is vanilla and `nnd ./a.out` is a TUI debugger. All but the last two read `~/.gdbinit` (`dotfiles/gdbinit.tera`; a gdb too old for a setting skips just that one). It gives you:
- libstdc++'s pretty printers, and `step` that skips the STL headers. A lambda called through `std::function` or `std::sort` is skipped too, so break inside it or run `skip disable`;
- one shared history in `~/.gdb_history`, no paging and no confirmation prompts, and a pending breakpoint for a function that isn't loaded yet;
- decimal output (GEF forces hex; pwndbg keeps hex) and up to 1000 elements per print.

GEF loads only in gdb, not inside pwndbg. pwndbg no longer runs a project's `./.gdbinit` by itself: use `pwndbg -x .gdbinit`.

Debug info for system libraries comes from debuginfod.elfutils.org when that server answers within 1.5 s at startup. It covers RHEL 8 fully but AlmaLinux 9 only in part. The build IDs of the loaded objects go to sourceware.org. `DEBUGINFOD_URLS=` (empty) turns this off, and a URL list replaces the server.

**Valgrind (Linux).** `~/.valgrindrc` (`dotfiles/valgrindrc`) applies to every valgrind run, CTest and meson included. It holds only cheap defaults: 30-frame stacks, full leak reports, and kept debug info for `dlclose`d libraries. Memcheck options in it are written `--memcheck:…`, so other tools still start. The file can't hold `#` comments. `vgm ./prog` is the thorough run: it adds `--track-origins=yes` (where each uninitialised value came from; about 2x slower, +100 MB) and `--track-fds=yes` (leaked file descriptors).

```bash
vgm ./prog                                     # memcheck + origins + fd report
valgrind --tool=massif --massif-out-file=massif.out ./prog && ms_print massif.out | less
valgrind --tool=callgrind --callgrind-out-file=cg.out ./prog && callgrind_annotate cg.out | less
valgrind --tool=helgrind ./prog                # data races and lock order (or --tool=drd)
valgrind --trace-children=yes --log-file=vg.%p.log ./script.sh   # one log per process
valgrind --gen-suppressions=all ./prog         # print a suppression for each error
```

To debug under Memcheck:
1. Run `valgrind --vgdb-error=0 ./prog`. Use `=1` instead to run to the first error.
2. In another pane, run `/usr/bin/gdb -nx ./prog -ex 'target remote | vgdb'`. `continue` stops at each error, and `monitor leak_check full` queries Memcheck live.

For an interpreter, add `--errors-for-leak-kinds=definite --show-leak-kinds=definite`: Python alone reports thousands of "possibly lost" blocks. A cloned project's `./.valgrindrc` overrides yours; `valgrind --command-line-only=yes` ignores every rc file.

**Helix for C/C++ (Linux).** helix has no plugins, so what Neovim does with them is a few keys that run the tools already installed. Windows keeps helix's defaults (the keys run `sh`, and it has no gdb).
- **Code:** the language server is clice, the one Zed, Winc (`~/.config/winc/config.json`, a template naming clice's fixed path) and Claude Code use here, so they all share the index it keeps in the project's `.clice/` (ignored by git on every Linux host). It reads `compile_commands.json`, the project's `.clang-tidy` and its own `clice.toml`, and gives diagnostics, completion, inlay hints, rename and the `g` jumps. clangd stays configured with Neovim's flags: a project goes back to it with `language-servers = ["clangd"]` for `c` and `cpp` in its `.helix/languages.toml`.
- **Build:** `space m m` runs the project's build into a scratch buffer: `cmake --build build` or `meson compile -C build` for a configured `build/`, else configure and build from `CMakeLists.txt` or `meson.build`, else `make` (`~/.local/bin/hx-build`, the same choice as Neovim's `:Make`; `:insert-output hx-build <command>` runs something else). There is no quickfix list: put the cursor on a `file:line:col` in that buffer and `space m o` opens it there. `space D` lists what clangd reports for the open files.
- **Debug:** `space G` is helix's debugger menu (experimental upstream: breakpoints, stepping, variables, no watches). Here it runs gdb's own DAP server instead of lldb-dap, with Neovim's flags: `space G b` toggles a breakpoint, `:debug-start binary <program>` (or `space G l`) starts it. It needs GDB 14 or newer, which `gdb` on PATH is (pwndbg's) on every host.
- **Git and files:** `space m g` opens lazygit and `space m y` opens yazi at the current file; the file chosen in yazi opens in helix, and `q` returns to where you were. `space g` lists changed files and `space e` is the built-in file explorer.

**Neovim.** `nvim` is a second editor next to helix (`$EDITOR`), set up for C/C++ in `dotfiles/config/nvim`. On Windows the same config deploys to `%LOCALAPPDATA%\nvim`, with llvm-mingw (clang, clangd, clang-format, lldb-dap; no admin) as the toolchain, and `ws update`'s post-tools hook installs the plugins. It uses Neovim 0.12's built-in `vim.pack` with 25 plugins pinned in `nvim-pack-lock.json`. It downloads no tools: clangd, gdb, lldb-dap, clang-format and the language servers are the ones already installed. It looks and behaves like helix where that makes sense: Catppuccin Mocha with the mauve accent, relative numbers, rulers at 80/120, `╎` indent guides, an always-on buffer line, helix's statusline fields and cursor shapes, `<C-s>` to save, and auto-save when the terminal loses focus or you leave a buffer (`<leader>ua` toggles; auto-saves never reformat).
- **Code:** clangd with clang-tidy and inlay hints. `gd` goes to the definition, `<leader>cd`/`<leader>cr` peek at the definition and references, a lightbulb marks lines with a code action, `<leader>ch` switches between source and header, `<leader>cn` writes a Doxygen comment for the function under the cursor, and `<leader>cf` runs clang-format, which also runs on save in projects with a `.clang-format`.
- **Edit:** brackets and quotes close themselves; `sa`/`sd`/`sr` add, delete and replace surroundings; `af`/`if` (function), `at` (type), `aa` (argument), `ac` (comment), `ao` (loop or condition) select, and `]f`/`[f` move. `<leader>uu` opens the undo tree. In files without a language server, other occurrences of the word under the cursor are underlined (mini.cursorword); clangd highlights a symbol's real uses instead.
- **Build and debug:** `:Make` (or `<leader>mm`) runs cmake, meson or make into the quickfix list, and `:Run` (`<leader>mr`) runs the program in a split. `:CMakeConfigure` also writes `compile_commands.json`, which clangd needs. F5, F9 and F10–F12 drive gdb's own DAP (lldb-dap is the second choice).
- **Find and git:** fzf-lua, with `<leader>f` for files, `<leader>/` to grep, `<leader>xt` for TODO comments and `<leader>xx` for every diagnostic. `-` opens the directory as a buffer. `<leader>gd` diffs the working tree and `<leader>gh` shows a file's history (diffview).
- **Layout, sessions and clipboard:** in a project, a file tree (`<leader>E`; it follows the current file and shows git and diagnostic marks), an outline (`<leader>o`), breadcrumbs (`<leader>;`) and a terminal panel (`<C-/>` or `<leader>T`). `<leader>ui` toggles the side panels, and the ones left open come back next time. Each directory's open files are saved on exit: a bare `nvim` or `nvim <dir>` restores them (else a start screen), and `<leader>p` switches projects. `<leader>y` copies over OSC 52; paste with the terminal's paste key. Lock zellij (Ctrl+G) inside nvim.

Plugins install only from the `nvim-plugins` task (the `final` hook, so `ws update` too) or `:PackInstall`, never at startup: a failed clone would empty the lockfile. To update, run `:PackUpdate`, review, `:write`, then `ws record` and commit. Per-host additions go in `~/.config/nvim/lua/ws/local.lua`.

**Claude Code.** Every host gets the Catppuccin Mocha theme (`~/.claude/themes/catppuccin-mocha.json`, selected by `settings.enforced.json`, so a `/theme` change reverts at the next `ws update`): the mauve accent and logo, Mocha's text and greys, green, red and yellow for success, errors and warnings, sapphire plan mode, pink accept-edits, peach fast mode, and delta's diff colours from `git diff`. A session started before `~/.claude/themes` existed keeps the default theme until it restarts once. Idle compaction is off (`"idleCompaction": false`, enforced the same way): Claude Code doesn't summarise a long conversation by itself while a session sits idle. Auto-compaction at the context limit and `/compact` are unchanged. The status line matches. It is [CCometixLine](https://github.com/Haleclipse/CCometixLine) (`ccline`), one static binary that mise installs, so a refresh takes about 10 ms and starts no Node. Claude Code runs it as `~/.claude/ccline/ccline`, which `ws update` links to mise's install (Windows: copies it), because plain `ccline` can resolve to mise's shim, and that starts mise on every refresh. It draws one powerline row in Mocha's colours in truecolor: the folder on mauve, the model on surface1, the thinking effort on green, the context used on red, and on a subscription login the 5-hour and 7-day usage with their reset times on peach and yellow (those two appear after a session's first response). The row is about 190 columns wide and leaves 40 free for Claude Code's own notices; in a narrower terminal it wraps, then shortens, then drops segments. `settings.enforced.json` sets the command, so a change made in `/statusline` or on `ccline -c`'s Claude Code page reverts at the next `ws update`. Its config is `~/.claude/ccline/config.toml`: change it with `wse` (the source is `dotfiles/claude/ccline/config.toml`), and it shows on the next refresh. If ccline can't read the file it draws its default row ending in `! config`. To keep a different one on a single host, disable the entry in that host's `config.local.toml` (`"~/.claude/ccline/config.toml" = { source = "dotfiles/claude/ccline/config.toml", mode = "copy", enabled = false }` under `[dotfiles]`). `~/.claude/keybindings.json` adds a CTRL+X chord for each default that zellij or WezTerm takes first, and keeps the defaults: CTRL+X T the todo list, O the transcript, S stash the prompt, M the model picker, F fast mode, U undo, L redraw the screen. The enforced plugins are superpowers, CLAUDE.md management, Claude Code setup, code review, context7, GitHub, Microsoft docs, hookify, frontend design and `workstation-lsp`, which runs every language server. For C/C++ that is [clice](https://github.com/clice-io/clice) (`clice serve`), which mise installs on both OSes. The official clangd-lsp plugin would start a second C/C++ server for the same files, so it's off. On Linux, `~/.claude/skills/gob` is [gob](https://github.com/juanibiapina/gob)'s own skill, at the installed gob's release (the weekly version-bump PR moves both together), so Claude Code starts dev servers, watchers and long builds as gob jobs that it and you can both check on later (`gob list`, `gob logs <id>`, `gob tui`). Windows has no gob build, so it gets neither.

**Claude Code mods.** Three [mods](https://code.claude.com/docs/en/plugins/mods/overview) (plugins whose TypeScript runs inside Claude Code) live in this repo's `.claude/skills/`, so they are project-level: Claude Code loads them in a session in this checkout (WSL or Windows) and in no other project, and a `git pull` (so `ws update`) updates them. The first session in a checkout asks you to trust the folder; they load once you accept (on Windows, the first time you start Claude Code in `%USERPROFILE%\.config\mise`).

- `workstation-sync` draws a band above the prompt: `workstation  ✓ main cafe863  ·  ✓ dotfiles  ·  ✓ Windows`. It says whether this host's checkout is at `origin/main` (else `run ws update`), whether `mise dot status` finds drift, and, from WSL, whether the Windows checkout is at `origin/main` too (`run ws update there`). On a branch it shows the PR's checks instead: running, failed (named) or passed, with `/ship` once GitHub can merge it. It looks when the session starts, every minute, and after each turn or slash command (so right after `/ship`); a `?` means that look failed. `[-]` at its right end folds it away.
- `/ship [pr]` squash-merges the branch's PR (or PR *pr*), deletes the branch and pulls `main`, but only when every check passed on the PR's head, they started after `main` last moved (GitHub doesn't re-run a PR's checks when `main` moves), the tree is clean and GitHub calls it mergeable. Two things it sorts out itself: when `main` has moved under the PR (shipping one PR does that to every other open one) it merges `main` into the branch once, which restarts CI; and while checks are running or not there yet it waits, up to 20 minutes, with a line under the prompt saying what for. `main` being ahead only by `disk-budget.toml` (a workflow commits it after a toolbelt change) doesn't count as moved. Anything else (a failed check, a conflict, workflows GitHub holds for approval) it names, and merges nothing. It merges only when you type it: a `/ship` from Claude, another plugin or `claude -p` is refused. A PR that changes `/ship` itself is the exception to the pull: run from the PR's branch, `gh` switches to `main` and pulls it as part of the merge; run from `main`, `/ship` leaves the pull to you (pulling would reload `/ship` while it runs).
- `workstation-lint-fold` folds a passing run of `scripts/check-invariants.sh` in a Bash result to one line before Claude reads it (a run is about 130 lines), keeping any skipped-check notes. A failing run reaches Claude whole, and the transcript (CTRL+O) still shows every line.

`claude plugin test .claude/skills/<mod>` runs a mod's tests; lint runs them and `claude plugin validate --strict` where `claude` is installed. A branch that changes a mod is live in this checkout as soon as it is checked out. To turn one off, disable it in `/plugin`.

**jcode.** [jcode](https://jcode.sh) is a Rust coding-agent harness built for many agents at once. Run `jcode` for a session, or `jcode serve` for a persistent server that `jcode connect` attaches to. It installs from its release on both OSes, and the weekly bump moves the pin.
- **Self-update and telemetry are off.** jcode's own self-update would fight the pin, and its usage telemetry (on by default) includes the email of any provider account you sign in with. `JCODE_NO_AUTO_UPDATE` and `JCODE_NO_TELEMETRY` in `config.toml`'s `[env]` turn both off. The `~/.jcode/no_telemetry` marker, a dotfile, covers launches outside mise's environment.
- **It reads Claude Code's config.** On first run it imports Claude Code's MCP servers from `~/.claude.json`, and it reads `AGENTS.md`, not `CLAUDE.md`.
- **Sign it in with an API key.** Its Claude subscription login (`jcode login --provider claude`) reuses Claude Code's OAuth client, which Anthropic's terms restrict for third-party tools. Give it an API key (`ANTHROPIC_API_KEY`) or another provider instead.

**Codex.** [Codex](https://github.com/openai/codex) (`codex`) is OpenAI's coding agent. It installs from its release on both OSes (about 520 MB), and the weekly bump moves the pin.
- **Update it through the pin.** A mise-installed codex never updates itself, but at startup it still offers the newest GitHub release. Don't take it with codex's own installer (`install.sh`, or `install.ps1` on Windows): that puts a second copy in `~/.codex/packages/standalone` and `~/.local/bin`. mise's version list can trail codex's releases, so bump by hand a release the weekly bump missed.
- **Its settings are yours.** `~/.codex/config.toml` is codex's own file (project trust, model, MCP servers), and the repo leaves it alone: codex writes new tables inside any marker block mise kept there, and the next apply would drop them. To turn off the update notice or OpenAI's analytics, add `check_for_update_on_startup = false` above the file's first `[table]`, and an `[analytics]` table with `enabled = false`.

**Diagrams and a code graph for Claude Code.** [oh-my-mermaid](https://ohmymermaid.com) (`omm`) keeps a repo's architecture as Mermaid diagrams in `.omm/`. In Claude Code, `/omm-scan` writes them and `/omm-push` shares them (`tasks/claude` installs the plugin on Linux; on Windows run `omm setup claude` once). `omm view` serves them on port 3000 on every network interface, so stop it on a shared host. [archify](https://github.com/tt-a1i/archify) is a Claude Code skill that draws architecture, workflow, sequence, data-flow and state diagrams as interactive HTML (ask Claude for a diagram; the files land in `.archify/`). mise installs its release, and `ws update` links it into `~/.claude/skills` (Windows: copies it). Its update reminder is off, because the pin moves with the weekly version bumps. [Trail](https://github.com/trailhq/Trail-Code) (`trail`) builds a map of a repo's code that Claude Code reads instead of exploring, and keeps what the team has learned about the repo as Markdown in `.trail/`. `trail init` in a repo adds `.trail/` (commit it; the map is its git-ignored `cache/`) and a session-start hook in the repo's `.claude/settings.json`. The first one on a host also wires your account, for every repo: its hooks in `~/.claude/settings.json` (the settings merge keeps them) and its skill in `~/.claude/skills/trail`; `trail init --no-global` leaves the account alone. It also has your own Claude read that repo's past sessions once for learnings (`TRAIL_NO_LOOK_BACK=1` skips that). Claude Code gets no MCP server from it: the hooks and the `trail` command, which the enforced settings allow, do the work. It is the mise tool `npm:@trailhq/trail-code` on Linux, installed with the rest of the toolbelt, and `ws update` keeps the account's hooks on the pinned version (they find trail by an absolute path that only `trail init` would otherwise refresh). Its parsers are WASM, so nothing compiles at install. Its usage ping is turned off at install and `DO_NOT_TRACK=1` (`config.linux.toml`, which every tool that honours it reads) stops its daily version check too, and `GRAFT_NO_STATUSLINE=1` (also there; the one name trail reads for this) keeps `trail init` from replacing ccline with its own status line. Trail still uses its old name in places of its own, such as `~/.graft/` and `~/.claude/helpers/graft-hooks.cjs`. Once the account is wired, its hooks keep a small per-session cache in `graft/.cache/` of any repo a Claude session runs in; a line in `~/.config/git/ignore` keeps that out of `git status` everywhere. Update both through their pins; `omm update` and `trail upgrade` would install a second copy with npm. A repo wired by trail's predecessor (`@nanonets/graft`, pinned here until 0.29) still calls a `graft` command this package doesn't ship: run `trail init` in it once, which rewires it, removes the old MCP server from its `.mcp.json` and moves its map from `graft/` to `.trail/cache/`.

**winterop** (in `~/.local/bin` on Linux and WSL, WSL-only) talks to the Windows host: no arguments shows the detected environment and live channels, and `winterop run <cmd>`, `path <p>`, `clip [get|set]`, `open <path|url>`, `host` cover the common cases (`winterop help` lists the rest). In a plain VM it points you at SSH, shared folders or RDP.

## ws: the palette, dotfile reconciliation and project workspaces

`ws` is one program behind a small `ws` function in zsh, bash, Nushell and PowerShell. The function starts this host's active `ws` binary by its absolute path (`~/.local/bin/ws`; Windows `%LOCALAPPDATA%\workstation\bin\ws.exe`), which runs what it has taken over itself (the dotfile commands, with neither mise nor Python started first) (completion from 0.1.12, `ws help` and `ws actions` from 0.1.13, the palette, its previews, `ws health` and the usage text `ws --help` from 0.1.14; `ws open --list`, `--names` and `--preview`, which only read, from 0.1.15) and from 0.1.19 hands nothing to `scripts/ws/ws.py` (`ws open` is the binary's from 0.1.16, `ws runs` and `ws bench` from 0.1.17, `ws backup`, `ws services` and `ws debug` from 0.1.18, `ws resume` from 0.1.19). A shell opened before that switch still runs `ws.py` itself; that file is now only a notice: it prints `ws: this shell's ws is from before an update: open a new shell (or exec $SHELL) to get the current one` on stderr and then runs the same binary with the same words, so the command still works and its output, exit status and any `cd` are the binary's (open a new shell to stop seeing the line); if the binary is missing, `ws` says so with the command that puts it back and returns 127. Its actions come from one catalogue, `scripts/ws/actions.toml`, which `ws help` prints as the cheatsheet. Add an action there and both pick it up.

| Command | What it does |
|---|---|
| `ws [words]` | The palette: search every workstation action by what you want to do (`ws python`, `ws rebuild`, `ws ssh`, `ws clipboard`, `ws update`, `ws dotfiles`) |
| `ws reconcile` | Review each managed file that differs from the repo, and record, apply, merge, edit or skip it |
| `ws reconcile --list` (`--json`) | Print what differs and which side changed, without acting |
| `ws reconcile --record`/`--apply`/`--merge <path>...` | Act on files from the command line (it shows the diff and asks; `--yes` doesn't ask) |
| `ws reconcile --backups` | Every backup ws made, with the command that restores each file |
| `ws apply` | What `ws apply` runs: apply the repo's dotfiles, asking first when that would overwrite a local edit. Options go to `mise bootstrap`, except those that would make it apply something other than what was checked, which are refused: `-C`/`--cd`, `-E`/`--env`, `--from`, `--from-dir`, `--config-dir`, `--adopt`, `--replace-history`, `--take-remote-all`, `--update`, `--prompt-vars`, `--self-update`, and a bare word (mise reads it as a subcommand) |
| `ws open [project]` | Attach to a project's kept shell (herdr-core), or start it (Windows: change to the project) |
| `ws open --list` / `--prefs` | Known workspaces and their session state / edit the per-host preferences |
| `ws health` | The health report, then the repair for a failing row |
| `ws actions [words]` | Every action and the exact command it runs, without a picker |

**The palette.** Every row says what kind of action it is. *read* changes nothing and runs at once. *change* writes files or host state: it prints the exact command and runs it only after you answer `y` (a `ws` command that asks for itself, `ws apply` and `ws reconcile`, is not asked about twice; one that is put on your prompt waits for your Enter there). *open* starts an editor, picker, pager or session, and *info* only shows text. The preview pane shows the command, where the action is defined and the words it matches (synonyms included, so `rebuild` finds `repair` and `fix`). Actions are filtered to the OS, the shell and the tools on `PATH`.

Besides the catalogue, the palette lists this checkout's mise tasks and, when the current directory is inside a project, that project's own tasks. A project task runs only when you pick it and confirm. Listing it executes nothing, and mise refuses to read an untrusted config that could (`mise trust` there first).

The picker is given numbered rows and hands back a number, and the command comes from the catalogue, so nothing the picker shows is ever run as typed. Before anything runs, the action is checked: one that is malformed or ambiguous (an id two actions share, no command or more than one, a kind that is not one, a placeholder ws does not fill in, a directory or document that is not where it says, a task mise did not name as text) is refused with the reason, and its preview says `not run:` beforehand. A `change` can only be a command (`run`, `task`, `ws`) or a line for your prompt (`insert`): those are the ones that are asked about. The catalogue is this checkout's own configuration, not a sandbox: an action that names a program runs it with your rights. Shell functions (`zs`, `fssh`, `y`) can only run in your shell, so the palette puts them on the prompt for you to run with Enter: in zsh the prompt itself, in bash an editable line, in Nushell the next prompt. PowerShell prints them. Esc at any point leaves everything as it was.

**Reconciling dotfiles.** A deployed dotfile is a copy, so a file that differs from the repo doesn't say which side changed. ws keeps a *baseline*: the content each file had the last time the live copy and the repo agreed. The `post-dotfiles` hook records it after every apply (`ws apply`, `ws update`, `bootstrap.sh`, `bootstrap.ps1`, `mise dot apply`), and `ws reconcile` refreshes it whenever it finds a file in sync. With it, each file is one of:

| Shown as | Meaning | First choice |
|---|---|---|
| `local` | Edited here since the last deploy; the repo is unchanged | record (copy entries), edit (templates) |
| `repo` | The repo changed; the live file is as deployed | apply |
| `both` | Both changed since the last deploy | merge |
| `?` | They differ and there is no baseline, so ws can't tell which side moved | your call: edit, apply or record |
| `new` | In the repo, never deployed here | apply |
| `deleted` | Deleted here; the repo still has it | apply (restore), or record the deletion (files in directory entries) |
| `removed` | The repo dropped a file a directory entry deployed | apply (remove the live copy), or record (restore it to the repo) |
| `mode` | Same content, different executable bit | apply |
| `render?` | mise's render of the template couldn't be rebuilt to compare | edit, or apply through mise |

- **record** copies the live file into `dotfiles/`.
- **apply** writes the repo's version over the live file. A single-file entry goes through `mise dot apply --force -- <target>`, so mise renders it; a file inside a directory entry is copied on its own.
- **merge** is a three-way merge of the live file, the repo and the baseline (`git merge-file`). A clean merge goes to both sides. Conflicts open in your editor, and nothing is written until no conflict markers are left.
- **edit** opens the live file beside its source.
- **skip** changes nothing.

Every action shows the diff it will make and asks first. If a file the action was worked out from changes before it runs (an editor's auto-save while ws asks, a file that appears or goes, a new mode), ws writes nothing and says so: look at it again and choose afresh. The files checked are the live file and its source; for a template that is the `.tera` file itself, so a change to a variable it uses (`config.local.toml`, the environment) between the look and the action isn't caught, and mise renders with the new value. Before it overwrites a file, the content it just checked goes to a backup. Nothing is committed or pushed: review a record or merge with `git -C ~/.config/mise diff`.

- **Templates** (`.tera` sources) are never recorded. The rendered file has this host's values in it, so copying it over the template would push them to every host. Their *edit* opens the template beside a diff of the live changes to port by hand, then renders the template again and compares. A template's merge writes the merged result to the live file only, and the remaining local part shows as `local` until it's in the template.
- **Directory entries** (`~/.claude/skills`, `~/.config/zellij`, ...) are reconciled one file at a time. Recording one never replaces the source directory, unlike `mise dot add <dir>`. A file only the live directory has was never deployed and is never imported. Excluded files, such as a nested entry's directory or `.vendor`, stay out.
- **Line and block edit entries** (the theme lines and blocks) are listed when they aren't applied: apply them, or open the config that declares them.

Before every apply, the `pre-dotfiles` hook backs up each local edit the apply would overwrite and the baseline doesn't hold, and says which way that went: the backup set it wrote, or `nothing to back up`. If such a file can't be backed up (the backup directory can't be written, say), it prints `PRE-APPLY BACKUP FAILED` with the files, and the apply stops before anything is overwritten: `ws update` and a raw apply fail there, tools included. Keep the edits with `ws reconcile`, or fix the backup and run it again; to overwrite them without a backup, set `WS_BACKED_UP=1` for that one run. When nothing needs protecting, a broken backup directory doesn't stop anything. The hook runs the `ws` program this checkout pins, found through mise each time (and installed first when it is missing), never through `~/.local/bin/ws`. If the check itself can't run (the pinned `ws` is missing and can't be installed, it can't start, or `mise dot status` fails), the apply stops too (`PRE-APPLY CHECK FAILED`, or the shell's own error when the binary's file is gone): without the check nothing says what an apply would overwrite. `WS_NO_BACKUP=1` for one run is the way past a backup that can't be made, once the pinned `ws` is installed; it can't stand in for a `ws` that isn't there (see Troubleshooting). From `ws` 0.3.1 neither variable is a way past an *interrupted* baseline index, nor past one that is there and can't be read, nor past a state directory that can't be looked at (a link to a drive that is away, or no permission): the apply stops until that is settled (see Troubleshooting, "A replacement was interrupted"). Nor is either of them a way past copies of private files that an older `ws` left in a directory that mise copies, also where the check itself can't run (one limit is in Troubleshooting), or past a home directory whose path isn't valid UTF-8 (both in Troubleshooting, "PRE-APPLY CHECK FAILED"); so the hook looks at what mise manages with `WS_BACKED_UP=1` too. A plain apply overwrites a differing copy without asking, and `ws update`'s bootstrap does too. `ws reconcile` mentions the newest such backup once. It says how many files were local edits, and how many differed with no baseline to tell. Those are often just the previous deploy: on a host's first apply after ws arrives, every file the repo changed is one.

Recovery: `ws reconcile --backups` lists every backup set, newest first, each file with its restore command (`cp -- <backup> <original> && chmod <mode> -- <original>`, the mode the file had; on Windows `Copy-Item`). A record or merge in the repo is undone with `git -C ~/.config/mise checkout -- <path>`. The 50 newest backup sets are kept. Older ones, and stored contents that nothing names any more, are cleaned up only in ws's own directories (0.3.1): where `dotfiles`, `backups` or `blobs` in the state directory is a link or a junction, nothing is removed and ws says so when there is something to remove; and what isn't named as a set or a stored content is, or is a link itself, stays. Baselines, blobs and backups are host state, in `~/.local/state/workstation/dotfiles/` (Windows: `%LOCALAPPDATA%\workstation\dotfiles\`), never in the checkout. They copy private files such as `~/.ssh/config`, so on Linux only you can read them: the directory is 700 and every file 600, and a store an older ws left readable is tightened the next time ws opens it.

Limits:
- A baseline exists from the first apply after this feature reaches a host. Until then, and for any file that already differed, reconcile says `?` rather than guessing.
- The hooks run the `ws` binary the checkout pins, which the pre-apply hook installs itself on a fresh host's first bootstrap (dotfiles come before tools); they need no Python.
- A store written for a different `$HOME` is read-only, so scratch homes can't change your baselines.
- A damaged `baseline.json` (cut off, not JSON, the wrong shape) is never overwritten unseen. ws names it and reads every file as `?` until it is replaced; the next baseline update keeps it as `baseline.json.damaged-<time>` and starts a new index. Blobs are kept while that file exists, so delete it once you don't need it. A `baseline.json` in another format version (a newer checkout wrote it) is read-only until this checkout is updated. A blob that is missing or no longer matches its hash counts as no baseline.
- A `baseline.json` that isn't there while a file that was to replace it is (0.3.1) was *interrupted*, and is not taken for "none yet". Until you decide, `ws record`, `ws edit`, `ws apply`, the actions of `ws reconcile` and the apply of an update refuse, and no stored content is removed. The same holds for an index that is there and can't be read, and where the state directory can't be looked at. `ws reconcile --list`, `--json` and `--backups` and `ws baseline status` go on and say so; `ws status` and `ws diff` are mise's own and are as before. Blobs are kept while any such file lies there, also beside an index that you put back (ws says so when there are some to remove): delete the files you don't need any more (Troubleshooting, "A replacement was interrupted").
- Several ws processes (a `ws update` hook, a reconcile in another tab) can update the store at once. Each saves only its own changes, under `baseline.lock`, held just while the index is read, merged and written, never while ws waits for you.
- Two `ws reconcile` that change dotfiles at the same moment do it one after the other (0.3.1): the second waits, for at most 30 seconds (`reconcile.lock`), and then looks at the files again. So neither writes over what the other has just written. **`ws apply` and an update are not part of that:** once mise applies, it can overwrite what a reconcile in another tab is writing. The backups have what was there before both. What you made of a template's merge by hand has no other place than the live file, so ws keeps that in `dotfiles/kept/resolve-…` in the state directory even when it was written, and names the directory. Delete it once the template has your change: nothing else does.
- What mise calls applied is not taken on trust for a template (0.3.1). Only mise can tell what a template renders to. Where it says "applied" and the live file isn't what is on record, ws asks a second time and reads the file again, and records it only if it stayed the same. A file that an editor saves in that moment counts as a possible edit: it is shown, asked about and backed up. An older ws could record such an edit as deployed. That can't be seen afterwards, so 0.3.1 doesn't find it either.
- In WSL 2 with the home or the state directory on a disk of Windows (`/mnt/c/…`), another program doesn't find a file while ws replaces it, for a moment. So where a `ws` finds no registry of the workspaces but one was written there before (`workspaces.lock` is there), it takes that lock before it says that there is none (0.3.1): it waits for the `ws` that is writing, for at most 10 seconds. If it can't have the lock, `ws open <name>`, `ws resume <name>` and a note refuse, and a list says that it is incomplete. A name is never taken for another project that begins alike. Completion waits for nobody, and can offer too little at that moment. Not covered: a `ws` older than 0.1.20, which takes no lock, and any other program that moves the registry away. WSL's own disk isn't concerned.
- Between the last look at a file and its replacement there is always a moment, too short to notice, in which a save by another program is overwritten. ws compares immediately before each change that it makes itself. While mise writes (`dot apply`, `dot edit`, `dot add`, `bootstrap`), ws controls nothing.
- An entry that puts a block into a file (`# >>> mise:… >>>` to `# <<< mise:… <<<`) is mise's own between those two lines. What you change there is replaced by the next apply, and ws neither asks about it nor keeps a copy (so in every version so far). Where such a block isn't as mise would have it, `ws apply` and the hook say so (0.3.1): *"but an edit inside a marked block is not looked for, and is lost"*. What is outside of them stays, and so does a line of your own that takes the place of a `line` entry's: mise puts its line back beside it.
- mise's `track`-mode entries aren't reconciled (mise's own `history` covers them); this repo has none.

**Project workspaces.** `ws open` lists projects from zoxide's history (a directory counts when it is in a git worktree or has a project file such as `mise.toml` or `package.json`), two levels under the configured roots (`PROJECT_ROOT`, `~/projects` by default), the workspaces you opened before, and each repository's linked git worktrees, read from `.git/worktrees` without a scan of your home.

`ws open <name>` takes a name as listed, a session name or a path, and picks when more than one matches. Running sessions sort first, then the ones you opened most recently.

Each worktree is its own workspace. The session is named for the project plus six hex digits of a hash of its resolved path (`app-feature-2fddff`), so it is stable and two checkouts with the same name never share one. What `ws open` does depends on the session:
- **running:** it attaches, and the shell and its processes are as you left them.
- **none:** it starts a kept herdr-core shell in the project directory and attaches (CTRL+\ detaches).

The herdr-core name is the session name in lower case (`hc ls` shows it). From inside a herdr-core terminal `ws open` asks you to detach first instead of nesting (`ws open --cd` changes directory there). `ws open --run <task>` types `mise run <task>` into a new shell, and a project's `editor` preference is typed in as an export. From `ws` 0.1.16 those lines are typed only where herdr-core's own `config.toml` says which shell its terminals run, and only for sh, bash, zsh, dash or ksh named by a bare name or an absolute path and started as an ordinary login or interactive shell (no arguments, or only `-l`, `--login`, `-i`, `-li`, `-il`): for example `shell = ["zsh"]` in `~/.config/herdr-core/config.toml` (herdr-core otherwise starts its own environment's `$SHELL`, which `ws` cannot see, and Nushell or PowerShell would misread a POSIX line). Without it, an open that would have to type is refused before anything is created and says so; one with no `--run` and no editor preference opens as before. The lines go to the terminal that was just created, by the address herdr-core gave for it, and only if herdr-core says it started that same shell. `ws open` attaches by address too, to a new terminal and to an existing one, never by the name: a name that another terminal takes in the meantime is not followed. If herdr-core's answer does not establish which terminal it made, the shell is left running and `ws open` says so instead of attaching to the name.

`ws open` decides the whole open before it does any of it (0.1.16), and refuses, with nothing recorded, created or handed to the shell, when:
- a session of the workspace's name is live and the registry has no record that it is this project's (one you made with `hcs` or `hc run`, say): attach to it yourself (`hc attach <name>`) or end it; `ws open` does not adopt it. The record is the registry holding that name for this directory, which every `ws open` of the directory writes, `--cd` and `--tab` included: it says the directory was opened under that name on this host, not who made the session. An attach needs that record to be there still when it is written: one that was removed or changed in the meantime stops the open and is not written back;
- the name is already recorded for another directory, or another recorded workspace would share its herdr-core name;
- herdr-core or zellij could not be asked what is live (it failed, did not answer in five seconds, or answered with something else): that is never taken for "nothing is live";
- the registry (`workspaces.json` in the state directory) cannot be read whole: damaged, empty, another version, a name written twice. It is left exactly as it is; put it right or move it away, and a registry that is not there is made afresh;
- the registry is not there, but a file that was to replace it is (0.3.1): a replacement or a first write was *interrupted*, and that file may be the last whole copy. Nothing is made afresh then; the message has the command that puts it back (Troubleshooting, "A replacement was interrupted"). An `ws open <word>` refuses too where the registry is there and cannot be read, or its directory is away: the word could name another project than the one you mean;
- the registry's lock could not be taken (0.1.20): another `ws` has held it for 10 s (try again; a `ws` stopped with Ctrl-Z holds it until it is resumed or ended), the file system cannot lock files, `workspaces.lock` cannot be made or opened (the state directory's permissions, a read-only file system), or something other than an ordinary file is at `workspaces.lock` (move it away). Every `ws` that writes the registry (`ws open`, and `ws resume` opening a project or leaving a note) holds that lock for the whole read, check and write (from 0.3.1 also one that only looks, where it finds no registry beside `workspaces.lock`), so two at the same moment no longer lose each other's entry or take each other's name. `workspaces.lock` is permanent and empty; leave it there. Only `ws` 0.1.20 and later take it: an older `ws` running at the same moment is not excluded. The state directory is supported on a local file system: on a network mount that locks only on one host (an NFS mount with `nolock`, or `local_lock=flock` or `all`), or one shared between WSL and Windows through `/mnt/c`, writers on two systems are not excluded;
- a preference `ws open` would act on is of the wrong kind (`editor = ["hx"]`), a startup command has a quote left open, a `--run` task begins with `-`, or a directory, command or pane name holds a control character;
- a zellij layout cannot be changed with confidence: a pane name on two panes, a pane that already has a command, or KDL that reading a layout a line at a time cannot follow: a raw string, a `/-` slashdash, a `\` line continuation or a string left open on its line anywhere in the file, and a `;` between `layout {` and the first swap layout (so `plugin location="zellij:tab-bar";` on one line there refuses the layout: put the `;`-less form on its own line).

`--run` with `--cd` or `--tab`, where there is no herdr-core or zellij, or from inside the workspace's own session, starts nothing: `ws open` says so and prints the `mise run` line. With zellij instead (`mux = "zellij"` in `ws open --prefs`, on a host that has it): a session with the `dev` layout (editor, terminal and run panes), resurrected after a reboot, startup commands per pane, and a session switch from inside zellij.

Preferences are per host, in `~/.config/workstation/projects.toml` (`ws open --prefs` creates it from a commented template):

```toml
roots = ["~/projects", "~/src"]
editor = "hx"                 # EDITOR/VISUAL inside new workspace sessions
layout = "dev"

[project."~/projects/app"]
editor = "nvim"
layout = "ops"
startup = { editor = "nvim .", run = "mise run dev" }   # opt-in; pane name = command
suspended = true                                        # startup commands wait for Enter
```

`ws` reads the file as TOML 1.1 (completion from 0.1.12, `ws open` from 0.1.16, `ws resume` from 0.1.19), and nothing reads it with a TOML 1.0 parser any more: a shell still running `ws.py` once did, through the Python's own `ws resume`, which is gone (it reported a file it could not read and ignored it). Your own file may use TOML 1.1. The example above, and the file `ws open --prefs` writes, keep to TOML 1.0 (an inline table on one line, no trailing comma) so that any TOML reader, 1.0 or 1.1, reads them alike; a test checks them with a parser that is not ws's.

Startup commands come only from this file or `--run`, never from the project, and run only when a session is created. Nothing a project carries is executed by `ws open`. The picker previews each project's branch, worktree, session state, preferences and mise tasks.

On Windows there are no kept shells: `ws open` changes the current Nushell or PowerShell to the project and lists its tasks, and `ws open --tab` opens it in a new WezTerm or Windows Terminal tab. Warp has no tab command, so there it changes directory. From 0.1.16 a Windows path is opened only where its workspace name is certain to be the one earlier versions gave it: a path on a local drive, shorter than 260 UTF-16 units, asked for plainly (any case, either slash, through a junction or by a short name). A path asked for as `\\?\…`, one on a network share or a mapped or redirected drive, or a longer one, is refused (it is still listed and previewed): change to it with `cd`. Renaming or moving a project changes its session name; `ws open --list` shows the sessions known for each path.

## Run history, services, debugging, benchmarks, resume and backups

These commands reuse mise and the installed tools. Workstation configuration commands select
this host's home; project commands run in the project and respect its mise environment and
trust settings. Nothing starts just because you open or resume a workspace.

**Run journal.** Capture selected noninteractive commands explicitly:

```sh
ws runs start --label tests -- mise run test
ws runs                       # searchable picker; Enter shows output, Ctrl-R reruns
ws runs list --failed
ws runs list build --json
ws runs search 'error:'        # literal search across saved output
ws runs show latest
ws runs rerun <id>
```

Each run keeps its argv, working directory, Git revision/dirty flag, host, start/end time,
duration, exit status and combined output under the host's `workstation/runs` state directory.
Reruns use the original directory and argv, with the current environment. Commands aren't
passed through a shell; for shell syntax, explicitly run `sh -c '...'` or the equivalent.
Output is streamed and saved; it is a pipe, so interactive terminal programs should be run
normally. History is opt-in, may contain whatever the command prints, and is kept until you
remove its record directory. On Linux, directories are 0700 and records/logs 0600. No shared
index is rewritten, so concurrent runs have separate records.

From 0.1.17 `ws runs` is the ws program's own. Ctrl-C or SIGTERM ends a recorded command the
same way: the same signal goes to the command's process group (on Windows the console's Ctrl-C
reaches it, and it runs in a job object), five seconds of grace, then whatever is left is
killed; the run is recorded and returned as 130 (Ctrl-C) or 143 (SIGTERM). A command that
ended by a signal of its own is recorded as minus that signal and returns 128 plus it. Something
a finished command started and left running is left so; if it still holds the output open five
seconds after the command ended, `ws` stops waiting and says so. Ctrl-C after the command has
ended only stops that waiting: nothing is signalled, and the command's own status stands. A
hangup (SIGHUP: the terminal closed, the SSH connection dropped) is handled as SIGTERM is,
passed to the command's process group and recorded and returned as 129, unless SIGHUP was
already ignored when `ws` started (`nohup`), when it stays ignored. The first signal decides the
end; more signals, or more output, never extend the grace. After the signal nothing more is
shown, but what the command writes in its grace (its cleanup, its summary) is still logged,
until it ends; output that something beyond the command's process group still holds open when
the grace is over is said to be incomplete (on stderr and in the record's `error`), and that
process is left. A failed read of the
command's output is said as a failure, never taken for its end. If the log cannot be written,
the command is stopped and the record says why; if the record cannot be finished, `ws` says so
and does not return success. Arguments, labels and directories that are not Unicode are refused
before anything is made; a rerun uses the recorded argv exactly (a leading `--` included) and
refuses a record whose command, label or directory is malformed. A record that cannot be read
(or whose file cannot be looked at) is passed over by `list` and `search` with a word on
stderr, and refused by name (`latest` included: a rerun never falls back to an older record).
A store that cannot be listed is said to be so, never shown as empty. The picker reads back only one of the
rows it offered. A process killed outright (SIGKILL) or a power cut leaves a record saying
`running`; what `list`, `show` and the picker show for it depends on what can be known. From
0.1.19 a record names its `ws` (the one waiting for the command) by identity, not only by its
process number, which the system reuses: on Linux this boot's id and the process's start, on
Windows its creation time (`list --json` shows it as the record's `supervisor` member; `list
<words>` does not match it). Such a record shows `running` only while that same process is
there, and `interrupted` once it has gone. A record from before 0.1.19 shows `unverified` when a
process has its number and started no later than the record (it may be its `ws`; nothing shows
that it is), `unknown` when that process started later or the record's time cannot be read, and
`interrupted` when no process has the number. Anything that cannot be established (a process
the system will not let `ws` ask about, a malformed record, an identity that could not be
collected) shows `unknown`; a
record of another host's shows `interrupted`. Nothing is signalled to find out: Linux reads
`/proc`, Windows opens the process once. An identity is evidence, not proof: a start is counted
in clock ticks, a container or another WSL distribution sharing the state directory has numbers
of its own, a host name can be shared, and a clock set forward can make an older record's `ws`
look later (`unknown`, never `running`). A record directory with no `record.json`
(ws was killed, or the disk filled, between making the directory and the first save) is not a record:
`list`, `search` and `show` pass it over, and nothing removes it; but `rerun latest` refuses
while the newest directory is one (name the record to rerun), rather than run an older record.

**Project services.** Place a `process-compose.yaml` in your project and use its commands:

```sh
ws services up -D
ws services list
ws services attach
ws services process restart api
ws services down
```

The adapter runs mise's pinned [Process Compose](https://f1bonacc1.github.io/process-compose/)
from the Git worktree root (current directory outside Git). Process Compose owns startup
ordering, readiness checks, restarts and logs. Service definitions can call existing tasks
with `command: mise run <task>`. Each worktree has its own control socket on Linux and a
stable derived port on Windows; `PC_PORT_NUM` overrides a Windows port collision. Logs are
per worktree under `workstation/services`. Extra arguments go directly to Process Compose.

From 0.1.18 `ws services` is the ws program's own, with the same socket, log and port names
as before. Before anything starts it refuses a project directory whose path is not text, a
control socket path longer than a Unix socket holds (107 bytes; the state directory decides
it), and on Windows a `PC_PORT_NUM` that is not a port from 1 to 65535 in decimal digits
(leading zeros are accepted, and the value is passed on as given). `PC_PORT_NUM` is the way to
give a project another port: ws never picks or scans for one. On Linux ws becomes Process
Compose (exec), so Ctrl-C, a signal sent to that process and the exit status are Process
Compose's own; on Windows ws waits for it.

**Record/replay debugging (Linux).** `rr` is an EPEL 8/9 system package, provisioned with the
other mise system packages on hosts with sudo:

```sh
ws debug check                 # record/replay true in temporary storage
ws debug record -- ./program arguments
ws debug replay                # rr's latest trace, or append a trace directory
```

The check exercises recording and replay without changing kernel settings. CPU support,
performance-counter permissions and VM counter exposure determine whether rr can run on a
host. rr owns its normal trace store and debugger behavior; options after record/replay pass
through. See [rr's requirements](https://github.com/rr-debugger/rr#system-requirements).

From 0.1.18 `ws debug` is the ws program's own. `record` and `replay` become rr (exec). `check`
waits for rr: a Ctrl-C is rr's to handle, and once one has been seen the replay is not
started, even if the recording finished well (the check then ends with rr's status, or 130).
Its private trace store is removed once rr has ended; anything that could not be removed is
named, and the check fails.

**Performance history.** Hyperfine owns measurement; ws adds revision and host context:

```sh
ws bench run --label build --runs 10 --warmup 1 'mise run build'
ws bench list
ws bench compare <baseline-id> latest
```

Commands here are quoted shell commands, as in hyperfine. Each measurement keeps hyperfine's
JSON and metadata under `workstation/bench`. Comparisons report mean time and spread, and
refuse different hosts, platforms, directories or commands unless `--allow-mismatch` is
explicit. They do not claim statistical significance or check out old revisions.

From 0.1.17 `ws bench` is the ws program's own and reads both hyperfine result forms (1.x's
and the pinned 2.0's `summary.time_wall_clock`), so `list` and `compare` work with the pinned
hyperfine; comparing one of each says their methods may differ. A run that leaves no usable
result is a failure, not a measurement: `list` shows it as `exit=0 (no usable result)`, and
`compare` takes only records that finished with status 0 and hold a usable result. A record the Python made on the same host compares
with one the ws program made: the Python's `-with-glibc…` part of the platform (its own C
library) is set aside, and the comparison says so. `--runs` and `--warmup` are at most
4294967295.

**Resume.** `ws resume` lists recent projects (every project `ws open` finds, and the worktree
around each recorded run's directory) with branch, changes, session state, when it was last
opened or run, running jobs, the last failed run and a personal note, newest first. Times are
compared as times (offsets and fractions count); one that is not a time is said and not used,
and projects with none come last. `*` marks changes and `?` that git could not say (in JSON
`"dirty": null`); a session shows `unknown` when herdr-core or zellij could not say. Enter opens
exactly the row you picked, as it was listed, through `ws open`'s own checks: nothing is opened,
with the reason, if its directory has gone, been replaced or cannot be entered since the list
was made. `ws resume --list` prints the overview, then pueue's queue when pueue is installed (at
most 5 s; a failure or no answer is said). `--json` returns the rows: `running` holds the jobs
whose supervisor is verified to be running, `unverified` the older records whose process cannot
be told from another. A record that cannot be read, and a registry or note that cannot be used,
is said on stderr and left as it is. Where the registry's replacement was interrupted (0.3.1), or there is none and its lock can't be had, the
lists (`ws resume`, `ws open --list` and `--names`) say on stderr that they are incomplete and end
with 0, `ws resume --json` prints the rows it has and ends with 1, and a picker is not started. The same
where the state directory is a link to a place that is away. A registry that is there and cannot be used
is said ("the list may be incomplete"), and `--json` ends with 0 then, as before.
`ws resume <project>` with `--cd` or `--tab` is `ws open <project>` with those flags.
Leave a note with `ws resume --note 'Next: reproduce the flaky test'` in the project, or supply
its name/path. An empty note is kept as an empty file (shown as no note). Notes are host-local
(`notes/` in the state directory, private), outside the repository; a note or notes directory
that is a link is neither read nor written through. A state directory that is a link or a
junction, or is reached through one, is used where it leads; one that leads nowhere is refused,
and if it is pointed elsewhere while a note is written, ws stops and says what was saved and
where. A note also records the project as opened:
a registry `ws` would not rewrite, or a name another directory holds, refuses the note before
anything is written, and if the note is saved and the registry then cannot be written, both are
said and the status is 1. The note and the registry are two separate files, each replaced whole:
the registry's lock (0.1.20) keeps another `ws` from claiming the name between them, but does
not make the two one write, so such a note stays saved with no entry.

**Backups.** [Restic](https://restic.readthedocs.io/en/stable/) owns encryption, repository
storage and snapshots. Configure a destination and explicit paths with `ws backup config`
(`~/.config/workstation/backup.toml`). No backup is scheduled or uploaded during provisioning.
Supply credentials through restic's environment variables or a private password file;
`RESTIC_REPOSITORY` also works in place of the configuration's `repository`.

```sh
ws backup config
ws backup init                 # once for a new, configured repository
ws backup run --dry-run
ws backup run
ws backup snapshots
ws backup ls latest
ws backup restore latest --target /tmp/restored-notes
ws backup check --read-data
ws backup verify latest        # temporary restore plus content verification
```

The template starts with no selected paths. Add notes, workstation preferences and selected
working directories; `node_modules`, `.venv` and `__pycache__` are excluded by default. Missing
configured paths stop the backup rather than silently dropping them. Restores require a new
or empty target. `verify --include <path>` can limit a restore drill; temporary files are
removed afterwards. Run `ws backup verify` from your existing scheduler for periodic restore
checks. Snapshot pruning and scheduling remain explicit restic/system scheduler operations.
`ws backup` refuses a home directory whose path isn't valid UTF-8 (0.3.1): mise would work with
the directory of the converted name, and restic could get that one's settings. Accents and other
scripts are fine.

From 0.1.18 `ws backup` is the ws program's own:

- **The repository** comes from exactly one place: `repository` in `backup.toml`,
  `RESTIC_REPOSITORY` or `RESTIC_REPOSITORY_FILE`. An empty value counts as not set; a value of
  spaces counts as set and is passed on unchanged. Naming it in two places is refused, saying
  which two (never their values). ws gives restic the repository in its environment
  (`RESTIC_REPOSITORY`), not on its command line, which other local users can read; an
  environment is not secret from every process either. ws never prints or records a
  password, a password file's contents or a repository. `password_file` is still passed as
  `--password-file <path>`. restic is started through `mise -C ~ exec`, which sets your
  mise configuration's `[env]` over what it inherits; so ws checks the environment restic is
  given, after mise has set it, and refuses (starting nothing) when it names another
  repository than ws chose, a second one, or none. The restic run is the one your mise
  configuration pins (`mise -C ~ which --tool restic restic`), never another found on `PATH`;
  one mise has not installed is refused rather than installed.
- **`backup.toml`** is read as TOML 1.1 (before 0.1.18, 1.0): `\e` and `\xHH` escapes, line
  breaks and a trailing comma in inline tables, and times without seconds are accepted. A
  file that is there but cannot be read is refused, never treated as absent; one that is not
  valid TOML is refused with its line and column and the kind of error, never its text.
- **`paths`** must be absolute or begin with `~` (`~/notes`); a relative one is refused
  rather than taken from wherever ws was started.
- **`restore --target`** may be relative (to the current directory) and may have trailing
  separators. ws refuses: a target that is itself a symbolic link (dangling or not), a
  junction or another reparse point; anything but an empty directory; an absent target whose
  parent does not exist; on Windows an extended or device path (`\\?\…`, `\\.\…`: give the
  ordinary form). It makes an absent target itself (private, and only if nothing appears
  there first), says where links higher up the path lead (`Restoring into …`), and looks at
  the target again just before it starts mise (mise and ws's check of mise's environment
  then run before restic). restic still gets `--overwrite never --verify`. These checks
  narrow, and cannot close, the window in which another process of yours could change the
  path before restic uses it; they are not a sandbox. A restore that fails leaves what it
  restored, and a target ws made is left; ws says it made it when ws itself then refuses,
  not when mise, its environment check or restic fails.
- **`verify`** restores into a new private directory of its own, removed once restic has
  ended: links and junctions are removed as themselves, never followed, and nothing outside
  it is changed (a read-only file is unlinked without its mode or attributes being changed,
  so a file outside that shares it through a hard link keeps its contents and attributes).
  Whatever cannot be removed is named (on Windows by what is left in the directory; on a
  FAT drive read-only files are among it), and a check restic passed then fails.

**Interrupts and statuses (`backup`, `services`, `debug`, 0.1.18).** The tool owns its
shutdown: ws never ends it (before 0.1.18 it was killed a quarter of a second after
Ctrl-C, which could leave a restic lock behind). Where ws becomes the tool (Linux: everything
but `backup verify` and `debug check`), its status and signals are the tool's own. Where ws
waits for it (those two, and everything on Windows), Ctrl-C reaches the tool, ws waits for it
to finish and reports its status, or 130 if it finished with 0 after the interrupt. A
Ctrl-C before the tool starts (while `ws backup` asks mise where restic is, say) starts
nothing and reports 130. A tool
ended by a signal reports 128 plus the signal; Windows statuses are kept whole; a program
that cannot be started is named, with status 127. If ws itself is killed while it waits (by
SIGKILL, or a termination or hang-up sent to ws alone), the tool goes on, its temporary
directory is left where it is, and no later run removes it.

## Adding things

**A tool.** One line in the right file for CLI tools; library bundles use their environment manifests. `config.toml` holds tools for both OSes (add `os = ["linux"]` or `os = ["windows"]` for single-OS ones) and `config.linux.toml` the Linux toolbelt. Prefer the aqua registry short name; use `github:` with `asset_pattern` only when the registry picks the wrong asset. Every Linux asset must run on EL8's glibc 2.28: prefer a musl build (see the gping, yazi, delta and bottom entries); when a project ships only newer-glibc builds, take conda-forge's (`conda:`, built against glibc 2.17 or 2.28; see helix and ast-grep). After an install, `tasks/verify-tools` checks every binary runs on the host, and `disk-budget.yml` checks them against glibc 2.28 in CI.

```toml
# config.linux.toml — [tools] (aqua registry short name)
direnv = "2.34.0"
# pin an explicit asset when the registry default won't run on EL8 (glibc 2.28)
"github:direnv/direnv" = { version = "2.34.0", asset_pattern = "direnv.linux-amd64" }
```

Installs are locked (`locked = true` in `config.toml`: they read the lockfiles and never rewrite them), so a new pin installs only after its lock entry exists. Refresh the lockfiles first, then check it with `mise install direnv` and `mise where direnv`. `tasks/verify-tools` runs after every install and fails loudly if a binary cannot run on this host; that is the cue to pick an explicit `github:` asset. Multi-binary archives install every binary; restrict with `bin` or `bin_path` on the `github:` entry (see qsv, pwndbg). Commit the config, both lockfiles and any new `locks/**` sidecar. The refresh:

```bash
mise run bump-versions
```

It also bumps every other outdated pin (`mise run bump-versions -- --dry-run` previews without writing), so expect unrelated bumps in the diff. It refreshes the lockfiles for every platform the verified way (from outside the checkout through an `XDG_CONFIG_HOME` symlink, then normalising the `.mise/locks` sidecar paths). A hand-run `mise lock` inside the checkout can write sidecar refs to the wrong layout. Do not add tool-specific logic to `bootstrap.sh`. The Claude tool inventory regenerates from `config*.toml` on edit (`scripts/gen-tool-memory.sh`).

**A version bump.** A weekly workflow (`version-bumps.yml`) runs `mise run bump-versions`: it bumps mise tool pins with `mise outdated --bump` plus an in-place rewrite that keeps comments, refreshes the lockfiles, bumps drifted `config.toml` `[vars]` pins, and opens a PR. GitHub holds workflow runs on a PR from `github-actions[bot]` until someone approves them, so click **Approve workflows to run** on the PR to start lint, and merge once it passes. A version `mise lock` refuses is put back and listed for review. zjstatus, ncdu and python (the tool pin) are bumped by hand, and so is mise itself: `MISE_VERSION`/`MISE_SHA256` in `bootstrap.sh`, `$MiseVersion`/`$MiseSha256` in `bootstrap.ps1`, `min_version` in `config.toml` and each workflow's `jdx/mise-action` `version:` (lint checks the versions agree). To do it manually, edit the version in `config*.toml`, refresh the lockfiles with `mise run bump-versions` as above, commit.

**Disk budget.** After a change to `config*.toml`, `mise*.lock` or `locks/` reaches `main`, `disk-budget.yml` installs the toolbelt fresh for each OS (Linux, Windows), measures everything the install wrote (tools, downloads, uv/go/npm caches) and commits the figures, rounded up to 100 MB, to `disk-budget.toml`. The free-space checks in `scripts/lib/mise-install.sh` and `bootstrap.ps1` read it. Run it by hand with `gh workflow run disk-budget.yml`.

**A dotfile.** One `[dotfiles]` entry keyed by the target, plus the source under `dotfiles/`, in the config file whose `MISE_ENV` token should gate it (cross-platform in `config.toml`, Linux `config.linux.toml`, Windows `config.windows.toml`):

```toml
# config.linux.toml — [dotfiles]
"~/.config/example/config.toml" = { source = "dotfiles/config/example/config.toml", mode = "copy" }
```

Use `mode = "copy"` for plain files (add `exclude = [".vendor", ".gitkeep"]` for a whole directory) and `mode = "template"` for a `.tera` source that needs a rendered value. For a file the application writes itself (its own config), use an edit entry instead: a copy would refuse to overwrite the application's file. A `line` is appended if missing; a `block` is kept between marker comments and can come from a file (`"~/.config/lazygit/config.yml/theme" = { source = "dotfiles/config/lazygit/theme.yml", template = "tera" }`). The pinned mise has no `merge`, and lint refuses one. Guard every `vars.*` reference in a template with `is defined` or `default()`: one undefined variable aborts the entire apply and writes nothing. Render it alone first, then apply just that entry and check:

```bash
mise dot apply --yes -- "<target>"   # apply just that entry
mise dot status; mise dot diff       # confirm it lands as expected
bash scripts/check-invariants.sh
```

Every `dotfiles/**/*.tera` file is rendered by `scripts/check-templates.sh` automatically; the one manual step is mapping a syntax checker for the new target in its `select_checker()`. To disable an entry inherited from a less-specific file, override it with `enabled = false` **and** a repeated `mode` (`enabled = false` alone is ignored). A host's first apply forces over pre-existing files ([why](#mise-dot-apply--mise-bootstrap-refuses-with-refusing-to-overwrite-existing-files-use---force)). Commit the config edit and the new source.

**A dnf package.** One line in `config.linux.toml`. The whole table installs as one `sudo dnf install -y` batch, so a single unresolvable name fails everything: verify the name first.

```bash
# config.linux.toml [bootstrap.packages]:  "dnf:tig" = "latest"
dnf repoquery tig          # confirm the exact name resolves on EL8 and EL9
mise bootstrap --only packages --yes   # or: MISE_ENV=<your set> mise bootstrap plan
```

Do not re-add names known not to resolve on EL9: `fswatch`, `entr`, `cockpit-networkmanager`. Nor `curl`: EL9 ships `curl-minimal`, which conflicts with it, and the bootstrap needs a curl before it starts anyway. `ShellCheck` is capitalised (EPEL). The batch is all-or-nothing, so a package only some EL releases carry goes in `tasks/optional-packages` instead (the `post-packages` hook), which installs with dnf's `strict=0` and skips it where it is missing: `bear` is there because EL8 has no package. `tasks/clipboard` does the same for the desktop clipboard tools.

**A service or `/etc` file.** In `config.linux.toml`: a `[bootstrap.files."/etc/<path>"]` table (source relative to the repo root, under `configs/`; phase is only `pre-packages` or `post-packages`; mise elevates itself) and a `[bootstrap.services.<name>]` table for the unit it belongs to:

```toml
# config.linux.toml
[bootstrap.files."/etc/example/example.conf"]
source = "configs/example/example.conf"
owner = "root"
group = "root"
mode = "0644"
notify = ["example"]          # restart this service when the file changes

[bootstrap.services.example]
state = "running"
enabled = true
on_change = "restart"
```

Verify with `mise bootstrap plan`, then `mise bootstrap status --missing` after a real run. Never add a `[bootstrap.linux.firewall]` table (see Troubleshooting).

Before committing, `mise run lint` runs `scripts/check-invariants.sh` (version-pin dual edits, LF and executable bits, PowerShell BOMs, sentinel blocks, `[dotfiles]` tables), shellcheck, `shfmt -i 2` and gitleaks; `mise run install-hooks` installs mise's generated pre-commit hook (`.git/hooks/pre-commit`, runs `mise run lint`; run it once per clone, it also clears an old `core.hooksPath`; in a git worktree of this repository the hook checks that worktree's files, not the live checkout's), and CI (`.github/workflows/lint.yml`) runs the same checks.

CI runs only the jobs a change can affect. `scripts/ci-scope.sh` maps the changed paths to jobs: the invariant checks always run, while the `ws` test suite, the template renders, PSScriptAnalyzer, the Windows tests and the dependency-environment tests run when a path they read changed (a change to only `.md` or `.html` files outside `dotfiles/` and `tasks/` runs the invariant checks alone, secret scan included; a `.ps1` edit adds the two PowerShell jobs). Each run's summary page lists what ran and why. Everything runs every Thursday, on a manual run (`gh workflow run lint.yml`), and for a change to the workflow or the map. A path no rule names also runs everything, so a new top-level file is never under-tested. When a merged pull request leaves `main` with exactly the files its last passing run checked, the push to `main` doesn't run them again. A new test script must be wired into CI and a new `.ps1` into `scripts/check-ps.ps1`; lint fails otherwise.

### Working on the ws program (Rust)

`ws` is being moved from Python (`scripts/ws/`) to a Rust program in `crates/ws`. Hosts never build it: GitHub Actions builds each version, publishes it as a release (`ws-v<version>`), and mise installs it like any other tool. The dotfile commands (`edit`, `diff`, `status`, `record`, `update`, `baseline`, `apply`, `reconcile`) exist only in the binary; the Python has no copy of them. Every other command has moved too: from 0.1.19 the binary hands nothing to the Python, and the Python has no command of its own left. From 0.2.0 the binary has no way to start the Python at all: it never looks for an interpreter (no `WS_PYTHON`, no `mise which python3`), and it needs none for any command, the palette and its previews included (a program a command starts may: the mise task behind `ws health` runs Python). What remains of the Python is one file, `scripts/ws/ws.py`, the notice for a shell that still runs it (from stage 2.8a; the package behind it, `wslib`, is gone): one line on stderr saying the shell is stale, then this host's binary with the same arguments, ending with its exit status (on Linux the notice becomes the binary, so signals and status are the binary's own; Windows starts it and waits, leaving Ctrl-C and Ctrl-Break to it). It knows no command, needs only Python 3.6 and its standard library, refuses with 127 when the binary is missing or cannot be started, and goes in stage 2.8b. The binary reads none of the variables the two once passed each other: the notice still sets `WS_DISPATCH_DEPTH` (its count of hand-offs; at eight it stops with 70) when it starts the binary, refuses a start that carries `WS_SELF` (an older binary handing a command to the Python: 127, naming the update), and passes neither `WS_SELF` nor `WS_NATIVE` on. The binary removes all three from its environment as it starts, so nothing it runs inherits one.

- **Toolchain** (only to work on `crates/`): `mise run rust-toolchain` installs the version `rust-toolchain.toml` pins. It is the one command that runs mise with lock mode off, for that install alone; no bootstrap or update runs it, and no setting changes.
- **Build and test**: `cargo test --workspace`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo fmt --all --check`. Build output goes to `crates/target/`.
- **Run your build**: `WS_REPO=$PWD crates/target/debug/ws <command>`. It reports a `-dev` version and is never installed anywhere.
- **The Python suite through the binary**: `WS_BIN=$PWD/crates/target/debug/ws bash scripts/test-ws.sh` (the suite is `tests/ws`: Python is the test harness here, not something `ws` needs). Without `WS_BIN` the tests that run a command are skipped (the notice runs none), and the run says how many; `WS_RELEASED_0200` and `WS_RELEASED_0118` name copies of those releases for the notice's tests against them. CI's `ws-ci` runs them all, through the binary it builds and the two releases.
- **Held to the Python's records**: what the Python did while it had each command was recorded then (output, exit status, the calls made to stand-in tools, the shell hand-back and the files left behind, in `crates/ws/tests/fixtures`); each reference set (`*_reference`) is held to a digest, and the phase 2 snapshots change only through `WS_BLESS`, for review. `cargo test -p ws` holds the binary to each record, or to the owner's decision a record is marked against. The notice that is left of the Python only hands each command to the binary (`--test phase2` checks that too).
- **Timing**: `scripts/ws-bench.sh --label <name> --out <dir> -- 'usage|--help' 'health|health --help'` (Windows: `scripts/ws-bench.ps1`; `--python-ws`/`-PythonWs` times a `ws.py` beside it; from stage 2.8a this tree's is the notice, whose line on stderr makes every comparison with the binary differ, so such a run fails by design: the option is for an older checkout's bridge), then `scripts/ws-bench-report.py <dir>…` for the table. hyperfine, no shell in between, 5 warm-ups, 40 runs; a case whose two sides do not exit alike and write the same stdout and stderr is not timed, and the run fails (on Windows the two are started without PowerShell rewriting their arguments, and line endings alone, CR LF from the Python and LF from the binary, are not a difference). Use a scratch home, or read-only commands with `WS_STATE_DIR` on a copy. Every program it starts is given `WS_NONINTERACTIVE=1`, a closed input and a pipe for its output, and a deadline (`--deadline`/`-Deadline`, 300 s): one that has not finished ends the run there: it is stopped with what was found under it, nothing more is started, and the script says whether everything it found has ended or names what has not (it does not see a process that detached itself into a session of its own, or on Windows one whose parent has already ended: the command `runs start` runs is one, so time only a harmless command that ends by itself there). Time only commands that end by themselves, never a picker, and never against a home you care about for a command that could open one. Its scratch-state and stand-in checks are safeguards, not a sandbox.
- **Can a binary operate a tree?** `ws check-repo <dir>` (add `--json`) checks what the binary relies on in that tree: the pin, every `ws` command the tasks, hooks, action catalogue and shell wrappers run, that both dotfile hooks lead to `ws baseline`, the update tasks, the kinds of dotfile entry, and the baseline format. CI runs the pinned binary's `check-repo` on every pull request's tree. The pre-apply hook and its task are compared exactly with the forms the binary knows, so changing them needs a release that knows the new form first.
- **The pointer**: `ws activate` makes the binary it is run from this host's `ws`: the link `~/.local/bin/ws` on Linux, a copy at `%LOCALAPPDATA%\workstation\bin\ws.exe` on Windows (a copy holds no path, so a profile directory with spaces or non-ASCII characters is like any other). It activates only the version the checkout pins, replaces only a pointer it wrote, and never a file or link of yours. Every bootstrap and update runs it last in the tools phase (`tasks/ws-activate`, `scripts/ws-activate.ps1`), always from the release mise installed, never from the pointer itself; it never fails a bootstrap. Every shell's `ws` starts that pointer.
- **Releasing**: a change that can affect the shipped executable (`crates/ws/src/**`, which holds everything the program embeds; `crates/ws/build.rs`; `crates/ws/Cargo.toml`; `Cargo.toml`; `Cargo.lock`; `rust-toolchain.toml`; `.cargo/config.toml`; `.github/workflows/ws-release.yml`) must raise the version in `crates/ws/Cargo.toml`; CI's `version-rule` check says so if it doesn't. A change only under `crates/ws/tests` needs no version and publishes nothing; CI still runs every test. A test module inside a file in `src` counts as that file. Nothing in `src` may embed a file from outside it (`crates/wsdev/tests/boundary.rs`). Merging it publishes the release and opens a pull request that pins it (`automation/ws-pin`). `crates/wsdev` holds these rules and is never released.

## Troubleshooting

### Bootstrap reports "Missing required prerequisites: …"

Install everything listed at once (the script collects every gap up front): `sudo dnf install curl git tar` (RHEL/Fedora) or `sudo apt install curl git tar` (Debian/Ubuntu).

### The tools step stops with "Not enough disk space for the mise tools"

The check runs before `mise install` because a disk that fills mid-install leaves tools half-extracted that mise still counts as installed. When an update is short of room it first removes the superseded versions of ordinary tools itself (never node, python or uv, which the language servers and Python environment still run on until the update's last step) and checks again; a shell that was already open may then point at a removed version until restarted. With enough room it removes nothing. The message gives the free and needed space and the largest folders in your home; IDE remote-server caches are the usual culprits (`~/.cache/JetBrains/RemoteDev`, old `~/.vscode-server/cli/servers/*`, `~/.local/share/zed`). It also lists the cache-clearing commands that are safe to run straight away (`mise cache clear`, plus `uv cache clean` and `go clean -cache` when those tools are installed); when an update is only slightly short, they are usually enough. Free the space and re-run. Once the update has succeeded, `mise run tool-env --clean` removes the superseded environments and old tool versions it left behind. If an earlier run already filled the disk, force the tools it cut short (`mise install --force <tool>`, for example `go` when gopls fails with "package cmp is not in std").

### An apply or update stops with "PRE-APPLY CHECK FAILED" or "PRE-APPLY BACKUP FAILED"

Before any dotfile is written, the `pre-dotfiles` hook runs the pinned `ws` to copy aside each local edit the apply would overwrite. It stops the apply, tools included, when it can't do that, so nothing is overwritten unseen.

- **`PRE-APPLY BACKUP FAILED`**: a file couldn't be copied (the message names it, and says why; for *"ws would keep copies of private files in …"* see the end of the next section). Fix the backup directory (`~/.local/state/workstation/dotfiles/backups`, Windows `%LOCALAPPDATA%\workstation\dotfiles\backups`) and run it again, or keep the edits first with `ws reconcile`.
- **`PRE-APPLY CHECK FAILED`**: the check couldn't run.
  - *"…is not installed and could not be installed"*: the pinned `ws` couldn't be downloaded (no network, GitHub unreachable). `mise -C ~ install github:ArrushC/workstation` shows the reason. There is no override for this one: `WS_NO_BACKUP=1` is read by `ws`, and there is no `ws` to read it. Get the network back, then run the update again.
  - *"the check couldn't run: …"* (from `ws` itself, for example `mise dot status` failing): the message says why.
  - *"what is said above has to be settled first"* (0.3.1): the line above it says what is wrong. An interrupted index, or a state directory that leads nowhere: see the next section. An index that is there and can't be read: put its permissions right. A home directory that isn't known, or whose path isn't valid UTF-8: mise makes text of that path and works with the directory of the converted name, which could have a checkout of its own. Set `HOME` to a path that is valid UTF-8 (accents and other scripts are fine). `WS_NO_BACKUP=1` and `WS_BACKED_UP=1` don't change this one.
  - *"mise may deploy what looks like private files that an older ws kept a copy of"* (0.3.1): a `ws` before 0.3.1 kept its backups wherever its state directory was, also in a directory that mise copies to your home. `ws apply` says it too and applies nothing. So do `ws reconcile --apply` and a pick in `ws reconcile`, which leave out just that file, and `ws edit --apply`, which doesn't open the editor then. No variable and no yes changes this one, and ws moves and deletes nothing.
    1. Until it is settled, don't apply with mise directly either (`mise dot apply`, `mise bootstrap`): mise doesn't ask.
    2. Move the directories with such copies (`backups`, `blobs`, or all of that state directory) to a private place that is neither managed by mise nor in the checkout. Don't delete them unseen: one can be the only copy of an edit.
    3. If `WS_STATE_DIR` or `XDG_STATE_HOME` still names the old place, name another one.
    4. See whether git has them (`git -C ~/.config/mise log --stat --all -- <that directory>`), and whether an earlier apply has deployed them (the same directory in your home). What was pushed is known to others: replace the keys and passwords in it.
    5. Run it again.

    ws knows such copies by their names: a file in a directory named like a backup set (`20260101-120000-pre-apply`), or one named by the SHA-256 of what it holds. A directory of your own with such a name is refused too: give it another name, or leave it out with the entry's `exclude`. What ws looks at, and what it doesn't:
    - Where the check itself can't run and you let the apply go on with a variable, such copies are looked for all the same: in each source that mise names or, where mise doesn't name them, in all of the checkout. **What can't be found then is a copy in a source outside the checkout that mise doesn't tell of,** or behind a linked directory in the checkout. The message says the first, and the apply goes on. (`ws edit --apply` says it too where mise gives no answer, and goes on.) So if an entry of yours has its source there, settle what stopped the check before you set a variable. (No entry of this repository has one.)
    - `ws edit --apply` looks before the editor is opened, and not again when it is closed. It refuses the options by which mise would deploy from somewhere else than what it looked at: `--source` (`-s`), `--cd` (`-C`) and `--env` (`-E`, or by its old name `--profile`, `-P`). Leave the option out then, or edit without `--apply`. (`wsa` refuses them too.) With another spelling of a path, or a file that isn't managed yet, every source that mise names is looked at, and all of the checkout: then it can refuse for a copy that this one edit wouldn't deploy.
    - A file whose name is the SHA-256 of what it holds counts as such a copy wherever it lies, and one with a name like that in a directory `dotfiles/blobs`, where ws keeps them, whatever it holds (Git can have changed its line ends). Another program's store can look like that too; only what Git LFS has of the checkout and its submodules (`lfs` in its `.git`) is passed over.
    - As long as such a copy lies anywhere in what mise manages, `ws reconcile` of an unrelated file is refused too where mise itself applies that file (one from a template, say): mise runs the hook before it. Move the copies first.
    - **mise's own `mise dot edit --apply` runs no hook, so nobody looks, and it deploys such copies.** Use `ws edit --apply`. (`mise dot apply` and `mise bootstrap` run the hook, and it stops them. With mise's `MISE_NO_HOOKS` set they don't, nor does `ws update`; `ws apply`, `ws reconcile --apply` and `ws edit --apply` look all the same.)
    - Not looked at: entries with the mode `symlink`, `symlink-each` or `track`. This repository has no such entry, and its lint refuses the first two. (A file with the mode `track` is in mise's own Git history as soon as mise is asked for its status, and goes to that history's remote if you have set one.)
  - On Windows it also appears when PowerShell 7 (`pwsh`) can't start.
- **`…/ws: No such file or directory`** (Windows: *"the pre-apply check could not run"*) with nothing else: mise has the pinned version's directory but the program in it is gone (an install cut short, a file removed or quarantined). `mise install` says "already installed" and repairs nothing; reinstall it: `mise -C ~ install --force github:ArrushC/workstation`.
- **To apply anyway, without a backup**, when the stop is a backup that can't be made (or a check `ws` ran and couldn't finish), for that one run: `WS_NO_BACKUP=1 mise -C ~ run update` (PowerShell: `$env:WS_NO_BACKUP = '1'; mise -C $HOME run update-windows; Remove-Item Env:WS_NO_BACKUP`). Local edits the apply overwrites are then gone; the hook says so.

Nothing in this depends on `~/.local/bin/ws`: the hook finds the binary through mise.

An update that is stopped here has already done what comes before the dotfiles. On Linux: the `git pull`, `miserc.toml`, and, where the host has sudo, the package repositories, the dnf packages and the `/etc` files. On Windows: the `git pull`. No dotfile is written, and none of the tools, services and later steps have run. The checkout is then newer than what is deployed; the next update that gets through brings the two together.

### A replacement was interrupted (the workspace registry, or the baseline index)

`ws` replaces a file by writing the new one beside it, under a name like `.workspaces.json.ws-tmp-<numbers>`, and renaming it. From 0.3.1, if that fails and the old file is no longer there, `ws` keeps the new one (it may be the last whole copy), and every command that would change that state refuses until you have decided. The message lists each such file, the newest first, with its size, its time and whether it is whole, and a command for each whole one. `ws` never chooses or restores one itself.

- **Put one back:** run the command printed under it, `ws baseline put-back <digest>`, in any shell. It is the same command for the registry and for the index. It copies the file with exactly that content to its place, only if nothing is there, looks at the place again, and leaves what it copied from where it is. Status 0: the file you chose is in its place. Status 1: it says why, and nothing was overwritten. One message asks for more: *"another program changed it right after it had its place. Look at it before ws is used"* means that something other than `ws` wrote there at just that moment, so what is there now may not be what you chose. Several files: the newest whole one with the most entries is usually right, but that is yours to judge.
- **Then delete the others** when all is well again: `ws` never does. While one lies beside `baseline.json`, stored contents are not cleaned up (`ws` says so when there are some to remove).
- **In WSL 2, with the state directory or the home on a disk of Windows (`/mnt/c/…`): "could not be written: another program changed it while it was replaced, or it is not found yet: it is not there now"** can be for the second reason. A file that was renamed isn't found for as long as something else still has it open. `ws` waits for that, for a second at most (0.3.1), so this is only said if something held the new file for longer (a scanner, a backup). Look a little later whether the file is there, and compare it with the kept one that the message names. If they are the same, or the file is newer, all is well: delete the kept one, and run the command again (nothing was opened). Before it waits, `ws` writes what it has written once more beside the file, so a `ws` that is ended while it waits (Ctrl-C) loses nothing: the next one names that copy and refuses, as above, until the file is found or you have put the copy back. Look again first, the file itself can still come up. Where such a copy can't be written (a full disk), `ws` doesn't wait and says at once that the write failed. If it can, it leaves an empty file (`.<name>.ws-tmp-0`) beside the registry or the baseline index then, so that the next `ws` refuses too instead of beginning anew. It goes with the next write that succeeds once the file itself is there again. What stays open is the moment between the renaming and that copy, some milliseconds: a `ws` that is killed just then, while something holds the file, leaves nothing that says what was there, and the next one can begin a new registry. And a program that reads the registry or the baseline index without asking for the lock can call it "interrupted" while a `ws` is only waiting: run it again.
- **"unknown action 'put-back'":** the `ws` of this shell is older than the checkout (an update was stopped by the hook before it activated the new one). Run the pinned program itself: `"$(mise -C ~ where github:ArrushC/workstation)/ws" baseline put-back <digest>` (PowerShell: `& "$(mise -C $HOME where github:ArrushC/workstation)\ws.exe" baseline put-back <digest>`).
- **Where it cannot be done so** (Linux: a file system without hard links, or no `/proc`) it says so and changes nothing. Then, with no `ws` running, see that nothing is at that place, and copy the file there yourself (`cp -n`).
- **Begin anew instead:** end every `ws reconcile` that is still open, then move all of the files named there to another directory. Moving is enough, nothing has to be deleted. (A session that had read the index before keeps it as such a file again when it saves. That is also so if you delete `baseline.json` yourself.)
- **"leads nowhere", "cannot be read":** the state directory, or the file, is a link to a place that is away just now (a drive that is not there), or you may not enter it. Nothing has to be put back: bring the place back. Until then what would change something refuses here too, because nobody can tell what is there. A mount point that is empty because nothing is mounted there looks like a new host, and is taken for one.
- **The other baseline indexes.** Each names stored contents (`dotfiles/blobs/`) that the others may not. While any of them lies beside `baseline.json`, `ws` removes no stored content, so after putting one back you can still put another back instead: move `baseline.json` away and run that one's command. Once you delete or move away the others, the next save removes the contents that only they named. To keep every choice, copy the whole `dotfiles` state directory first.
- **"it was changed while this was written":** a dotfile or its source that you, or an editor, saved while `ws reconcile` was writing it stays as you saved it. Look at it again and choose afresh.
- **Other files** are kept in the same way when their replacement failed, and the message names the kept one: a note or a run's record beside its place; a dotfile or its source in `dotfiles/kept` in the state directory, which only you can read and which mise copies nothing from. What you made of a merge's conflicts is there too (`dotfiles/kept/resolve-…`) if the merge was not written after all, and for a template always, with whatever an editor that crashed left beside it. Nothing lists or removes these later: look at them and delete them when you are done.
- **A `ws` that is killed while it writes a dotfile** can leave its temporary file, `.<name>.ws-tmp-<numbers>`. For a source it lies at the top of the checkout, where `git status` shows it and mise takes nothing from. For a deployed file it lies beside that file, and there one command would carry it into the repository: `mise dot add <that directory>`, typed by you. Delete it first. `ws record`, `ws apply` and an update don't.
- **"ws would keep copies of private files in what mise manages or git has, or may":** the state directory (`WS_STATE_DIR`, `XDG_STATE_HOME`, or a link on the way to it), or a link that you made of its `dotfiles/backups` or `dotfiles/blobs`, leads into the checkout, or into a directory that is a dotfile entry, here or in the repo. Backups, baselines and kept files are copies of files such as `~/.ssh/config`: from there they could be deployed, recorded or committed. So ws makes none there. `ws reconcile` lists and changes nothing, the hook after an apply records nothing, and an apply that would need a backup stops (`WS_NO_BACKUP=1` for that run applies without one). Have the state directory elsewhere, and look at what is in the old one: ws neither moves nor removes it.
  - ws refuses rather than guesses. A part of an entry that its `exclude` leaves out counts as managed all the same. Names that differ only in upper and lower case count as one, on Linux too (a disk of Windows under WSL takes no notice of case). Where a path leads can't always be told (no permission on the way, a loop of links, a path below a file): then it refuses too, and names the path.
  - It doesn't notice a directory that is mounted in a second place (a bind mount), nor a link on mise's side that leads nowhere yet.
  - This is about copies of dotfiles. The workspace registry, notes and the records of runs are written wherever the state directory is; so is an index that you put back yourself (it holds names, times and digests, no contents).
- **"Invalid cross-device link" (os error 18; on Windows 17):** the source that a record or a merge writes is on another file system than the top of the checkout (something is mounted there, or a directory in it is a link to another disk). ws writes a source by way of the checkout's top, and never beside it, where mise would deploy a half-written file. Nothing was written. Edit that file by hand, or have it on the checkout's file system.
- **"… cannot be compared with what is in the backup (it is not an ordinary file)"**, on Windows, of a file that looks ordinary: the volume keeps its files behind reparse points that programs can see (a deduplicated server volume). ws can't tell such a file from a link, so it leaves it. Files that OneDrive keeps in step are not concerned.
- **Before an older `ws` runs on this host** (a rollback to 0.3.0 or before): finish this first, with 0.3.1, and close sessions of an older `ws` that are still open. An older `ws` doesn't know the state: it begins a new registry with one entry, or a new baseline index, and removes the stored contents that its new index doesn't name. So look for `.workspaces.json.ws-tmp-*` in the state directory and `.baseline.json.ws-tmp-*` in its `dotfiles` directory, put back what has to be put back, and move the rest to another directory, together with a copy of `dotfiles/blobs` if you may want one of them later. `ws open --list` and `ws baseline status` say nothing about it when all is well.

### When ws is missing, stale or not ours

`ws activate` keeps one pointer to the pinned release: the link `~/.local/bin/ws` on Linux, a copy at `%LOCALAPPDATA%\workstation\bin\ws.exe` on Windows. Every bootstrap and update refreshes it; the line `ws: active: ...` or `ws: already active: ...` says so. Provisioning never depends on it, so each case below is safe to fix at leisure.

- **`ws: … is missing …` and exit status 127** from `ws` in any shell: the pointer isn't there (or, on Linux, can't run). The shell doesn't fall back to anything. The next bullet's commands put it back; `mise` itself needs no `ws`.
- **`ws: this shell's ws is from before an update: open a new shell …`** on stderr before a command's own output: the shell was opened before its `ws` function switched to the binary and still runs `scripts/ws/ws.py`, which is now only this notice. The command ran all the same, in the binary. Open a new shell, or run `exec $SHELL` in bash or zsh (in Nushell or PowerShell, open a new tab or window; there the line ends at "open a new shell to get the current one"). A later stage deletes the notice; a shell that old would then get Python's "can't open file" and exit 2.
- **`ws: this command is the ws program's now, and the one that started this (…) is too old to have it`** and exit status 127: an older release of `ws` (0.1.18 or before) at that path handed a command to the Python, which has none any more. `mise -C ~ run update` brings it up to date. If every command says it even after the update, the shell itself is older than the update and carries a stale `WS_SELF`: open a new shell (the message says both).
- **Missing, or an older version** (`~/.local/bin/ws --version` isn't the pin): run `mise -C ~ run update` (Windows: `mise -C $HOME run update-windows`). To refresh only the pointer, run the task the update runs: Linux `mise -C ~ run --skip-tools ws-activate`; Windows `mise -C $HOME run --skip-tools ws-activate-win`. It starts `ws activate` from mise's install of the pinned release, which is the only place to start it from: never the pointer.
- **`ws activate: FAILED`** at the end of an update's tools phase: the activation didn't succeed, and the lines above it (from `ws activate` itself) say why and what state the pointer is in. Usually it is untouched; the cases below say when it is not.
- **"… is not a link ws made" / "is not a copy ws put there"**: something else is at that path (your own script, another program, or a copy changed since). `ws` never replaces it. Move it aside (`mv ~/.local/bin/ws ~/.local/bin/ws.mine`; `Rename-Item $env:LOCALAPPDATA\workstation\bin\ws.exe ws.mine.exe`) and run the activation again.
- **Interrupted, or a replacement that failed part-way** (the machine went down mid-update; on Windows, *"the old one could not be put back: it is at …"*): run the activation again; it finishes the job. On Windows a running copy is replaced in two moves (the old one aside, the new one in), so if that stops between them `ws.exe` is absent until the next activation ("not found", never the wrong program). The old copy is the `.ws.exe.ws-old-*` beside it, which a later activation clears once it has stopped running.
- **"another ws activate has held … nothing was changed"**: two ran at once and one gave up after 30 seconds. Run it again.
- **Blocked by endpoint protection on Windows** (the copy can't be written, or is quarantined): `ws activate` reports it and does not retry or work around it; its message says whether the previous copy is still in place. Provisioning still works, because the hooks don't use the pointer. Have `%LOCALAPPDATA%\workstation\bin\ws.exe` allowed the way the mise-installed `ws.exe` is, then run the activation again.
- **"is not the version this checkout pins"**: the binary you started isn't the pinned release. `mise -C ~ run update` installs the pinned one and activates it.

### `ws claude-settings` refuses, or asks about permission rules

From 0.3.0 `ws` can merge `~/.claude/settings.json` itself. **Nothing runs it yet:** `ws update` and the bootstraps still use the jq merge, and until a later release switches them over the command does something only where you type it. It says numbers, files and the names of the three lists (`allow`, `ask`, `deny`), never a rule or a value of yours. `ws claude-settings --compare` shows what a merge would do to the rules and changes nothing. It doesn't see everything that can stop one. What it leaves out: the file system of the copies' directory, and of the state directory until `ws` has a directory of its own there; a link in the place of the copies' directory; a second name (a hard link) of the record; and on Windows, where the settings are encrypted, whether the directories are. Until that later release, rules of your own don't last, whatever you decide with it: the jq merge in the next `ws update` replaces the three lists by the repository's, as it always has.

It ends with 0 (merged, or nothing to do), 1 (not merged; the settings are as they were unless it says otherwise), 2 (other words than its own), 3 (merged, but something stops the guard hooks, or may) or 4 (merged, but some permission rules wait for you, or your decision was not carried out). `--compare` merges nothing: it ends with 0, also where a merge has something to do, with 4 where rules would wait and with 1 where a merge would refuse. `--adopt-rules` merges nothing either: its 0 is that the record is as you decided.

- **"it is empty"** or **"there is only white space in it"**: a program may be about to fill the file, or a save was cut off, so `ws` leaves it. Close Claude Code on this host and wherever else it uses this home, and look again. If the file has content now, run `ws claude-settings`. If not, put a copy of your settings in its place (your own, or one of those below) or delete it, and run that then. After a copy, do "After restoring settings" below.
- **Rules that wait (status 4)**: `ws` can't tell whether they are yours or ones the repository has dropped. They are listed in `question.json`, which the message names. The two commands it prints keep them all (`--keep-rules`) or remove them all (`--drop-rules`). To keep only some, delete the others from the file yourself, run `ws claude-settings` again, and keep the rest by the state that it names then. The third decision, `ws claude-settings --adopt-rules <state>`, is for rules that were there before `ws` kept a record: it says once that those in the file that are the repository's count as `ws`'s, so that they go when the repository drops them. It changes the record and nothing in the settings. `--compare` prints the state that it takes, once `ws` has a record it can use: before the first merge, and after a lost record until the next one, there is none to change. (Where there is no settings file, the decision is not carried out.) The record is about one home as `HOME` spells it: by another spelling (through a link, say) `ws` begins a new one, which removes nothing and can ask again.
- **Hooks of your own that run a file of ours**: a hook in an event that the repository sets, whose command has `/.claude/hooks/` or `/.claude/notify.sh` in it, counts as an older one of the repository's and goes, as in the jq merge. Keep your own scripts somewhere else.
- **It is a link**: `ws` replaces files, and would replace the link by one. If the link is yours, put a file with the same content in its place. The same goes for a link, a directory or a file too large among `ws`'s own files in `claude-settings` (below): move it away, and the next run makes a new one.
- **"belongs to another account"** or **"another user"**, of the file or, on Linux, of your home directory: somebody else can have written what is in it, and hooks run programs, so `ws` changes nothing, also when `~/.claude` in that home is yours. Look who it is first (`ls -ld`, or `(Get-Acl <path>).Owner` in PowerShell); don't take over what you don't know. The usual reason on Linux is `sudo`: run it as yourself. A link to a home of your own is followed. On Windows the home isn't asked, because a profile often belongs to the system or the administrators; the settings file is.
- **"it is encrypted on the disk, and what is made of it in … would not be"** (Windows): `ws` keeps no copy in the clear of settings you have encrypted. `cipher /c <path>` shows the encryption of a file and of its directory; what to change is yours to decide.
- **Status 3**: each line names what stops the hooks that guard Claude Code. No such line doesn't mean that they run. `ws` doesn't see a value that makes Claude Code skip the whole file (`claude doctor` shows that), a project's settings, options on its command line (its restricted mode among them), a policy from the Windows registry, from a server or, in WSL, from Windows, a hook's own needs (`jq`, `python3`; Git Bash on Windows), or a session that was open before the merge.

**Encryption covers the settings' directory and nothing else.** That `~/.claude` is encrypted, with EFS or with `fscrypt`, doesn't mean that what `ws` keeps elsewhere is. The copies, the record of whose rule is whose and `question.json` are in the state directory (below). On Windows `ws` checks each of them while the settings are encrypted. On Linux it doesn't know about `fscrypt`: encrypt the state directory too if you need that. Either way, a copy made before you encrypted the settings stays in the clear; `ws` neither lists nor removes it, so look through the copies' directory yourself.

### After restoring settings

`ws claude-settings` keeps a private copy of `~/.claude/settings.json` before it replaces it, in `~/.local/state/workstation/claude-settings/copies` (Windows `%LOCALAPPDATA%\workstation\claude-settings\copies`; the time in the names is UTC). With `XDG_STATE_HOME` or `WS_STATE_DIR` set, that directory is where they say. Of the names that begin in the same way the last is the newest; `ls` shows the kinds one after the other, so look at the times, not at the end of the list. Where a clock was put back, a name can have the time of the copy before it. The newest 50 ordinary ones stay. Those of a first merge, a recovery and an adoption (`first-…`, `recovery-…`, `adoption-…`) are never removed. **`record-…` and `adoption-record-…` are not settings:** they are copies of `ws`'s record of whose rule is whose, are never removed either, and must not be put in the place of `settings.json`. (After a first merge that failed when it had made `ws`'s own directory and no record yet, the next one is a recovery.) To go back to one, close Claude Code, run the command that the merge printed (`cp <copy> ~/.claude/settings.json`; PowerShell: `Copy-Item -LiteralPath`) and start Claude Code again. That command replaces what is there and keeps no copy of it.

**Then review the permission rules.** An old settings file, one from another host, or a lost record can bring back a rule that the repository has dropped, without a word, and an old `allow` rule goes on allowing. `ws` can't tell such a rule from one of yours, and keeps it. The same goes for the first merge on a host.

1. Run `ws claude-settings`, then `ws claude-settings --compare`: for each list that both have it says how many rules the file has and how many of those the repository names too.
2. Open `permissions` in `~/.claude/settings.json` beside `permissions` in the checkout's `dotfiles/claude/settings.enforced.json`, the current policy. A rule in the first that isn't in the second is yours or an old one. Look at all three lists, `allow` first.
3. Delete what you don't want. `git log -p -- dotfiles/claude/settings.enforced.json` in the checkout shows where a rule came from.
4. Run `ws claude-settings` again.

### Pull fails with "Authentication failed"

The bootstrap scripts clone and pull anonymously. A checkout made while the repo was private may still hold that era's token in `.git/config`, and once it expires GitHub rejects it instead of falling back to anonymous access. Remove it: `git -C ~/.config/mise config --unset http.https://github.com/.extraheader` (on Windows, `-C $env:USERPROFILE\.config\mise`).

### SSH keeps prompting for a password after ssh-copy-id

The key landed but sshd is not using it. On the target, check `/etc/ssh/sshd_config` has `PubkeyAuthentication yes` and `AuthorizedKeysFile .ssh/authorized_keys`, that `~/.ssh` is 700 and `~/.ssh/authorized_keys` is 600, and on SELinux run `restorecon -R -v ~/.ssh`.

### ssh-keygen on Windows asks for a passphrase

`bootstrap.ps1` passes an empty passphrase the way its PowerShell needs (`''` on PowerShell 7.3 and later, `'""'` on Windows PowerShell). If it still prompts, press Enter twice; the rest of the flow is unchanged. By hand in PowerShell 7, use `ssh-keygen -t ed25519 -N ''`: there `-N '""'` sets a passphrase of two quote characters.

### Copying inside a remote Zellij session doesn't reach the Windows clipboard

Zellij runs remotely, so the only path to your clipboard is the OSC 52 escape sequence, which it uses only while `copy_command` is unset in `~/.config/zellij/config.kdl`. Setting it (xclip, wl-copy, pbcopy) runs a program on the remote box, where there is no display, and every yank silently goes nowhere; the tracked config leaves it unset on purpose. All three Windows terminals accept OSC 52 (Warp via `osc52_clipboard_access = "write_only"` in its tracked settings). If copy still fails, reconnect (zellij reads its config at session creation: `zellij kill-session main`) and check the config parsed with `zellij setup --check` (must say `Well defined`; KDL comments are `//`, and a single `#` line invalidates the file so zellij silently uses defaults).

### Zellij's tabs and pane borders are green, not mauve

Green is zellij's built-in catppuccin-mocha. The repo's `catppuccin-mocha-mauve` theme (`~/.config/zellij/themes/`) re-accents the chrome to mauve `#cba6f7`. Seeing green means it is not in effect: the session predates the change (zellij reads config at creation; `zellij kill-session main` and reattach), or the theme file did not deploy (`ls ~/.config/zellij/themes/` on the host zellij runs on, the remote box; if missing run `ws update` there). `zellij setup --check` says `Well defined` even for a nonexistent theme name, which is why `scripts/check-invariants.sh` checks the `theme "<name>"` line against `themes/*.kdl`; run `mise run lint` if you suspect the config. Green pane exit codes are deliberate (success green, failure red).

### SSH tab dies with "client_loop: send disconnect: Broken pipe" and floods the pane with garbage

The tracked `~/.ssh/config` sets `ServerAliveInterval 30`, `ServerAliveCountMax 3` and `TCPKeepAlive yes`, so dead connections are detected in about 90 seconds (confirm with `ssh -G <hostname> | grep -i serveralive`). When a pipe does break, reconnect from a new tab with `ssh -t <user>@<host> hcs main`, which is back on the same shell (herdr-core kept it running); then close the dead tab. Per-host overrides go in `~/.ssh/config.local`, which the tracked config includes at the top so it wins over the `Host *` defaults.

### Warp: missing Tab Configs, wrong theme, or it opened PowerShell instead of AlmaLinux-9

Warp hot-reloads `settings.toml`, so `ws apply` lands theme and font changes at once, but it reads Tab Configs only at launch, so a regenerated set needs a full Warp restart. Missing Tab Configs: re-run `.\bootstrap.ps1` (it rebuilds the local-shell entries every run; if it says Warp is not installed while it is, the Uninstall-registry DisplayName changed, which the generator keys off). Stock theme: it is referenced as `catppuccin-mocha.yaml` under `%APPDATA%\warp\Warp\data\themes\`; `ws apply` restores it. Opened PowerShell: Warp falls back when it rejects `new_session_shell_override`; use the WSL AlmaLinux-9 Tab Config and re-check the key against Warp's settings schema. Edits keep coming back: change them in the Settings panel, then `ws record`, and keep Warp's `is_settings_sync_enabled` off so cloud sync does not fight `ws apply`. The same host in two tabs mirrors itself (both attach the same zellij session). Nushell looks broken in Warp because Warp does not support it; use Windows Terminal.

### Windows Terminal shows old settings / leftover SSH host profiles

An edit in the repo needs `ws apply` before Windows Terminal sees it; `settings.json` then hot-reloads. SSH profiles come from `%USERPROFILE%\.ssh\config.local`: re-run `.\bootstrap.ps1` after editing, then close every Windows Terminal window (it reads `Fragments\` only at launch). If edits keep reverting, the Settings UI re-serialised `settings.json`; run `ws record` before the next `ws apply`.

### bootstrap.ps1 aborts with "Git is required but isn't on PATH"

Git is a prerequisite the script does not install. Install Git for Windows (`winget install Git.Git`), reopen PowerShell and re-run. The GitHub CLI is not one (mise installs it); authenticate once afterwards with `gh auth login`.

### bootstrap.ps1 says the mise download "did not match the pinned checksum"

Only mise is checksum-pinned by `bootstrap.ps1` (`$MiseSha256` for `$MiseVersion`). Every other CLI tool is verified by mise against the sha256 in `mise*.lock`, and winget checks each GUI app's installer against its manifest. The script never installs an unverified mise: with an older mise installed it warns and carries on with that one, and with none it stops. A one-off mismatch is usually a corrupted download, so re-run `.\bootstrap.ps1`. If it persists, the pin is stale (upstream re-published the asset) or the download is being tampered with: re-download the pinned zip, recompute its hash, and update `$MiseSha256`:

```powershell
(Get-FileHash -Algorithm SHA256 .\<asset>.zip).Hash.ToLower()
```

### bootstrap.ps1 stops with "mise did not load config.windows.toml" or "'mise config ls' failed"

Both stop the run before `mise bootstrap` (continuing would skip the Windows dotfiles and apps). "Did not load config.windows.toml" means `miserc.toml` was not honoured, usually because `-RepoPath` is outside `%USERPROFILE%\.config\mise` (mise reads `miserc.toml` from there); `mise -C $env:USERPROFILE config ls` shows what loaded. "'mise config ls' failed" prints mise's own error: usually an installed mise older than `config.toml`'s `min_version` (a mise download that failed after a bump; re-run once the download succeeds), or a TOML error in a config file.

### PowerShell aliases / adminpw / ws* don't load (the profile seems ignored)

Usually Documents folder redirection (OneDrive or corporate): PowerShell loads `$PROFILE` from the redirected location, but the managed profile deploys to the literal `%USERPROFILE%\Documents\PowerShell\`. `bootstrap.ps1` drops a one-line loader at the real `$PROFILE` automatically. Before re-running it, confirm the mismatch and create the loader yourself:

```powershell
# differs from %USERPROFILE%\Documents\WindowsPowerShell\...? Documents is redirected
$PROFILE.CurrentUserCurrentHost
# point the real $PROFILE at the managed canonical
$dir = Split-Path $PROFILE.CurrentUserCurrentHost
New-Item -ItemType Directory -Force -Path $dir | Out-Null
'. "$env:USERPROFILE\Documents\PowerShell\Microsoft.PowerShell_profile.ps1"' | Set-Content $PROFILE.CurrentUserCurrentHost
```

### mise bootstrap failed with a dnf error naming one package

The dnf batch is all-or-nothing: one unresolvable name fails the whole install. Confirm the name for this host's repos with `dnf repoquery <name>`; a metadata refresh, a disabled repo, or a typo in a new line are the usual causes. Fix the entry and re-run `mise bootstrap --only packages --yes`.

### A bootstrap phase fails and blocks the rest

`mise bootstrap` runs phases in fixed order (packages, files/services/compose, repos, dotfiles, tools, then the bootstrap task) and stops at the first failure. Re-running `./bootstrap.sh` is idempotent and only retries what failed. If one phase is wedged on something outside your control (a flaky mirror, a proxy), skip it to make progress, then re-run the full script once the cause is fixed, because a skipped phase leaves real drift (see `mise run health`). Use `mise bootstrap plan` first to see what a phase would do.

Example: `mise bootstrap --skip packages --yes` (comma-separate or repeat `--skip`).

### mise dot apply / mise bootstrap fails with "Variable … is not defined" — and nothing got applied

One broken template aborts the whole dotfiles apply and writes nothing: a single undefined Tera variable or failing `exec()` in any `template` entry fails the run. mise prints the target, the source file and the error first, then generic boilerplate you can ignore. To find the culprit, apply template entries one at a time, or run the repo check that does this for every `.tera` file under both `MISE_ENV` sets (`linux`, `windows`). Then fix the template (guard with `is defined` or `default(value=...)`) and re-run `ws apply`. CI runs `scripts/check-templates.sh` so this is caught before it reaches a host.

```bash
mise dot apply --force --yes -- "<target>"   # one entry at a time, names the failure precisely
bash scripts/check-templates.sh                    # does exactly this for every .tera file, both MISE_ENV sets
```

### mise dot apply / mise bootstrap refuses with "refusing to overwrite existing files (use --force)"

`copy` and `template` targets refuse to replace a pre-existing file that already differs (even `--dry-run` exits 1). That is expected on a fresh host's first apply (for example `/etc/skel`'s `~/.bashrc`), and the bootstrap scripts pass `--force-dotfiles` automatically while the `dotfiles-first-apply-done` marker is absent (`~/.local/state/workstation/`, or `%LOCALAPPDATA%\workstation\` on Windows). Once it is written, the message means a real conflict: a file you or another tool created at that exact path. Inspect it, then either let the dotfiles win with `mise dot apply --force --yes -- "<target>"` or move the file aside. Do not use `--force-dotfiles` or `--force` as a reflex; it discards whatever was there.

### ws update fails with "fatal: Not possible to fast-forward, aborting"

This checkout has an uncommitted change (a hand-edited pin, a `ws edit` edit to a `dotfiles/` source, a `ws record` write, or mise rewriting a lock file), and `git pull --ff-only` refuses to run against it. `mise run health` has a "repo checkout" row with the count. Commit and push the change, or stash it, then re-run `ws update`:

```bash
git -C ~/.config/mise status --porcelain          # see what's dirty
git add -A && git commit -m '...' && git push   # keep the edit (or: git stash)
```

### A copy-mode file (Warp / Windows Terminal / Zed / VS Code settings) reverts after ws apply

Expected: those apps rewrite their file in place from their UI, so the copy in `$HOME` and the tracked source drift apart, and the next apply overwrites your UI edit with the stale source (`ws apply` shows the diff and asks first; `ws update` doesn't). Record the live file back to source before the next `ws apply`/`ws update` with `ws reconcile` (one file at a time, and it says whether the repo changed too) or `ws record` (every changed file entry), then commit the updated source. If an apply already overwrote it, the pre-apply backup has it (`ws reconcile --backups`), unless that apply printed `no pre-apply backup` (its check couldn't run) or was run with `WS_BACKED_UP=1`.

### I edited a file in $HOME directly (e.g. ~/.claude/CLAUDE.md) and ws apply reverted it

Deployed targets are independent copies, so a direct edit never reaches `dotfiles/`. `ws apply` prints the diff and asks before overwriting a local edit; a silent overwrite means it went through `ws update` or the raw `mise bootstrap --only dotfiles --yes` form, which overwrite by design. Record the edit before re-running `ws apply`: `ws reconcile` records any file, including one inside a directory entry; `ws record` records FILE entries; `mise dot add <the directory>` replaces a whole directory entry's source. Then commit. If `ws update` or a raw apply already overwrote the edit, the `pre-dotfiles` hook backed it up first (an apply whose backup failed stops instead; one that printed `no pre-apply backup` didn't take one): `ws reconcile --backups` lists it with its restore command.

### mise bootstrap plan / status asks for a sudo password and hangs (no TTY)

Any `[bootstrap.linux.firewall]` table makes mise re-exec itself with sudo even for read-only `plan`/`status`, and a non-interactive session has no TTY to answer, so it hangs or fails with "sudo: a password is required". This repo ships no such table on purpose (`mise run health` would break on every host). If one was added to a config that loads unconditionally, remove it, and open ports the `firewall-cmd` way inside a `post-packages` hook task, which only runs during a real `mise bootstrap --yes`.

### pueue status fails, or pueued isn't running

Check the unit, then its log: `systemctl --user is-active dev.mise.pueued.service` and `journalctl --user -u dev.mise.pueued -n 20`. The usual cause is a missing or stale `~/.config/mise/miserc.toml`, so the shim errors with something like "No version is set for shim: pueued". The unit has no `Environment=MISE_ENV`; the shim reads `miserc.toml`. Fix with `mise run update` (it rewrites `miserc.toml` and clears any old `MISE_ENV` export), then `systemctl --user restart dev.mise.pueued.service`.

### Colors look banded or 8-bit on a remote host

The remote app only emits truecolor if `$COLORTERM=truecolor` is set, which the tracked `zshrc`/`bashrc` do (and, on Windows, the PowerShell and Nushell profiles). Run `ws update` on the affected host, open a new shell, and check that `echo "$COLORTERM"` prints `truecolor`.

### Tofu boxes / missing icons after install

Symptoms: starship shows boxes, eza rows show empty cells, lazygit/k9s/yazi look broken, or Windows Terminal says "Unable to find the following fonts: JetBrainsMono NFM". JetBrainsMono Nerd Font Mono is not loaded.

- **Linux:** `fc-list | grep -i 'jetbrainsmono nerd font mono'` should list 6 entries; if empty, `mise run fonts`, then restart shells. A WSL host says fonts are skipped: intentional, run `bootstrap.ps1` on the Windows side.
- **Windows:** `Test-Path "$env:LOCALAPPDATA\Microsoft\Windows\Fonts\JetBrainsMonoNerdFontMono-Regular.ttf"` should be `True`; if not, re-run `bootstrap.ps1` (idempotent). If the file exists but apps cannot find the font after a reboot, Windows did not load the HKCU per-user font at logon; re-run `bootstrap.ps1` to re-create the `WorkstationNerdFontActivate` logon task and re-activate the current session.
- VS Code and Zed cache font lists at launch: quit and relaunch. On Windows the family name must be `JetBrainsMono NFM`, not `JetBrainsMono Nerd Font Mono` (Nerd Fonts shortens the GDI name to fit 31 characters). Restart Windows Terminal to re-enumerate fonts.
- Both OSes install the font from the one `github:ryanoasis/nerd-fonts` pin in `config.toml`. `mise where github:ryanoasis/nerd-fonts` must list the six `JetBrainsMonoNerdFontMono-*.ttf` files; if not, run `mise install github:ryanoasis/nerd-fonts` (on Windows from `%USERPROFILE%`), then `mise run fonts` (Linux) or `bootstrap.ps1` (Windows).

### Shell startup / a PATH-scanning command feels slow on WSL

With `appendWindowsPath=true`, WSL2 appends the whole Windows `%PATH%` (about 90 `/mnt/c` directories), and looking up a binary that does not exist stat-walks every one over the slow 9p mount (about 1.5 s per miss, compounding with every probe a shell rc runs). The tracked `/etc/wsl.conf` sets `appendWindowsPath=false` (deployed by `mise bootstrap` from `configs/wsl/wsl.conf`); run `wsl --shutdown` from a Windows terminal and reopen. The tracked `~/.zshrc` and `~/.bashrc` re-add only the two Windows dirs still needed (PowerShell for `~/.claude/notify.sh` toasts, and system32 for `clip.exe`). Verify in a fresh tab that `echo $PATH | tr ':' '\n' | grep -c /mnt/` drops from about 90 to about 2.

Other Windows executables (explorer.exe, VS Code's `code`) leave the WSL `$PATH`; re-add any you want in `~/.zshrc.local`.

### WSL disk (ext4.vhdx) keeps growing — freed space never returns to Windows

WSL2 VHDs grow on demand and never shrink by themselves. The auto-shrink feature (sparse VHD) is disabled upstream on WSL 2.5 and later after data-corruption reports (microsoft/WSL #13075), so the tracked `sparseVhd=true` is inert for now and `wsl --manage <Distro> --set-sparse true` refuses unless forced. Reclaiming is manual and the repo deliberately does not automate it. Find the VHD (regular PowerShell), then reclaim in an admin PowerShell (`Optimize-VHD` needs the Hyper-V module; without it use diskpart). Both are manual maintenance:

```powershell
Get-ChildItem HKCU:\Software\Microsoft\Windows\CurrentVersion\Lxss | ForEach-Object { Get-ItemProperty $_.PSPath } | Select-Object DistributionName, BasePath
wsl --shutdown
Optimize-VHD -Path "<BasePath>\ext4.vhdx" -Mode Full
# no Hyper-V module: run diskpart, then inside it
select vdisk file="<BasePath>\ext4.vhdx"
attach vdisk readonly
compact vdisk
detach vdisk
exit
```

Unsafe opt-in, only if you accept the corruption risk Microsoft disabled it over (back up first): `wsl --export <Distro> D:\backup\<Distro>.tar`, then `wsl --manage <Distro> --set-sparse true --allow-unsafe`.

RAM is the separate, already-solved half: `autoMemoryReclaim=gradual` in the tracked `.wslconfig` returns cached VM memory to Windows.

### LSP servers — a language server is missing after mise bootstrap

`mise bootstrap`'s tools phase installs all declared language servers, including specialist servers such as rust-analyzer. The Node-based servers and TypeScript share `environments/lsp/package-lock.json`. Their launchers remain in mise's Node bin directory, but dependency updates never reinstall Node. Repair them with `mise run tool-env` on Linux or `mise run tool-env-win` on Windows. Check `mise doctor` for activation and shims; TypeScript stays on 5.x for compatibility. Claude Code's C/C++ server is clice, a mise tool (`github:clice-io/clice`); on Linux `ws update` also links it at `~/.local/bin/clice`, the fixed path Zed's settings start. The editors' clangd (helix, Neovim) comes from dnf (`clang-tools-extra`) on Linux. The same post-tools installer runs during initial setup and ordinary updates.

### C / C++ toolchain — a tool is missing, or ninja / vcpkg behaves oddly

The compilers, debuggers and analysis tools (gcc-c++, clang, clangd/clang-tidy/clang-format, lldb, valgrind, cppcheck, cmake, meson, ninja-build, heaptrack, sanitizer runtimes) install through dnf (with sudo). Several come from EPEL/CRB; the `config.linux.toml` `pre-packages` hook (`mise run enable-el-repos`) enables both before the batch. If a package still does not resolve, enable them by hand and re-run:

```bash
sudo dnf install epel-release
sudo dnf config-manager --set-enabled crb   # EL9 Alma/Rocky/Stream (powertools on EL8)
# subscribed RHEL instead: sudo subscription-manager repos --enable codeready-builder-for-rhel-<8|9>-$(uname -m)-rpms
mise bootstrap --only packages --yes
```

`ninja: command not found`: on RHEL the binary is `ninja-build`; if a project hard-codes `ninja`, link it once with `ln -s "$(command -v ninja-build)" ~/.local/bin/ninja`. Which gdb is which: see **gdb** under Daily use. vcpkg lives at `$VCPKG_ROOT` (`~/.local/share/vcpkg`, a user-owned clone at the pinned tag, exported by the shell rc on Linux hosts), so classic `vcpkg install <pkg>` needs no sudo (manifest mode is still preferred); missing entirely, run `mise run vcpkg`. Prefer compiler sanitizers (`-fsanitize=address,undefined`, 2 to 4 times overhead) over Valgrind (20 to 50 times) for everyday checks.

### wpy not found, or import textual fails in it

Run `mise run python-env --rebuild` on Linux to build a fresh generation from the committed lock. On Windows run `python "$env:USERPROFILE/.config/mise/scripts/tool-env.py" python --rebuild`. This repairs the environment without upgrading dependencies. To upgrade libraries, update `environments/python/pyproject.toml`, run `uv lock --project environments/python`, test, and commit both files. Old generations are deleted only by `mise run tool-env --clean`, which also prunes the runtimes they used; a plain `mise prune` breaks the kept generations (not the published one). Legacy `~/.local/lib/python3.*` user-site packages are never touched.

### NFS tools (showmount, nfsstat, autofs) are missing on a host

The NFS client group (`nfs-utils`, `nfs4-acl-tools`, `autofs`) is in `config.linux.toml`'s dnf batch, so every Linux host with sudo gets it (on WSL it is inert: Windows is the NFS/SMB client). Re-run `mise bootstrap --only packages --yes`. `autofs` is installed but not enabled (no maps yet does nothing): write your maps, then `sudo systemctl enable --now autofs`.

### bootstrap.ps1 popped a UAC prompt (or SSHFS-Win reports "winget exited")

That is the SSHFS-Win install, the one deliberate exception to the admin-free bootstrap: it depends on WinFsp, a kernel-mode driver, so elevation is unavoidable. A host without WinFsp sees two prompts, one for WinFsp and one for SSHFS-Win. It needs winget (App Installer); without it the GUI-app step is skipped. It is best-effort: declining or being offline skips it with a warning, and an already-installed machine never sees the prompt. Install it later with `winget install --id SSHFS-Win.SSHFS-Win` (pulls WinFsp) or re-run `.\bootstrap.ps1` and accept; suppress the attempt with `-SkipElevated`. A prompt while Warp installs is winget adding the VC++ runtime Warp depends on (`-SkipElevated` does not cover it). Once installed, mount with `net use X: \\sshfs\user@host` or browse `\\sshfs\user@host` in Explorer.

### Zellij's top bar is plain, shows a "permission" request, or renders boxes instead of rounded pills

The top bar is the zjstatus plugin. A permission request is the one-time first-run prompt on that host: click the bar (or CTRL+P then ↑) and press Y; the grant is cached in `~/.cache/zellij/permissions.kdl`. A plain built-in bar, or an "ERROR IN PLUGIN" bar, means `~/.local/share/mise/installs/github-dj95-zjstatus/latest/zjstatus.wasm` is missing on that host: zellij loads the plugin straight from mise's install dir (no copy step, not a `[dotfiles]` entry), and `/tmp/zellij-<uid>/zellij-log/zellij.log` names the path zellij tried. Reinstall it with `mise install github:dj95/zjstatus` (user-level, no sudo), then `zellij kill-session main` (plugins load when a session is created).

Boxes instead of pills mean the terminal you attach from is not using a Nerd Font (JetBrainsMono NFM on the client side).
