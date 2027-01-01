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
- **mise-action:** the steps that run on Windows use `jdx/mise-action` at v5.1.0 by commit (the hosted
  image has no `unzip`, which v4 needs); Linux-only steps stay `@v4`. Nothing bumps the commit pin: change
  it by hand, every Windows-reaching step together (v5.1.1 and v5.4.0 change behaviour the jobs rely on).
- **CI scope:** `lint.yml`'s `scope` job runs `scripts/ci-scope.sh` on the changed paths; every other job reads
  its output (`!= 'false'` under `!cancelled()`, so a failed scope job runs everything). A test that starts
  reading a new path gets that path in its scope plus a case in `scripts/test-ci-scope.sh`; an unlisted path
  runs everything. A new `scripts/test-*` must be run by `lint.yml` or `check-invariants.sh`, and a new `.ps1`
  listed in `scripts/check-ps.ps1` (`check_ci_coverage`). `scripts/test-ws.sh` runs one test class per process
  (`tests/ws/run_parallel.py`): ws tests must not share state outside their scratch homes.
- **Task names** must not collide with mise built-ins (`mise fmt` is one; ours: `mise run fmt`).
- **Interactive tests never touch a live home** (the owner's rule, 2026-12-08, after key presses
  sent to real shells ran mistyped commands on three hosts; phase 2 evidence, "The key-press incident"):
  - Never automate key presses against a shell working on a real host's live home, repository or
    persistent state. Native interactive acceptance on the owner's real Windows environment is the owner's.
  - Automated interactive testing uses a genuinely isolated scratch environment: the checkout, the
    executable pointer, configuration, state, working directory and the external tools' data (mise,
    zoxide, atuin, shell history) are all scratch. Changing `HOME` alone is not isolation.
  - Anything that can change real state or start a workload (mise, an editor, a multiplexer, a
    terminal, ssh) is a stand-in in such a test.
  - Never assume Ctrl-C cleared a command line: closing a completion menu and clearing the buffer
    are different operations. End a test session from the controlling process (close the terminal,
    kill the process), never by typing `clear`, `exit` or anything else into a buffer of unknown content.
  - Test drivers (the owner's rule, 2026-12-17, after a driver whose `$dump` and `$DUMP` were one
    PowerShell variable typed a captured screen into a scratch pwsh; evidence, "Stage 2.6b
    deployed"): never derive terminal input from captured console output, screen contents, the
    clipboard or another command's output. Prefer direct process invocation, explicit argument
    arrays, redirected input and controlled scripts. Where an automated console test is genuinely
    necessary: an independently established test-owned console, a verified process identity and
    explicitly authored literal input. Never automate interaction with a live owner-operated
    shell. No automated scratch session uses a system directory as its working directory, not
    even to resolve a path.
  - Before and after anything that could affect persistent state, capture enough to compare
    (tree status, the state directory, the registry, the files the command could create).
  - A stand-in that records how it was started must not depend on unsynchronised writes to a
    shared log: two can be started at the same moment (the two mise listings are). Each call is
    recorded by an atomic append (`O_APPEND`, as `wsfake` and the shell recorder do) or an exclusive
    open with retry (`New-ArgvRecorder`), and a test of two at once where it matters.
  - If something unintended runs: stop that testing at once, keep the evidence, report it, and get
    approval before any further state-changing repair.
  - Ordinary authorised deployment and narrow read-only host verification remain allowed.
- **Generating scripts and test content** (the owner's rule, 2026-12-16, after an unquoted heredoc
  that was writing a measurement script ran the backquoted `ws resume --json` in it against the
  real home, which very probably asked the real herdr-core and set off an NFS automount; phase 2
  evidence, "Incident: an unquoted heredoc ran `ws resume --json` against the real home"): the
  isolation boundary covers preparing and generating a test, not only
  running it.
  - Write source code, scripts, Markdown and other literal content with the file-editing tools.
    Where a shell must write it, the heredoc delimiter is quoted (`<<'EOF'`).
  - Pass a value a generated script needs as an explicit argument; never interpolate it into the
    executable content. No `eval`, `source` or command substitution to interpret generated content
    without need.
  - Generate and run inside the established isolated environment where practical, isolated before
    the outer shell reads anything that could execute: a test-generation environment must not be
    able to reach the production `ws`, `hc`, `zoxide`, `mise` or another workstation tool.
  - Before running a generated script, check the identity of each program it starts and the
    environment overrides it relies on. A syntax check (`bash -n`) proves nothing about what runs.
  - This holds for every delegated agent and reviewer.
- **Mutation and negative tests stay isolated** (the owner's rule, 2026-12-21, after a stage 2.7
  mutation that cleared a child's environment ran the host's real `python3` once, `-c pass`,
  harmlessly; evidence, "Stage 2.7"): a mutation never removes isolation (a child's `PATH` or
  environment, the world's directories) in a way that could start a real host program or
  interpreter. Show an absence with a recorded tripwire or by checking `PATH`, never by running
  without the world.
- **Searches stay in named local directories** (the owner's rule, 2026-12-23, after an `fd … /` for a
  crate's source set off a corporate NFS automount; phase 3 evidence, "Incident: a search from the
  root of the file system reached a network mount"): a search or any walk over files names a local
  directory that the task needs (a worktree, the scratch directory, a named tool's own directory).
  Never `/`, a whole home directory, `/mnt`, a network share, or a link into an unknown place.
  `--exclude` and `--one-file-system` are no substitute. A place that is not known, or access
  outside these bounds: stop and report. This holds for every delegated agent and reviewer.
- **A demonstration with the real mise runs in a sandbox** (the owner's rule, 2026-12-31, after one whose scratch
  world lay below the real home read the live config and ran `tasks/update`, so `git pull`, in the live checkout;
  phase 3 evidence, "A demonstration that reached the live checkout"). A scratch `HOME` and scratch mise directories
  are no isolation: mise reads every config above the working directory, and a task finds its checkout by its own path.
  - Prevention, not detection: the real home, the live checkout and the network are absent (bubblewrap), everything
    mounted is read-only but the one world, the repository is an independent clone (a linked worktree shares the live
    `.git`), and remotes are made-up local ones. Show with a decoy that an escape is refused before it changes anything.
  - Before each changing command, ask the real mise which configs, tasks and dotfiles it finds from there
    (`config ls`, `tasks ls`, `dot status`, all `--json`): each has to lie in the world.
  - A commit runs the hook with the live config, and `mise run` installs what a config pins and the store lacks: set
    `MISE_TASK_RUN_AUTO_INSTALL=false` for it.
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

`ws`: each shell's `ws` starts the active binary by its absolute path (`~/.local/bin/ws`,
`%LOCALAPPDATA%\workstation\bin\ws.exe`; `crates/ws`), which runs every command itself: from 0.1.19 it forwards nothing, and from 0.2.0 it has no forwarding or interpreter lookup at all (completion is the binary's from 0.1.12, `ws help` and `ws actions` from 0.1.13, the palette, `_preview`, `ws health` and the usage text from 0.1.14, `ws open` from 0.1.16, `ws runs` and `ws bench` from 0.1.17, `ws backup`, `ws services` and `ws debug` from 0.1.18, `ws resume` from 0.1.19). `scripts/ws/` holds `actions.toml`, the one catalogue (palette and `wsh`), and, until stage 2.8b, `ws.py`: the notice for a shell still running it (stage 2.8a; Python 3.6 stdlib, no command of its own, `wslib` gone): one stderr line, then the pointer with the same words. The kept Python suite (test harness only) is `tests/ws`.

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
  pins them). They run the `ws` program the checkout pins, found through `mise where` each time
  (installed first when absent), never through the pointer. `post-dotfiles` never fails a
  bootstrap. `pre-dotfiles` fails it on anything but success (design 5.4): a file that couldn't
  be backed up, the pinned binary missing, not installable, not startable or killed, and on
  Windows `pwsh` not starting (`|| exit /b 3`). `WS_NO_BACKUP=1` is the way past for one run;
  `WS_BACKED_UP=1` skips it: wsa and reconcile set it after backing up themselves (and stopping
  if they can't). Neither is a way past a baseline index that is interrupted or there and unreadable, a
  state directory that can't be looked at, a home that isn't known or isn't UTF-8 (0.3.1, `store::refuses`,
  asked before both), or copies of private files that an older `ws` left in a source (`reconcile::discloses`:
  so with `WS_BACKED_UP=1` the hook still asks mise what it manages, and only makes no backup). Where the check
  can't run, a variable means "without a backup" and no more: the copies are looked for by `reconcile::sources`.
- The four hook files are the forms the pinned `ws` knows, byte for byte: `tasks/dotfiles-
  snapshot`, `tasks/dotfiles-baseline`, `scripts/ws-dotfiles-snapshot.ps1`, `scripts/ws-dotfiles-
  baseline.ps1` are copies of `crates/ws/src/hooks/` (`check_ws_hooks`), and the two
  `-win` tasks' `run_windows` are fixed text. `ws check-repo` (CI's `pinned-binary-*` jobs)
  refuses a tree where any differs, a comment included. To change one: change the embedded form,
  release a `ws` that knows it, merge its pin, then copy it. The same goes for a new `[env]`
  variable, `[settings]` key or top-level table in a config (allow-lists in `checkrepo.rs`).
- `ws activate` is on `post-tools` on both OSes (`tasks/ws-activate`,
  `scripts/ws-activate.ps1`): started from mise's install of the pin, never from the pointer;
  it never fails a bootstrap and never retries around a refusal (endpoint protection included).
  Linux: the link `~/.local/bin/ws`. Windows: a copy at `%LOCALAPPDATA%\workstation\bin\ws.exe`.
  Every shell's `ws` starts it. Tests:
  `ws-install-check.{sh,ps1} hooks` (the real release, CI), `scripts/test-upgrade-matrix.sh` (lint).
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
  (`check_linger_clipboard`). herdr-core tries to enable lingering itself; pueued needs it too.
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
  `PreToolUse`). Keep our hook commands under those two paths. The enforced file adds no other
  hook event.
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
- PowerShell 7 (`powershell`, a mise pin in `config.toml`) runs everything but `bootstrap.ps1`'s start: Windows PowerShell 5.1 does the clone, mise and that pin (`Install-Pwsh`), then `Get-HandoverShell` runs the checkout's `bootstrap.ps1` on pwsh by its real path. The `.ps1` tasks and `update-windows` run `pwsh`; those scripts say `#Requires -Version 7.0`. `bootstrap.ps1` itself stays parseable by 5.1 (no ternary, `??` or `&&`). Still on `powershell.exe`, on purpose: BurntToast's install (a child with `PSModulePath` cleared; `notify.sh` starts 5.1 from WSL), the font logon task and Nushell's `adminpw`.
- `scripts/test-*.ps1` test Windows (CI `windows-http`, on pwsh; `test-curl` and `test-mise-env` on 5.1 too).
- `ssh-keygen -N`: `''` on PowerShell 7.3+, `'""'` on 5.1. Under 7.3+ the old form sets a two-character passphrase (measured on 7.7.0).
- Scripts never write WT's tracked `settings.json`: SSH launchers → a WT fragment;
  Warp's `workstation-*.toml` are runtime.
- Warp is primary; WT is compat (default terminal, Nushell).
- `TERM_PROGRAM != WarpTerminal` rc guards must never wrap a plugin `source` (`check_warp_guards`).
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
  the caller's, so `ws open` types an editor export and `--run` into a new shell (`plan::execute::hc_create`). `HC_TERMINAL_ID`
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

**ws (`crates/ws`, and `scripts/ws`: the catalogue and, until 2.8b, the notice)**
- Stage 2.8a (repository only, after 0.2.0 was deployed and accepted): `wslib` (`cli.py`'s routes and
  lists, `core.py`'s `PORTED` and hand-over) is deleted, with `scripts/lib/ws-ported.sh` and its
  test. `scripts/ws/ws.py` is the notice: one stderr line ("ws: this shell's ws is from before an
  update: open a new shell (or exec $SHELL) to get the current one"; Windows without the
  parenthesis), once per command (only at hand-off count 0), then this host's pointer
  (`~/.local/bin/ws`; `%LOCALAPPDATA%\workstation\bin\ws.exe`) with the same words: POSIX by
  `execve` (SIGPIPE/SIGXFZ/SIGXFSZ put back to default first, as subprocess does), Windows by
  `Popen` and a wait with Ctrl-C and Ctrl-Break held, its exit code passed on signed. Missing or
  unstartable pointer: 127 naming the update; a start with `WS_SELF` (an older binary forwarding,
  or a stale variable in an old shell): 127 naming the update and a new shell, no notice, nothing
  started; `WS_DISPATCH_DEPTH` >= 8: 70; it never passes `WS_SELF` or
  `WS_NATIVE` on. The 3.11 floor and its `baseline`/`apply` exceptions are gone (the hooks run the
  pinned binary, so nothing needs them). Stage 2.6c's deletions (`resume.py`, `backup.py`,
  `workflows.py`, `workspace.py`, `history.py`, `ui.py`) stand: no Python writes or reads the
  workspace registry, notes or run records; their references are frozen by digest and the binary
  is held to them.
- The dotfile commands (`edit`, `diff`, `status`, `record`, `update`, `baseline`, `apply`,
  `reconcile`) exist only in the binary (`crates/ws/src/dotfiles/`, `commands.rs`); the Python has
  no copy. `ws complete` and the read-only project discovery it needs (`complete.rs`,
  `workspace/discover.rs`) are native from 0.1.12 and the Python has no copy (deleted after 0.1.12 was
  deployed and accepted; `complete` is in `PORTED`; the Python's `workspace.discover`, kept for
  its `ws resume`, went at 2.6c). Its differential cases are now the Rust against the Python's recorded
  answers (`tests/phase2.rs` `RECORDED`; `WS_BLESS` leaves those snapshots alone). The catalogue
  (`palette/catalog.rs`: the action model, `actions.toml`, mise's tasks, `ws help`, `ws actions`) is
  native from 0.1.13; the Python's `help` and `actions` branches and `help_text` are deleted
  (`PORTED`); tables
  are read in the file's order (`toml`'s `preserve_order`), descriptions are folded by a port of
  Python's `textwrap` held to a record of it (`tests/fixtures/phase2/wrap.json`), and nothing there
  runs an action. The palette (`palette/picker.rs`), fzf's preview callback (`preview.rs`), running
  a pick (`dispatch.rs`), the docs viewer (`docs.rs`), `ws health` (`health.rs`) and the usage text are
  native from 0.1.14 (`cli.rs` `NATIVE` has `health`; `ROUTES` names the three that are not commands:
  `palette`, `_preview`, `usage`), and their Python (`palette.py`, `catalog.py`, the `health` branch,
  the usage text) is deleted (after 0.1.14 was deployed and accepted, 2026-12-10): `PORTED` has
  `health` and the three route names, and their 87 differential cases are `RECORDED` against the
  Python's 156 snapshots (`none_of_stage_2_3s_cases_or_records_has_been_dropped`). Until stage
  2.8a `cli.py` named each invocation's route and `core.PORTED` (held to `NATIVE` and `ROUTES` by
  `scripts/lib/ws-ported.sh`) decided who served it; the notice decides nothing by the words
  (`check_ws`: it names no `NATIVE`, `OWN` or `ROUTES` word; `tests/cli.rs`
  `the_python_left_has_no_list_of_commands`) and hands every invocation on whole
  (`tests/ws/test_shim.py`). Rolling back the binary needs the checkout rolled back with it: an
  older release forwards commands to Python that is gone (the notice refuses each with 127), and
  its gate does not see that. `dispatch::validate` is the only way to a `Plan`, and only a `Plan` is run: the catalogue
  model lists a faulty action, it never authorises one. A picker's rows are numbered and only a
  row is read back, as fzf's whole output (`ui::fzf_row`, which ends fzf's options with
  `--no-print-query --no-multi --no-print0`); a `change` is only ever `run`, `task`, `ws` or `insert`,
  and its question must have been written and flushed for a yes to count (`dispatch::ask`); previews are files named by row number in a scratch
  directory that is dropped before anything is run (`process::hand_over` replaces the process).
  Who asks before a `change` is one function (`dispatch::confirmation`). Releases 0.1.14 to 0.1.20
  held a tree's Python to what they forwarded (the gate's forwarding target, `core.PORTED` read from
  one line; before 0.1.14 only `SUBCOMMANDS`), and one that still forwards (0.1.18 and older) is
  refused by it, since 2.6c, for each of the four it forwards (0.1.18: `resume`; 0.1.17: all four).
  From 0.2.0 that contract is gone with the forwarding: a tree's Python is no finding of the gate
  (`a_tree_whose_python_is_broken_is_no_concern_of_this_binary`); every other contract is unchanged.
  The binary reads TOML 1.1; no Python reads
  `projects.toml` since 2.6c (the Python's `ws resume` read it with a 1.0 parser). What we ship for
  it (the `--prefs` template, the README example) is still held to TOML 1.0
  (`ShippedPreferencesAreToml10`), now as an independent check that the shipped examples are valid,
  portable TOML (the owner's decision on #251), never as a limit on a person's own file. From
  0.2.0 (stage 2.7) nothing in the binary can forward: `forward.rs`, `FORWARDED`, the interpreter
  lookup (`WS_PYTHON`, `mise which python3`) and the debug-only `WS_DEBUG_FORWARD` are gone, and
  `WS_FORWARD_SCRIPT` is only where the catalogue is (`palette::catalog::script`; to be renamed in a
  later release: 2.8a changes no release input, and the variable needs no file at that path).
  `tests/no_python.rs` runs every `NATIVE` command, `ROUTES` route, `OWN` command and the `_restic`
  guard's refusal with no `python`, `python3`, `py` or `wpy` on `PATH` and a stand-in mise whose
  `which py` fails: each as documented, mise never asked for an interpreter, nothing Python started.
  Its third test puts tripwires named `python`, `python3`, `py`, `wpy` first on `PATH` (and mise's
  `which` names them), with `WS_PYTHON` unset: a start fails the case even if its failure is
  ignored, and so does asking mise for one. Not covered: an absolute interpreter path, another
  name, a shell or a task, a start with the environment cleared (no `PATH`, no `WSFAKE_DIR`: a
  tripwire records only if `WSFAKE_DIR` reaches it; nothing in `crates/ws/src` clears it today), and
  on Windows the program's own, System32 and Windows directories, searched before `PATH`.
  `WS_SELF`, `WS_NATIVE` and `WS_DISPATCH_DEPTH` are legacy sanitisation, not a protocol
  (`core::process::LEGACY_HAND_OFF_ENV`; the notice still sets the count, refuses a start with
  `WS_SELF` and passes neither it nor `WS_NATIVE` on): the binary reads none, `main.rs` removes all three from
  its own environment before anything runs, and the per-site removals stay; inherited, they
  neither refuse a command nor reach any child (`no_python.rs`). Windows child supervision
  (`process::hand_over`, `waiting`, `Tie`) stays, tested with a native child
  (`tests/hand_over_windows.rs`: `ws status` and a stand-in mise).
  `backup`, `services` and `debug` are native from 0.1.18 (`crates/ws/src/workflows/`: the tool
  started through `core::delegate`, never in a kill-on-close job; a temporary directory a
  `core::owned::OwnedDir`, removed only after the tool has ended), held to the Python's records
  (`tools_reference.rs` `the_binary_does_as_the_records_say`); their Python went at stage 2.6c
  (its replay against the records and the parser record's regeneration with it). restic is started as `mise -C <home> exec restic -- <ws>
  _restic <the pinned restic> …`: `_restic` is internal (no usage, completion or catalogue;
  refused without `WS_RESTIC_INTENT`), runs only the restic `mise which --tool restic restic` named, and
  holds the environment mise resolved to the repository ws chose (by SHA-256, never the
  value). Never give it another program to run or turn it into a general launcher. `runs` and `bench` are native from 0.1.17 and their
  Python is gone (stage 2.5c: both in `PORTED`, no branch in `cli.py`; what `history.py` kept
  for the Python's `resume`, `records` and `running`, went with it at 2.6c, so nothing of the
  Python reads a run record or asks about a pid;
  the records of the Python's `runs`, `bench` and store are frozen behind a digest,
  `records_reference.rs` `the_records_are_the_ones_the_python_wrote`). From 0.1.19 `ws runs start` records
  its own identity as `"supervisor"`, right after `pid` (Linux `{"system", "boot", "start"}`:
  the boot id and field 22 of `/proc/self/stat` after the last `)`; Windows `{"system", "start"}`:
  the creation time), or `null` when it cannot be collected (said; never left out, never made
  up). A record that says `running` is read by `records::runs::state` alone (`live::classify`):
  `Running` only when that process is identified; a record from before identities at most
  `Unverified` (its process started no later than `started` plus 2 s), else `Unknown`; a
  malformed member, pid or `started`: `Unknown`, nothing asked; a zombie with no thread left,
  or a valid pid with no process: `Interrupted`. No recorded pid is ever signalled (no
  `kill(pid, 0)`): Linux reads `/proc`, Windows one non-inherited handle closed on every path.
  `runs list <words>` and `search` never match the member; bench records carry none. `open` is native, all of it, from 0.1.16
  (stage 2.4b; `crates/ws/src/workspace/`), and its Python is gone (stage 2.4c: `open` is in
  `PORTED`; `cli.py` has no parser or branch for it; what `workspace.py` kept for `resume`,
  `services` and `debug`, discovery, identity, `resolve`, the registry's reader and its one
  Python writer `remember`, went with them at 2.6c). `resume` is native from 0.1.19 (stage 2.6b;
  `crates/ws/src/workspace/resume/`), its Python gone at 2.6c. An explicit project is `ws open [--cd] [--tab] -- <word>`
  in the same process (`open::run_with`); a picked row is opened as the `Project` it was listed
  from, straight into `open::open_project` (gather, validate, carry out: `ws open`'s one path),
  never turned back into a word, path, session name or enclosing root. The picked directory is
  held (a non-inherited handle) from the list to the open, its identity checked again before
  the plan and again immediately before the first effect (`open_project`'s `still`), on Windows
  the local-drive boundary checked first, on the path resolved at listing; vanished, replaced,
  unidentifiable, unsearchable, a malformed, multiple or unoffered answer: refused before any
  effect. Notes and the registry: validated before either file changes; a damaged or
  incompatible registry or a name another directory holds refused; a linked note or notes
  directory refused, never followed or changed; a linked state directory (or ancestor, or a
  junction) followed, being the person's own (the owner's decision on #248): where it resolves is
  the boundary, one leading nowhere refused, the note and the registry both written in that
  resolved directory, and before each write the configured one asked again whether it still
  leads there, by identity from 0.1.20 (`notes::persist`; a change between that question and the
  write is not seen, as `notes.rs` documents); the note and the registry two separate writes
  under one lock, never one atomic write; a partial outcome said, no rollback. Its own
  output keeps the Python's text-mode line endings (`records::show::lines`); what `open` prints
  stays `open`'s. Held to the Python's records (`resume_reference.rs`
  `the_binary_does_as_the_records_say`; frozen by digest, each beginning with its case's lines;
  until 2.6c the Python side was replayed through 0.1.18's forwarding). The identity reference
  (`identity_reference.rs`) holds every byte of its records but the Python's reader sections,
  set aside since 2.6c (`without_the_python`). Never give `open` a Python
  fallback. Its parser is argparse's procedure for that one parser, held to the Python's answer
  for 20,477 command lines and its message for 12,834 (`tests/fixtures/phase2/open_args.json`,
  never rewritten: its digest is pinned; `open_messages.json`, written by `tests/support/open_messages.py`
  under the pinned Python only); the help and usage text are fixed (3.14 at 80 columns) and are
  answered before the pin guard. An open is decided whole before any of it is done:
  `plan::validate` (a function of `plan::Facts`, gathered read-only by `open::gather`) is the only
  way to a `Plan`, a `Plan`'s contents are private to `plan` and only its child `plan::execute`
  reads them, and the executor reaches the world through one trait (`Effects`), which is what the
  ordering tests record (`tests/open_plan.rs`). Create, attach and resurrect are different plan
  types; the attaching ones have no field for a command. Never read "unknown" as permission:
  `sessions::query` is `Known` or `Unknown`, and unknown refuses. The registry
  (`workspace/registry.rs`, `json.rs`) is read whole or never rewritten (no rename, no repair;
  only an absent one is created), written in the Python's bytes, never takes a name over, and
  looks again immediately before its rename (three tries, then it fails). From 0.1.20 (stage
  2.6d) it is written only under its lock (`workspace/lock.rs`): `File::try_lock` on the
  permanent, empty `workspaces.lock` in the established state directory, every 25 ms for at most
  10 s, fail closed (no bypass; a permanent error refused at once), held by `registry::write`'s
  guard across the whole read-modify-write (`ws open`'s `Host::record`; `--note`'s validation, note
  and registry) and never while a program is started, a person asked or a `cd` handed back; the
  state directory checked by identity (`owned::Identity`), not path strings; the lock file never
  written, truncated, replaced or removed, and never made by a read-only path. Only cooperating
  (0.1.20+) writers are excluded: 0.1.19 interoperates one after the other, not at the same
  moment; the debug-only seams `WS_DEBUG_REGISTRY_HOLD` and `WS_DEBUG_REGISTRY_LOCK_MS` are not in
  a release build. The frozen references compare without exactly an empty ordinary
  `state/workspaces.lock` (J11), `World::seen_of` stays unfiltered. herdr-core: a terminal is typed into and attached to only by its
  address, never by its name (`hc run --json` always; the address from that answer, read
  strictly by `execute::made_terminal`, or the one `hc ls` gave and the second look saw again;
  no fallback to the name), and a line is typed only where herdr-core's own `config.toml` sets
  `shell` to sh, bash, zsh, dash or ksh as an ordinary login or interactive shell
  (`sessions::posix_shell`; its rule, from its 0.1.22 docs; never `$SHELL`) and `hc run`'s
  `argv` says the same; an attach, a resurrection and "already in" need the registry's entry
  still there when it is written (`Entry::owned`), a creation does not; a live
  session with no registry entry for this directory is refused, not adopted (an entry is written
  by every open, `--cd` included: necessary evidence, never proof; `plan::not_ours`). The
  executor looks again (the directory, what is live) before the registry is written, and
  `hc run` gets `--json` when its answer's address will be needed. `layout::inject` reads lines,
  over `layout::structure` (strings and comments blanked): what that cannot follow is refused,
  never guessed. `workspace/unicode.rs` is generated (`tests/support/unicode_tables.py`). Windows: a path is
  opened only inside `identity::windows_boundary` (local drive, under 260 UTF-16 units, not asked
  for as `\\?\`). The Python's behaviour is on record (`tests/open_reference.rs`: 136 cases,
  `fixtures/phase2/open_reference/*.snap`, written by the Python while it had `open` and frozen
  since 2.4c: `the_records_are_the_ones_the_python_wrote` and
  `the_records_of_the_python_are_the_ones_that_were_accepted` hold every record to a digest, and
  nothing can regenerate them; `expectation()` says for each whether the Rust is held to the record or to a decision
  of the owner's that the record is marked against). An
  workspace command (`open`, `resume`) is started by a test only from a world closed off from the
  machine: `World::refuse_unless_isolated` (`tests/support/worlds.rs`, called by the one function
  that starts anything) checks the environment the program would really get (every `PATH`
  directory, the working directory, home, state, config, temp and `XDG_RUNTIME_DIR` inside the
  world; no session variable inherited) and panics before the start; never weaken it or mark a
  workspace test as exempt. The same holds for `backup`, `services` and `debug` (stage 2.6a): mise,
  restic, process-compose, rr, pueue and the editor are the world's or nothing (on Windows also the
  starting program's and the system's directories), and no `RESTIC_*`, `PC_*`, `RR_*`, `_RR_*` or
  `PUEUE_*` setting is inherited (`INHERITED_TOOL_SETTINGS`, removed from every world). `ws-bench.{sh,ps1}` refuse an `open`/`resume` case unless
  `--stand-ins`/`-StandIns` names where `hc`, `zellij`, `zoxide`, `mise` and `fzf` come from, and a
  `backup`/`services`/`debug` case unless mise, restic, process-compose and rr come from there, with
  scratch `WS_STATE_DIR` and `WS_CONFIG_DIR` and no such tool setting (`backup config` never). A
  resolved Windows path is put as Python's `realpath` puts it (`discover::plain_windows_path`);
  `\` below the home becomes `/` on Windows only (`discover::as_posix`). A change that can affect the
  executable (`crates/ws/src`, `build.rs`, the manifests, `Cargo.lock`, the toolchain and cargo
  config, `ws-release.yml`: `RELEASE_INPUTS`) needs a version bump, a release and its pin. A change
  only under `crates/ws/tests` needs none. A `#[cfg(test)]` module in `src` counts as `src`. What
  the program embeds lives in `src` (`src/hooks`); nothing in `src` or `build.rs` may reach outside
  it (`wsdev::boundary`, a safeguard, not a proof).
- `ws claude-settings [--compare | --keep-rules <state> | --drop-rules <state> | --adopt-rules <state>]`
  (0.3.0, stage 3.1a; `crates/ws/src/provision/`; hidden: in `OWN`, not in usage, completion or
  catalogue) merges our two layers into `~/.claude/settings.json`. **Nothing calls it before stage
  3.1b:** `claude-settings-merge.{sh,ps1}` above is what runs. Design:
  `docs/superpowers/specs/2026-12-22-ws-phase3-design.md`, section 6. Held by its tests:
  - Only `provision` knows the merge. Nothing it prints (message, note, panic) holds a rule or a
    value of the settings: numbers, files, names of lists and the state only. The rules that are
    asked about stand in the private `question.json`, which decides nothing.
  - No reading of an empty, damaged, shut or half-written file leads to a write; only the system's
    "there is no such file" is absence. The file that was seen is the one that is replaced
    (`Folder::replace`), after a private byte-for-byte copy.
  - A rule is ours only by the record of what `ws` put there, never because it reads like the
    repository's. A decision counts for the state it names and is a person's: no script, task or
    workflow may pass one (`check-repo`, contract `claude settings`, which also holds a tree that
    calls the command to both layers in shapes the merge takes).
  - Refused before anything is made: a home or `~/.claude` of another account's (Unix; asked again
    under the lock), a file system whose rules `ws` does not know, encrypted settings whose copies
    would not be. `--compare` makes nothing, not even the lock. `disableAllHooks` is told, never reset.
  - Statuses: 0; 1 not merged (or failed once the settings were replaced, which is said; also
    `--compare` where a merge would refuse, after it has given the state); 2 other words; 3 merged,
    but the guard hooks may not run (before 4);
    4 a decision waits or was not carried out. "Merged" never says that the guards are active.
  - Its `unsafe` is in `folder/unix.rs` and `folder/windows.rs` alone, each with its reason;
    `windows-sys` only there and in `core/owned.rs`.
- One catalogue: `actions.toml` feeds the palette and `wsh` (`ws help`) in all four shells; never
  put a cheatsheet back in an rc file (`check_ws`). ASCII only (PowerShell 5.1 consoles).
- Completion in every shell is `ws complete <the words up to the cursor>`; no shell keeps a list of
  commands. The words reach ws as a command would get them. PowerShell: a `-Native` completer (a
  completer for a command always gets word, AST, cursor: never the five-parameter form), which starts
  ws through `ProcessStartInfo`, not `&` (pwsh 7 turns a word beginning `~` into the home directory,
  5.1 drops an empty argument). Nushell: `@complete ws-complete` on `ws` (a completer on the parameter
  is never asked about a word beginning `-`). zsh: `(Q)` words, and targets added with `compadd -Q`.
  Tests go through each shell's own engine and record the argv ws received: `scripts/test-ws-completion.ps1`
  (5.1 and pwsh, CI `windows-http`; `New-ArgvRecorder` in `lib/test-helpers.ps1`),
  `test-config-nu.sh` (`nu --ide-complete`), `test_wrappers.py`. `scripts/test-ws-bench.ps1` holds
  `ws-bench.ps1` to timing the command line it compared.
- A measurement is held to the interactive-test rules too (2026-12-09: a timed Python palette on
  Windows was given the null device by hyperfine, took it for a terminal, as Python's `isatty()` does
  there, and opened its picker on the live home). `ws-bench.sh` and `ws-bench.ps1` never rely on
  terminal detection: every program they start, compared, counted or timed, gets `WS_NONINTERACTIVE=1`
  in its own environment, a closed input, its output on a pipe (`hyperfine --input null --output pipe`;
  a hyperfine without them is refused) and a deadline. A start past it ends the whole run there
  (exit 1, nothing started after it, whether or not its record could be written): that process tree
  (never a name) is written down with what it had written and stopped, and "stopped" is said only
  after looking: Linux stops the start's session and names what is left in it; Windows stops what it
  finds by parent only through a handle whose creation time is the found process's
  (`Stop-Found`), and names what it could not open, check or end. The starts that only ask a version
  or a path are no exception; a start has not finished while something it started holds its output
  or (Linux) is left in its session; interrupting `ws-bench.sh` stops what it has running
  (`test-ws-bench.{sh,ps1}`; `New-ArgvRecorder`'s `.probe` records what a start would have done).
  Not reached and not claimed: a descendant in a session of its own (Linux), one whose parent was an
  intermediate that has ended (Windows), one left by a program that closed its output (Windows). A picker-capable command is measured only in a
  scratch home, checkout, state, configuration, working and temporary directory with scratch mise
  directories, never on a live one.
- Workflow logic lives in ws, not in the four profiles: every shell's `wsa` is one line calling
  `ws apply` (`dotfiles/apply.rs`; `check_ws`). A profile keeps only what a child process can't do:
  change directory, fill the prompt, complete, bind keys. `ws apply` asks only when content
  would be lost (`model::at_risk`, the same rule the pre-apply backup uses); a check that
  can't run stops it (`WS_NO_BACKUP=1` is the way past). After a yes it re-runs the whole check (mise re-renders
  templates, so their variables count), backs up itself and stops on any change or failed
  backup. Backup sets are claimed by an exclusive `mkdir` (`-N` on a collision), never a
  check-then-create. In nu 0.113 a failing external ends the def, so config.nu's
  `ws` catches the program's failure, cleans up, then re-raises it (`$failed.raw`).
- A wrapper never looks `ws` up (no PATH, shim or `mise which`) and never falls back to the Python:
  with no pointer it prints one line naming the update and returns 127 (`check_ws`). `ws.py` run by
  itself (a shell opened before stage 9.1; `tests/ws/old_wrappers/` are those functions, never
  edited) is the notice (above) until 2.8b deletes it, with `old_wrappers/` and the notice's tests,
  no sooner than two weeks after every host has deployed 2.8a and only on the owner's approval.
  Nothing current names it in any spelling (`check_ws`: dotfiles, tasks, configs, the bootstrap
  scripts, everything under `scripts/` and `.claude/`, and the Markdown Claude Code runs or loads
  under `dotfiles/claude/` and `.claude/`, untracked files there too; not other docs,
  `.claude/memory/`, tests, ws-bench or the lint).
  A Python test that runs a command needs a binary (`WS_BIN`, `helpers.needs_binary`); the
  notice's tests also run against copies of the released 0.2.0 and 0.1.18 (`WS_RELEASED_0200`,
  `WS_RELEASED_0118`, each checked by SHA-256; `ws-ci.yml` fetches them): lint's run skips those,
  `ws-ci.yml` runs them all through `scripts/ws-suites.sh`, which fails on any skip
  (`scripts/test-ws-suites.sh`).
- The picker returns an action id; the argv comes from the catalogue or mise's task list. A `change`
  action prints its command and asks. Shell functions are inserted on the prompt, never run by ws.
- Reconcile never copies a rendered template over its `.tera` source, never `mise dot add`s a
  directory, never imports a file only the live directory has, and backs up before it overwrites.
  Without a baseline it says so instead of guessing. It never commits. A template's render is
  `mise dot diff` applied to the live file, each hunk read by its header's line counts (content
  can look like a `---` header); a patch that doesn't apply exactly is "can't render".
- The baseline store copies private files (`~/.ssh/config`): its directories 0700, its files
  0600 (`core::fs::private_dir`, `atomic_write(..., PRIVATE)`); `store::secure` tightens an old one.
- A Store keeps changes (and their blobs) in memory; only `save()` writes, holding `baseline.lock`
  (`File::try_lock`) while it re-reads, merges, writes and cleans up, never across a prompt. An index
  ws can't use is never overwritten unseen: damaged is kept as `baseline.json.damaged-*` at the
  next save (blob cleanup pauses while one exists), another version or home is read-only.
- A replacement that failed (0.3.1, `core::fs::replace`, all three `atomic_write*`): the temporary
  file goes only if the old one is *known* to have survived (same identity and same bytes, opened
  without following a link); otherwise it is kept and the error names it. It is made exclusively as
  `.<name>.ws-tmp-<pid>-<16 hex>`, and only what the call itself made is removed, by identity. The
  registry or the baseline index missing with such a file beside it (0.2.0's `.ws-tmp-<pid>` too)
  is *interrupted*, never "none yet": writers refuse under their lock, lists warn and end with 0,
  `ws resume --json` ends with 1 and completion neither says nor waits. A reader that finds no registry (or
  an interrupted one) where `workspaces.lock` is looks again under that lock (`registry::look`): "none yet" is
  said only of what is seen while no writer is at it, never after a wait of some length. Without that lock file
  nothing is waited for and none is made. A directory that can't be listed is no "there are none" (`fs::entries`), and a
  registry or index that goes after it was read is not begun anew: what was read is kept as a candidate.
  `ws` never chooses, restores or removes a candidate; it reads each with a limit and names the command,
  `ws baseline put-back <digest>` (`fs::put_back`; the registry and the index, each under its lock): a
  copy of exactly those bytes, never over anything, read again afterwards; the candidate stays. The tests
  run that command as printed, in a closed world: change its text only with them.
- What gets the name is the file that was made, not what has its name by then: Windows renames it by its
  own handle, which lets nobody else write to it; Linux links it through `/proc/self/fd` where nothing is
  there, and over something it renames by name and then asks the system which file that was (a swap in
  between is reported, not prevented). A retry (Windows, 1 s) only over nothing or over the same file.
- Reconcile writes a source by way of the checkout's root and a deployed file beside itself, and keeps what
  could not be put in place in `<state>/dotfiles/kept` (0700): never leave a copy in a directory that mise
  copies whole; where the root is on another file system the write fails, never a fallback beside the file. A
  file saved while it was written stays (`fs::atomic_write_by`, `remove_seen`): compared whole, however large,
  right before the change, and "can't be compared" is never "unchanged". A person's work on a
  conflict lies in `kept/resolve-*` until it is written (a template's stays after that, too): from before the
  editor is opened only `reconcile::settle` removes it, so a panic doesn't either.
- A project named by a word is looked up only with a registry that could be read (`registry::opened`):
  without its entries an exact name can match another project in part.
- While the baseline index is interrupted nothing changes a managed dotfile, its source, the index or
  a blob: `store::refuses` has to be asked first *and* right before each change (a session can be older
  than the interruption). A new command, key, option or palette action that writes one asks it too. Blob cleanup
  also stops while any candidate index lies beside a good one: another choice may need the blobs.
- No copy of a dotfile goes into a state directory that lies in the checkout or a managed directory (0.3.1,
  `reconcile::exposed`: links followed, those of its `backups` and `blobs` too, case ignored, what can't be told
  counts as inside): asked again right before each copy and each save of the baseline, after whatever takes time
  (`reconcile::placed`, the apply's `check`). A new command that writes one asks it.
  Not asked by `put-back`, `.seen` and the locks (no contents in them), the registry, notes and run records.
  Copies that an older `ws` left in a source are known by name only (`reconcile::discloses`: a set's directory, a
  name that is the content's SHA-256, `.<sha>.ws-tmp-*`); `ws apply` and the hook then stop before they show, ask
  or copy anything, and `reconcile::carry_out` (each item that deploys) and `ws edit --apply` refuse. Where the check
  can't run, `reconcile::sources` names what to look at: the sources that mise gives or, where it gives none for an
  entry or a word, the whole checkout (but for its `.git/lfs`, whose files have their digest for a name, too). Known limit: a
  source outside the checkout that mise doesn't name; and mise's own `mise dot edit --apply` runs no hook. Anything new
  that deploys asks it, and passes mise no option that changes what is deployed from where (`apply::refused_argument`:
  `-C`, `-E`, `-P`, `-s` and their long names). Never moved or deleted by `ws`; a copy's path may be named, its contents
  never. An entry with the mode `symlink`, `symlink-each` or `track` isn't covered; `track` isn't to be used here before that is decided
  (mise puts the file into its own history at a mere `dot status`).
- Clean-up never goes by way of a link (0.3.1): `backup::prune` and `Store::clean_blobs` remove nothing where the
  store, `backups` or `blobs` is one (a junction too), nor what isn't named as theirs. The state directory itself
  may be a link (the owner's decision on #248).
- `mise -C <home>` makes text of the path: with a home that isn't UTF-8 mise works with the directory of the
  converted name, whose checkout would say which restic runs and with what. What changes dotfiles asks
  `store::refuses` first, and `process::mise_argv`, which every start of mise with the home goes through, refuses such a
  home. Write no `-C` of your own beside it. Not through it, older: the palette's list of tasks. `ws services`, and
  `ws open`'s list of a project's tasks, start mise in the project and give it no home.
- "No local edit would be overwritten" is said of files. An edit between a block entry's marks isn't looked for:
  where such an entry differs, the message says that (`Model::checked`). Full protection is a later release's.
- mise calling a template applied says nothing of the bytes that are read after it. What records or judges a
  deployed file takes `model::look`, not `load`: it asks mise again where such a file isn't what is on record. The
  checkout is checked in the answer that is judged (`Model::root`); one that names none keeps the earlier one's.
- WSL 2 finds no renamed file on a disk of Windows as long as anything holds it (measured on hosted WSL, kernel 6.18):
  `fs::replace` holds the new file while it is looked at, so that its number isn't given to another, and lets go of it
  on Unix where nothing has the name. Another process can still hold it then: so after a rename that the system called
  done, and only while nothing at all has the name, it looks again every 10 ms for at most a second (evidence, k1).
  Never write again there, never wait after a rename that failed or for what is there. No test on Linux or in WSL 1
  shows it; the unit tests play it. What was written is written once more, beside it, *before* it waits, and where that
  can't be done it doesn't wait (m4): never a wait without a whole copy. The copy goes once the file itself was read at
  its place; where another file has the name, or nothing can be read, it stays and is named. Once the rename is done the
  file's first name is forgotten: what is found there could be the hidden file itself. Where no copy can be made, an empty
  `.<name>.ws-tmp-0`, a name that no file had, says so to the next `ws` (registry and index only). Between the rename and
  that copy lie some milliseconds without one. Whatever takes time (`in_full`) comes before `still()`: only a look at
  the new file and the rename lie between.
- `fs::replace` says "done" also where another file has the name by then, or where it can't be read: the rename had
  succeeded. Only `put_back` has read the chosen bytes at their place. Don't take the first for the second.
- An action of reconcile holds `reconcile.lock` (`Store::lock_changes`) from its check to its save, mise's own
  apply included, and takes `baseline.lock` only inside it. `ws apply`, `ws edit`, the hooks and `apply_edit` (a
  `line` or `block` entry) don't take it (on
  Linux `ws apply` becomes mise, so nothing of ws is left to hold it). That is why what a person made of a
  *template's* conflict stays in `kept` even once it is written: the live file is its only other place.
- `WS_DEBUG_REPLACE=<refused|gone|killed|late>:<name or path end>` makes one replacement fail, in debug
  builds only, like every `WS_DEBUG_*`: a release build holds none of these names.
- A reconcile Plan carries the fingerprints (`core::fs::fingerprint`: sha256 + st_mode, or missing) of
  every file its Item read (live, source; a template's `.tera`, not its variables); `execute`
  refuses if any changed, and backs up the bytes it checked. (`ws apply`'s recheck, above, goes
  through mise's render, so there a template's variables count too.)
- Baselines, backups and the workspace registry are host state (`state_dir()` in `core/paths.rs`;
  `wslib/core.py` had the same rule until 2.6c, when its last users went); per-host
  preferences are `~/.config/workstation/projects.toml`. Startup commands come only from there or
  `--run`, never from a project.
- `ws.py` (the notice) is Python 3.6 syntax with no f-string, imports only `os`, `pathlib`,
  `signal`, `subprocess` and `sys`, loads nothing by name, names no command or route of the binary,
  and is the only Python under `scripts/ws` (`check_ws`), so whatever `python3` an old function
  finds (EL8's 3.6) runs it. `ws-ci.yml`'s `notice-on-python-3-6` runs `tests/ws/notice-smoke.sh`
  on EL8's platform-python in an almalinux:8 container, against the release this checkout pins
  (a ws refuses a checkout that pins a newer one, so never a version written there):
  `scripts/ws-pinned-release.py` reads `config.toml` and `mise.lock` as untrusted data, and gives
  the program only for the locked SHA-256 and an attestation of `ws-release.yml` on `main` from
  the tag's commit. No fallback in it, and it starts nothing (`scripts/test-ws-pinned-release.sh`,
  lint; `the_notice_job_follows_the_pin`, `wsdev`).
- Tests: `scripts/test-ws.sh` runs the Python suite `tests/ws` (lint runs it: fixtures in scratch
  homes, real mise and fzf when present; `test_shim.py` is the notice's, its Windows wait
  included); `scripts/test-config-nu.sh` covers Nushell's `ws`. `helpers.Scratch` closes every test
  off from the machine (the owner's isolation rule): a scratch working directory, PATH of the
  test's own programs, a failing stand-in for each tool in `helpers.TOOLS`, and the system's
  directories; no tool, pager, shell-startup, Python-path or session setting (`UNSET`,
  `UNSET_PREFIXES`: `LESSOPEN` and the rest of less's, `PAGER`, `BAT_*`, `BASH_ENV`, `PYTHONPATH`…);
  each step's undoing registered with `addCleanup` as it is made; `Scratch.real` links one machine
  tool in on purpose (pwsh, mise, fzf), never a mise shim. `test_shim.py`
  `test_scratch_sets_up_a_world_closed_off_from_the_machine` and
  `test_a_setup_that_fails_leaves_nothing_to_the_tests_after_it` unit-test `Scratch`; a test that
  builds a child's environment itself is read by hand.

## File care

- **LF + git mode 100755:**
  - `scripts/*.sh`, `scripts/lib/*.sh`, every `tasks/*` file (mise silently skips a non-executable
    task), `.claude/hooks/*.sh`
  - executable dotfiles: `dotfiles/claude/hooks/*.sh`, `dotfiles/claude/notify.sh`,
    `dotfiles/local/bin/{batpipe,winterop,zcc,zc++,hcs,kiri-docker,hx-build}`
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
    (`--check` writes nothing). It refuses (exit 1, nothing written) a target without exactly one pair of
    marker lines, an input it can't read, and one without what this repository always has: `[tools]` in
    both configs, `node` in `config.toml`'s, a `[vars]` key ending in `_version` (each is listed by
    itself), a `dnf:` package, a language server in `environments/lsp/package.json`. Removing such a
    category on purpose changes its line in the script. No counts, no comparison with an earlier list.
    It moves to `wsdev` in phase 6; `scripts/test-gen-tool-memory.sh` (lint) is its contract.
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
- `sync-tool-memory.sh` regenerates the TOOLS block after a `config*.toml` edit (silent when the generator
  refuses; lint reports it).
- `session-context.sh` (SessionStart) reports drift, host, miserc tokens, `sudo=no`, exported `MISE_ENV`, WSL interop, tools.
- `session-end-notify.sh` (SessionEnd) notifies when the repo or dotfiles are dirty.

Global hooks (`dotfiles/claude/hooks/` → `~/.claude/hooks/`, via `settings.enforced.json`):
- `secret-guard.sh` denies reading or editing private keys, `*.pem`, `*.key`.
- `dangerous-command-guard.sh` denies fork bombs, raw-device writes, `mkfs`. It asks before
  `rm -rf` of `/` or `~`, `curl | bash`, force-push.
- Both match command *text*, so a commit message naming a pattern is screened.
- `dotfiles/claude/notify.sh` doubles quotes for PowerShell, so a title or message can't inject.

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
