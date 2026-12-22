# ws in Rust, phase 3: provisioning helpers

**Status: proposed.** Nothing here is approved or started. The staged plan is
`../plans/2026-12-22-ws-phase3-provisioning.md`.

Phase 3 covers three things: the dependency environments (`scripts/tool-env.py`), the Claude settings
merge (two wrappers and a jq filter) and the generated tool list in `dotfiles/claude/CLAUDE.md`
(`scripts/gen-tool-memory.sh`). It follows the approved design (`2026-12-04-ws-rust-design.md`, "the
design" below: sections 5, 7, 8.2, 9, 13 and 14) and the lessons of the phase 2 assessment
(`2026-12-22-ws-phase2-assessment.md`, pull request #265). Where it departs from the design it says so:
4.3 and 7.3.

"Measured" and "probed" mean done for this document on 2026-12-22, with the tree at `3168d06f`, in
scratch directories or read-only on the hosts. Everything else about present behaviour was read in the
code. Predictions are called predictions.

## 1. Summary

- **Two components move into `ws`** as hidden commands that tasks run: `ws tool-env` and
  `ws claude-settings`. The names people use (`mise run tool-env`, `mise run python-env`) stay.
- **The third, the tool-list generator, is repaired now and moves in phase 6,** to the maintenance program
  that runs the lint. This is a change to the phase table and the owner's to decide (7.3).
- **The main gain is correctness, not speed.** The settings merge can drop the security hooks and still
  report success, on Windows it deletes `settings.json` before replacing it, and the tool-list generator can
  delete the rest of a file. Section 3 has the list.
- **Tasks name the pinned binary directly**, with a template mise already has. No wrapper script and no
  lookup on `PATH`. This matters on Windows, where a task's `PATH` finds an older `ws` and the wrong
  Python first (measured, 4.3).
- **Two hand-kept lists leave the program.** Which launchers exist and what is imported as a check come from
  the lock file and the manifest, so a new Python library needs no release.
- **No new dependency.** `serde_json`, `toml` and `sha2` are already in the crate.
- **Five stages, two releases.** Test groundwork, one stage for each component, and the closing
  assessment. A component that moves goes in steps: program and pin, then the callers, then the deletion,
  with `main` working after every merge.
- **Thirteen decisions** need the owner's word before the stage they affect (section 12).

## 2. Scope

| In | Out |
|---|---|
| `scripts/tool-env.py`, its two Linux tasks and its Windows task | What mise does: installing Python, uv, node |
| `scripts/lib/claude-settings-merge.{jq,sh}`, `scripts/claude-settings-merge.ps1` | `settings.local.json` seeding, trail's install record, plugins: the rest of `tasks/claude` (phase 4) |
| `scripts/gen-tool-memory.sh`: its faults | The other Python in the lint and the bumper (phases 6 and 7) |
| The callers of all three | `mise-install.sh`'s disk check, `bootstrap.ps1`'s disk check (phase 4); `tasks/health` beyond the one row that calls `tool-env.py` (phase 5) |

After phase 3 no first-party Python runs to provision a host. mise's Python stays in the tool list: the
`wpy` environment is a Python for the person's scripts, and four tools are installed from PyPI.

## 3. What is wrong today

Found by reading and by probing the current scripts with odd inputs. These are reasons to write the
Rust with care, and none of them is fixed by a literal translation.

| # | Component | What happens | How known |
|---|---|---|---|
| 1 | Settings | A live `settings.json` holding two JSON documents (a damaged file) is "merged": exit 0, and the enforced layer is **silently left out**. The guard hooks are missing and the message says success. The two inputs shift by one in `jq -s` | Probed |
| 2 | Settings, Windows | `Move-Item -Force` over an existing file deletes it and then moves (PowerShell 7.7.0's `MoveFileInfoItem`, after the plain move fails). For a moment there is no `settings.json`, and if the second move fails the file is gone | Read in PowerShell's source |
| 3 | Settings | An empty `settings.json` is never healed: every run says the merge failed, and the guards are never installed | Probed |
| 4 | Settings, Linux | A symbolic link at `~/.claude/settings.json` is replaced by a file. The person's real file is no longer used | Probed |
| 5 | Settings, Linux | The file is rewritten on every update even when nothing changed | Probed |
| 6 | Settings | A change Claude Code writes between the read and the rename is lost | Read; the window is the whole merge (0.02 to 0.9 s, measured) |
| 7 | Settings | The person's own entries in `permissions.allow` are removed at each merge, because the enforced list replaces the array | Probed; this one is by design today (decision 7) |
| 8 | Environments | Two syncs at once: the second fails at once, says "Sync failed … Some launchers may already have been updated", which is untrue when it was the first lock that was refused, and fails the whole post-tools hook | Read |
| 9 | Environments, Windows | The task runs a bare `python`. On the Windows host that is a system Python 3.15, not mise's 3.14.8; on another it can be the Store's alias, which stops the update | Measured; the alias in phase 2's evidence (0.1.15) |
| 10 | Environments | `--clean` deletes a generation in any order. If it is stopped half-way the `.complete` marker can outlive the files, and a later sync with the same key may reuse the damaged directory if its check happens to pass | Read |
| 11 | Tool list | A `TOOLS:START` marker without its `TOOLS:END` deletes everything to the end of the file, exit 0 | Probed |
| 12 | Tool list | The file is left with mode 0600; a CR LF file gets an LF block; missing markers are a silent success | Probed |
| 13 | Settings | The merge can fail to run at all. On Linux it is step 3 of `tasks/claude`, after a download that can stop the script. On Windows it is one of nine tasks in one hook, and mise ends the others when one fails | Read, in `tasks/claude` and in mise 2026.12.0's `run.rs` |

## 4. Shared design

### 4.1 Where the code goes

One new module directory in the `ws` crate, as the design names it (5.1):

```
crates/ws/src/provision/
  mod.rs
  environments.rs   inputs, key, build, check, publish, clean, status
  launchers.rs      the launcher files' text, for both systems
  settings.rs       the three-layer merge and its write
```

They use what phases 1 and 2 left in `core`: `fs` (atomic write, fingerprint, Windows rename retry),
`process` and `delegate` (starting a program, holding an interrupt while it runs), `paths`, and std's
`File::try_lock`. `serde_json` (order and numbers kept), `toml` (order kept) and `sha2` are already in the
crate. The one regular expression is short enough to write as a function, so `regex` is not added.

`environments` splits the *decisions* (which key, build or reuse, what to delete) from the *effects*
(starting uv or npm, writing, deleting), so that the decisions are tested without processes. It does not
copy `open`'s plan-and-executor types: there is no person to ask and no choice to validate here.

### 4.2 The commands

| Command | Does | Exit status |
|---|---|---|
| `ws tool-env [all\|python\|lsp] [--rebuild] [--clean]` | Sync, and on request clean up | 0; 1 when a sync or a deletion failed; 2 for misuse; 130 after Ctrl-C |
| `ws tool-env status` | One line for health | 0 fine, 1 something not published, 2 something to reclaim (as today) |
| `ws claude-settings` | Merge the three layers | 0 merged or nothing to do; 1 left as it was, with the reason |

The words of `ws tool-env` are the Python's, on purpose: tasks, tests and the documentation carry over.
Both are hidden like `check-repo` and `activate`: not in the usage text, completion or palette. They join
`cli::OWN`, and an ordinary word such as `env` stays a palette search. Both refuse to run from a binary
older than the checkout's pin (`guarded`), like every command that processes the checkout.

The old scripts work on the tree they lie in. `ws` works on the checkout it serves: `WS_REPO`, else
`~/.config/mise`. CI jobs and anyone working in a worktree must set `WS_REPO`.

### 4.3 How a task finds `ws`

A task's text names the binary through mise's own `tools` variable:

```toml
[tasks.tool-env]
run = '"{{ tools["github:ArrushC/workstation"].path }}/ws" tool-env all'
```

On Windows the same with `run_windows` and `\ws.exe`. mise appends what follows the task's name, so
`mise run tool-env --clean` ends in `tool-env all --clean`, as the Windows task works today, and `ws` itself
refuses a word it does not know.

Tested with the pinned mise 2026.12.0 on both systems, in scratch homes: the pinned binary runs whatever
`PATH` holds; exit statuses come back; `|| exit /b 0` works; a Windows home with a space and a non-ASCII
letter works. On Linux also: appended words, listing and validating tasks, `--skip-tools`, several tasks at
once, and a tool that is not installed, which is an error naming the field. (`--skip-tools` with the template
on Windows is tested in stage 3.1b, before anything there uses it.)

**This changes the design's 5.3,** which has every hook and task ask `mise where` and install the one tool
first when it is absent. That stays right for the dotfile hooks and the activation, which run when the pin
may not be there. The tasks here run after the tools phase, or by hand on a provisioned host.

One limit: when the tool is missing, mise reports the error before it starts a shell, so `|| exit /b 0`
does not catch it. After a tools phase that succeeded this cannot happen.

Why not the alternatives:

| Alternative | Why not |
|---|---|
| A bare `ws` in the task | On both Linux hosts a task's `PATH` has the pinned release first. On Windows it has the pointer's copy (`%LOCALAPPDATA%\workstation\bin`) first, and `ws-activate` replaces that copy in the same parallel hook. Measured on all three |
| A wrapper script per task (`mise where`, then start it) | It is what the four hook files do, and they must: they run before the tools phase, when the pin may not be installed. After the tools phase it would be one more file, one more mise start (a `mise which` took 73 to 127 ms) and, on Windows, a PowerShell start |

The released 0.2.0 gate already reads this form: in a scratch tree it accepted a known command written
this way and refused `ws env`, naming the task. So the two-step rule enforces itself: no task, hook or action
can call these commands before a pinned release has them.

`tasks/claude` stays a script (it has other work) and uses the `mise where` form its neighbours use.

### 4.4 The gate's new contracts

`ws check-repo` gains a contract for each thing the binary reads, checked only when the tree calls the
command that reads it (so the gate accepts a tree that does not call it yet):

- **`ws tool-env`:** its words are ones the binary knows; the four manifest and lock files exist and
  parse; `[tool.workstation]` in `pyproject.toml` has `launchers` and `check`, lists of plain names; every
  direct dependency in `package-lock.json` (format 3) has its entry; no two define the same command, and none
  defines a reserved one (5.2).
- **`ws claude-settings`:** both layers are JSON objects, and each enforced hook event is a list of
  objects.

### 4.5 No circular dependency

| Moment | Order | Why it holds |
|---|---|---|
| A new host | mise, then dotfiles (their hook installs the pinned `ws` first), then every tool, then `post-tools` | Python, uv, node and `ws` are all installed when `ws tool-env` runs |
| An update | pull, re-run the pulled task, `mise bootstrap` as above | The old tree's code never calls a new command, and the new tree's hooks run the new pin |
| An update across several phases | the same | `tasks/update` and `update.ps1` do not change in phase 3 |
| `bootstrap.ps1 -SkipToolInstall` or `-MaintenanceOnly` with no pinned `ws` | the settings merge is skipped with a warning | Today it needs `jq`; then it needs mise, its `miserc.toml` and the pinned `ws` |
| `ws` itself | installed by mise from its release | It needs none of Python, uv, node or jq |
| The pin's pull request | as today: `ws-pin.sh` writes the pin and the lock, then the script writes the tool list | It needs no `ws` (7.3) |

`ws tool-env` never installs a runtime: it asks mise where the pinned ones are and fails with the task to
run if one is missing.

## 5. Dependency environments

### 5.1 Present behaviour that stays

- Two environments: `python` (uv) and `lsp` (npm), each under its own root
  (`${XDG_DATA_HOME:-~/.local/share}/workstation-{python,lsp}`;
  `%LOCALAPPDATA%\workstation\{python-env,workstation-lsp}`), with one directory for each *generation*,
  named by a key, or by the key and a random suffix.
- A generation is built in a new directory at its final path and never changed or moved afterwards (a
  virtual environment holds its own absolute path). `.complete` is its last file.
- Launchers name one generation by absolute path: `wpy`, `textual` and `typer` in `~/.local/bin`
  (`%LOCALAPPDATA%\workstation\bin`), and the language servers beside mise's node. They are written only
  after the generation passes its check, each atomically, only when its text changed or its execute bit is
  gone. `current.json` (`{"key", "generation"}`) is written last. Then `mise reshim`, for the language servers.
- The set of launchers is not atomic. A failure part-way leaves earlier ones on the new, checked
  generation; a rerun finishes.
- A damaged or unmarked generation is left alone and a new one is built beside it.
- Old generations stay until `--clean`, which keeps the published one, deletes the others, and runs
  `mise prune --yes` only for `all` and only when every deletion succeeded.
- `uv sync --locked --no-dev --python <runtime> --project <generation>` with
  `UV_PROJECT_ENVIRONMENT` and `UV_PYTHON_DOWNLOADS=never`; `node npm-cli.js ci --ignore-scripts
  --no-audit --no-fund`. The rest of the environment is the caller's, because proxies, certificates
  and package indexes are set there.
- The check runs on every sync, also when nothing changed: it is what repairs a damaged environment.
- Only the Linux launchers are `sh` scripts (0755); on Windows they are `.cmd` files with CR LF and `%`
  doubled.

**Why the launchers do not go through a `current` link**, which would make publication one atomic step:
Python takes its library path from the path it was started by, so a program already running would load
its later imports from the new generation. Absolute paths keep a running program on the generation it
started with.

### 5.2 What changes, and why

| Change | Reason |
|---|---|
| **The key has an explicit recipe number** instead of the hash of `tool-env.py`: SHA-256 over the number, the environment's name, the runtime's path and each input file's name, length and bytes; the first 20 hex digits, as now | Today a comment in the script forces every host to rebuild. The price is a guarantee: today any change to the script gives a new key, and a number must be raised by hand. So one test pins, for the present number, the exact commands, variables and files of a build, and says "raise RECIPE" when they differ. Another holds the key of fixed inputs |
| **The launcher table goes.** The language servers' commands are read from `bin` in `package-lock.json` for each direct dependency | Compared today: the result is exactly the 10 entries of the table. A bump that moves an entry point is then followed by itself. A bump that adds or drops a *command* is not to pass unseen, because it goes on `PATH`: a test lists the ten names, and a name that belongs to another program (`node`, `npm`, `npx`, `corepack`; `ws`, `mise`, `hc` and the like) is refused by `ws` and by the gate |
| **The Python lists go to the manifest**: `[tool.workstation]` in `pyproject.toml`, with `launchers = ["textual", "typer"]` and `check = [the nine import names]` | Adding a library must not need a release of `ws`. uv accepts the table and the lock stays valid (tried) |
| **A second sync waits** for the first, saying so once, for at most 120 s in the whole command; then exit 1 with what was not done | Problem 8. The waiting run then finds the work done |
| **A failure says what is true**: nothing changed, or which launchers were written | Problem 8 |
| **Python is asked with `-I`** in the check | A `PYTHONPATH` of the person's could otherwise make a broken environment pass, or a good one fail |
| **The three runtime questions are asked together** | One mise start's time instead of three |
| **`--clean` removes `.complete` first** | Problem 10 |
| **Ctrl-C** ends the build, removes the unfinished directory and exits 130 | As the Python's own handling does; a Rust program must do it on purpose |
| **`python-env` exists on Windows too** | One task text for both systems. Today the README gives a raw `python …tool-env.py` command there |

### 5.3 Locking, invalidation, reproducibility

**Lock.** `<root>/.install.lock`, the same file as today, held from before `current.json` is read until after
it is written. It is taken as the baseline store takes its own (`dotfiles/store.rs`): `File::try_lock`, tried
again until the deadline. An old Python sync and a new one exclude each other: on Linux both use `flock`;
on Windows std's lock covers the byte `msvcrt.locking` takes, which stage 3 of phase 1 measured on the
baseline's lock (`2026-12-04-ws-phase1-evidence.md`). One difference is left to test: the old script writes a
byte to the file before it locks, which against a holder fails instead of waiting. The lock file is never
written, truncated or deleted by `ws`, and the system lets go of it when a process ends in any way.

`status` takes no lock: `current.json` is replaced atomically, so it reads the old or the new state.

**Two environments, two locks**, as today, so `python-env` and a language-server build do not wait for each
other.

**When a generation is reused.** The key covers what decides the result: recipe, environment, runtime path
(which contains the version, and for the servers also decides npm, which comes with node), manifest and lock.
It does not cover uv's version, the person's environment variables, or the platform (roots are per host).
This is as today, and `--rebuild` is the answer when one of those matters.

**Reproducible** means: the same locked versions with the same hashes on every host of one platform. It does
not mean byte-identical directories (compiled files and absolute paths differ).

**A run at the same time as mise.** A `mise prune` typed by hand can remove a runtime an *old* generation
needs; that is documented today and unchanged. The server launchers lie in the node installation, so a
forced reinstall of node removes them, and after a node bump the new node has none until a sync has
succeeded. Decision 13 is about that.

### 5.4 Interrupted at any point

| Stopped | What is left | Next sync |
|---|---|---|
| Before or during a build, by Ctrl-C | Nothing; the unfinished directory is removed | Builds |
| The same, by SIGTERM, SIGKILL or power. SIGTERM is ordinary here: mise sends it to a hook's other tasks when one fails | An unmarked directory that nothing uses. An orphaned uv or npm may go on writing into it | Builds beside it. `--clean` removes it |
| After `.complete`, before all launchers | Old and new launchers, each whole, each on a checked generation | A generation with the plain key's name is reused and the rest is written. One made by `--rebuild` or a repair has a suffix that only the record could name, so the sync goes by the record: back to the old generation, or, if that is the damaged one, one more build |
| After the launchers, before `current.json` | `status` compares every launcher with the record (today only one of each environment) and says 1 | The same |
| In `--clean` | Some old generations; none that looks complete and is not | `--clean` again |
| In `mise prune` | mise's own state | `--clean` again |
| In a settings merge, by a kill | The settings file whole, and perhaps a private temporary copy beside it (`.settings.json.ws-tmp-<pid>`, 0600). Nothing removes it, as nothing removes today's | Merges |

The row about suffixed names is today's behaviour. It costs a build at most: a launcher is only ever changed to a
generation that has passed its check, and one not yet changed runs what it ran before the sync, which in a repair is the
damaged generation. The README promises more ("it reuses the checked generation") and is corrected with the switch.
SIGTERM is not handled specially: what it leaves is inert, and handling it would mean ending uv or npm from `ws`.

Not covered: after a power cut, files of a large generation may not have reached the disk although
`.complete` did. The check on every sync finds most such damage, not all.

### 5.5 The three platforms

| | WSL (EL9) and RHEL 8 | Windows |
|---|---|---|
| Binary | the static musl build, so EL8's glibc 2.28 does not matter | the MSVC build |
| Lock | `flock`, on local ext4 and xfs (checked) | `LockFileEx` |
| Launchers | `sh`, 0755 | `.cmd`; `ws` writes UTF-8, which `cmd` reads in the console's code page, so a non-ASCII profile path would break, as it does today. The hosts' paths are ASCII |
| Rename | atomic | atomic; retried for at most 1 s when a scanner holds the file (errors 5 and 32), as today |
| Deleting a generation in use | succeeds; a running language server may then miss files it has not loaded yet. `--clean` is only ever asked for | fails, is named, exit 1, no prune |
| Known noise | polars warns about missing CPU features on the RHEL host; it works, and the check passes | |

## 6. Claude settings

### 6.1 The contract

Three layers, later ones win: `settings.seed.json`, the person's `~/.claude/settings.json`,
`settings.enforced.json`.

| Who owns it | Rule |
|---|---|
| The person | Every key that neither file of ours names, whatever its value; every key of the seed once it exists in the live file, `null` included; every hook event the enforced file does not name |
| The repository | Every leaf in the enforced file. Objects are merged key by key; an array is one leaf |
| Shared: a hook event the enforced file names | Its groups first, then the live groups that are someone else's |

"Someone else's", exactly as the filter has it: a live group is dropped when it equals an enforced one; a
hook in it is dropped when its command contains `.claude/hooks/` or `.claude/notify.sh` after a path
separator (either kind); a group left with no hooks goes; a group that is not an object goes; a group
whose `hooks` is not a list stays. A `command` that is not text is searched as its JSON text, and an entry of
`hooks` that is not an object stays. This is what lets another tool's hooks survive and an outdated one of
ours disappear.

`statusLine`, `enabledPlugins`, `permissions.allow` and the rest follow the general rule. For
`permissions.allow` that costs the person something. Claude Code documents `~/.claude/settings.json` as the place
for a person's own permission rules in every project, and a rule added there is gone after the next update. Its
other file, `settings.local.json`, belongs to one project. Decision 7 has the options; in each of them `ws` prints
the rules it removes, which nothing does today.

### 6.2 What changes, and why

| Change | Reason |
|---|---|
| Each file is parsed alone and must be one JSON object. Anything else (trailing text, a list, a duplicate document) leaves the live file untouched, exit 1 | Problem 1. Success is never reported without the enforced layer |
| A file that is empty, and still empty two seconds later, counts as an absent one | Problem 3 (decision 5). The pause is there because another program may empty the file and then fill it: taking that moment for "absent" would lose everything in it |
| The merged *value* is compared with the live one. Equal: nothing is written | Problem 5. The person's formatting and order stay |
| When something changed, the live file's order is kept, seed keys are added at the end, and the text is two-space JSON in UTF-8 | A smaller change to the person's file. Windows' `\u` escapes were only for `jq`'s output through a console |
| The write is `atomic_write_if`: just before the rename the file is read again, and if it changed the merge starts over, at most three times, then exit 1 | Problem 6. What is left is the moment between that look and the rename; Claude Code takes no lock that `ws` could use, as far as this investigation knows |
| On Windows the rename replaces the file in one step | Problem 2 |
| A symbolic link is followed and its target is written; a link to nowhere is refused | Problem 4 (decision 6) |
| On Unix, a file others can read is set to 0600 even when its content is right | Today's guarantee (0600 always) must survive "write nothing when unchanged" |
| Failure is exit 1, and the callers ignore it | Today the scripts always say 0, so nobody can tell. The hook must still never stop a bootstrap |

A byte-order mark is accepted, and is itself a reason to write the file without it, as on Windows today.
Numbers keep their spelling.

Three inputs that are merged today will be refused, with the reason and the file untouched: text that is not
UTF-8 (jq replaces the bytes, so the person's text is damaged silently); a lone surrogate escape; and, on
Windows, a read-only file (`Move-Item -Force` clears the attribute). And `5` and `5.0` in otherwise equal hook
groups count as different, which changes nothing while all our hooks are recognised by their path.

### 6.3 Callers

- **Linux:** `tasks/claude`: `"$dir/ws" claude-settings || echo …`, moved from step 3 to the start, so that a
  failed download no longer keeps the guard hooks away (problem 13).
- **Windows:** the task `claude-settings-win`, whose text becomes the template form with `|| exit /b 0`. That
  mise ends a hook's other tasks when one fails is not changed here; such an update fails visibly.
- **`bootstrap.ps1`:** `Invoke-ClaudeSettingsMerge` stays where it is and runs that task with
  `mise -C $env:USERPROFILE run --skip-tools`, after `Initialize-MiseEnv` where the run has not done that yet. It
  also serves `-SkipToolInstall` and `-MaintenanceOnly`, which the README documents. An update therefore still
  merges twice on Windows; the second time finds nothing to do.

### 6.4 Not done here

- **No lock shared with Claude Code**, and no attempt to stop it. The merge is a short read and write, like
  Claude Code's own.
- **No backup of `settings.json`.** Nothing of the person's is removed but what section 6.1 says.
- **An invalid live file still means no guard hooks,** as today (decision 12). Claude Code then uses nothing in the
  file. It says so when an interactive session starts, and says nothing in a `-p` run (its documentation). The
  message of `ws` names the file and the position of the error. A health row belongs to phase 5.

## 7. The tool list

### 7.1 The contract

The generator reads `config.toml`, `config.linux.toml` and `environments/lsp/package.json` and writes one block: the two
tool sections in file order, node followed by the locked language servers, the host pins, the dnf packages
sorted by byte value. No clock, host, locale or environment goes into it, so the same tree gives the same block
everywhere. That is true today and stays.

### 7.2 What is repaired

- Exactly one `TOOLS:START` line and one `TOOLS:END` line after it, or it is refused: exit 1, nothing
  written (problems 11 and 12).
- The bytes before and after the markers are kept as they are, a missing last newline included.
- The block takes the line ending of its START line.
- The file keeps its mode; nothing is written when nothing changed; the write is a rename in the same directory.
- `--check` compares and writes nothing, so the lint no longer needs a temporary copy.
- The host pins are every `[vars]` key that ends in `_version`, then `claude latest`. Today the script names
  `vcpkg_version` itself, and a lint check exists only to notice when a new pin is not named there. The
  present block does not change.

### 7.3 Where it should live

The approved documents point two ways. The phase table puts the block in phase 3. But the generator is a
maintenance tool, run by an editing hook, the lint, the weekly bumper and the pin job, never to provision a
host; the design gives such work to `wsdev` (5.2) and rejected putting checks into the released binary (section 4,
approach B). `wsdev` needs a Rust toolchain where it runs, which hosts and those jobs get in phase 6.

| | A. In `ws`, now | B. Repair the script now; `wsdev` in phase 6 |
|---|---|---|
| Now | Module and hidden command; the script becomes a starter for the pinned `ws` | The script's faults go (7.2), a small change in place |
| Which version writes the block | Must be the pin of the tree being edited, which in a worktree is not the live checkout's and may not be installed | The tree's own script, always |
| CI | The lint, the weekly bumps and the pin job must install the pinned `ws`; `ws-pin.sh` must install the release it has just locked before it can finish | Nothing |
| The gate | Does not read `scripts/*.sh`, so it cannot hold the starter to the two-step rule | Nothing to hold |
| Changing the block's format | A release, then its pin's pull request | One pull request |
| In phase 6 | The command and the starter are deleted | The module is written once, where it stays |
| What remains until then | Nothing | About 130 lines of bash and Python, run only by maintenance |

**I recommend B.** My first draft of this document recommended A, as the phase table has it. Working out A's steps,
and the review of them, showed that most of it is temporary: phase 6 deletes the command, the starter and the
installs in CI, and one of them sits in the script every later release depends on. B removes the two faults that
can damage a file now. It is a change to the approved phase table: the tool list's move to Rust goes from phase 3 to
phase 6.

## 8. Failure, permissions and concurrency at a glance

| | Environments | Settings | Tool list (the script) |
|---|---|---|---|
| Files written | generations, launchers, `current.json`, `.install.lock` | `~/.claude/settings.json` | `dotfiles/claude/CLAUDE.md` in the checkout |
| Mode (Unix) | launchers 0755, records default; directories default | 0600 | kept |
| Atomic | each file; not the set of launchers | yes | yes |
| Two at once | wait on the lock | last rename wins; both compute the same result | the same |
| Other writers | none expected | Claude Code, `/config`, other tools: looked for just before the rename | an editor: not looked for |
| On failure | the published generation is untouched and its launchers keep working; exit 1 fails the hook, as today. After a node bump the server launchers are missing until a sync succeeds (5.3) | file untouched; exit 1; the hook goes on | file untouched; exit 1 |
| Recovery | run it again | run it again, or repair the JSON the message names | restore the marker lines |

No command here asks a question, needs a terminal, or follows an answer from outside the checkout, mise and
the two package managers.

## 9. Performance

### 9.1 Measured today

Milliseconds. Host probe: 10 runs (5 for `status`), median and range, plain process starts from Python.

| | WSL | RHEL 8 | Windows 11 |
|---|---|---|---|
| Settings merge, nothing to change | 20 (18–22) | 53 (34–59) | 593 (479–689); it runs twice in an update |
| `mise which`, one of three | 73 (70–79) | 127 (114–152) | 97 (89–104) |
| Check: the nine Python imports | 355 (340–683) | 548 (448–1,132) | 726 (612–4,168) |
| Check: the two `node … --version` | 73 + 58 | 127 + 104 | 109 + 117 |
| Python start | 11 | 25 | 41 |
| **Sum of these parts for one sync that changes nothing** | about 720 | about 1,190 | about 1,280 |
| `tool-env.py status` | 2,991 (2,493–5,144) | 500 (473–536) | 2,421 (1,979–2,718) |

The sum is of parts, not a measured whole, and leaves out `mise reshim`, which was not run on live hosts.

On WSL only, in scratch with hyperfine: building Python from nothing 4.5 s, again with a warm cache 1.1 s; the
language servers 5.0 s and 3.6 s; the tool list 48.5 ± 2.8 ms. Builds on RHEL and Windows were not measured.

`status` is nearly all `mise prune --dry-run`: 2,624 ± 134 ms by itself on WSL. `mise ls --prunable --json` takes
the same time (2,513 ± 85) and gives the same count, 12, as data instead of text to search. `ws` will use
that form for its clarity, not for speed.

### 9.2 Objectives

| | Objective | Basis |
|---|---|---|
| Settings, nothing to change | under 5 ms on WSL, 10 on RHEL, 60 on Windows; no write | Prediction from `ws`'s measured start (0.3, 0.8 and 17 ms) and three small files |
| Settings on Windows, both runs of an update | under 400 ms instead of about 1,190 | Prediction: two such runs, two starts of `cmd` and one more `mise run` |
| Sync that changes nothing | `ws`'s own share under 10 ms on Linux, 40 on Windows; the three runtime questions in the time of one | Prediction: 150 to 250 ms less in total. The check stays, and stays the largest part |
| Building | not slower than the Python beyond its spread | uv and npm do the work |

Nothing is cached and the check is not weakened to meet these. A missed objective is reported, not worked
around.

## 10. Testing

**A closed-off world first** (stage 3.0). The provisioning tests get a scratch home, data directory, state,
configuration and `PATH`, and stand-ins for mise, uv, node and the built Python. A scratch home alone is not
enough for this component: the server launchers are written into the directory of the node that mise names, so a
run that still asks the host's mise would overwrite the host's live launchers. Every run with real tools
therefore has mise directories of its own and refuses to start when the node it is given lies outside them.
`wsfake` learns two things: to create the files a build would (under `--project`, or in its working directory),
for the call that builds and no other; and to record which copy of itself was started. The guard that refuses to
start a workspace command outside such a world is extended to the new commands and the old scripts. This is
isolation by environment, checked before each start; it is not an operating-system sandbox.

**Differential, while both exist.** The same case is run by the old script and by the binary in two equal
worlds, and these are compared: exit status, the arguments, working directory and named variables each
stand-in received, every file made (names, bytes, modes), and which generations are left. Each decided
difference is a named exception with its reason in the case.

- *Environments:* the 31 cases of `test-tool-env.py`, each mapped by name to a case or to a reason it is
  gone.
- *Settings:* about 30 written cases, the inputs of section 3's problems among them, and some 2,000 generated
  documents (fixed seed) run through the real filter with `jq` and through the Rust function, on Linux.

**No body of frozen records.** Phase 2 kept 1,587 recorded files so that the Rust could be held to a deleted
Python. Here the contracts are small enough to state: when the old code goes, each differential case
becomes an ordinary test with its expected result written out (decision 8).

**Real tools, in CI on Linux and Windows:** both environments built from the committed locks in a scratch
home, the launchers run, and a TypeScript session initialised, as `test-tool-env-real.py` does now.

**Concurrency and interruption:** two syncs; an old Python sync against a new one, both ways round and on both
systems; a wait that runs out; Ctrl-C to a build; a kill at each row of section 5.4; a settings file
changed between the read and the rename; a settings file replaced under four writers.

**On the hosts**, agent-operated with the released binary: a scratch sync and merge first, then the ordinary
update. Whether the owner also wants to try something by hand is theirs to say at each
stage.

## 11. Release, rollout, rollback and deletion

The two components that move go through the same three steps. The script's repair is one pull request without a
release.

| Step | Merged | What is on `main` | Hosts |
|---|---|---|---|
| a. Program | the change, then the release's pin | The new command exists; nothing calls it; the old script runs | No update needed |
| b. Switch | the callers, tests and documentation | The new command runs; the old script is still in the tree, called only by the differential tests | One update, then acceptance |
| c. Deletion | the old code and its tests | Only the Rust | Any later update |

Hosts that skip step a are fine: the update installs the pin before the hooks call it.

**Rolling back.**

| From | How | Effect |
|---|---|---|
| a | Leave the pin | None: nothing calls the command. (A reverted pin would be proposed again by the daily run of `ws-release.yml`) |
| b | Revert the switch | The old script runs again. Its environments are still there under their old keys (unless `--clean` ran), so it republishes them without a download. `settings.json` has the same format |
| c | Revert the deletion and the switch | As b |

A new generation is ordinary to the Python: `status` and `--clean` recognise it, because the names have the
same form.

**No notice and no waiting period**, unlike `ws.py`: nothing outside the checkout starts these scripts. The
README tells people two raw commands today (`tool-env.py status`, and `--rebuild` on Windows); both are
replaced in the switch.

**One rebuild for each environment and host** follows from the new key and the manifest's new table. Both arrive
in the switch, so it happens once: about 1 and 4 s with a warm cache on WSL. No code tries to adopt the old
generation (the repository's rule against migration code).

**Left on the hosts:** each has an older virtual environment lying directly in the Python root (`bin`, `lib`,
`pyvenv.cfg`), from before generations; about 6 MB on WSL. Nothing uses it and `--clean` does not see it. It
stays inert; the owner can delete it by hand, and the command is given at the stage's acceptance.

## 12. Decisions for the owner

| # | Question | Recommendation | Otherwise | Needed before |
|---|---|---|---|---|
| 1 | Tasks name the binary through mise's `tools` template, which changes the design's 5.3 for tasks that run after the tools phase (4.3) | Yes | A `mise where` wrapper script per task and system | 3.1b |
| 2 | Where the tool-list generator goes (7.3) | B: repair the script now, move it to `wsdev` in phase 6; the phase table changes | A: move it into `ws` now, with a third release and three CI jobs that install `ws` | 3.3 |
| 3 | A key with a recipe number: one rebuild for each environment and host, and a test instead of today's automatic change (5.2) | Yes | Hash the old script's bytes for ever, to keep the keys | 3.2a |
| 4 | A second sync waits, at most 120 s in the whole command, then fails (5.2) | Yes | Fail at once, as today, with a true message | 3.2a |
| 5 | A `settings.json` that is empty for two seconds is treated as absent (6.2) | Yes: the guards are installed, and a file being written is not mistaken for an empty one | Leave it, with a warning on every update | 3.1a |
| 6 | A symbolic link at `settings.json` is followed (6.2) | Yes | Refuse it, or replace it as today | 3.1a |
| 7 | A person's own rules in `permissions.allow` (6.1) | **Keep today's rule:** the repository's list replaces the array, and `ws` now prints what it removes. A rule for all hosts goes into the repository's list | **Keep the person's rules too:** `ws` records the last list of ours, so that what is in the file beyond it is known to be the person's. About 40 lines and one state file. (Only appending, without a record, would keep every rule we ever remove) | 3.1a |
| 8 | No frozen records; differential tests until the old code goes (10) | Yes | Phase 2's way, with its upkeep | 3.0 |
| 9 | Launchers and checks are read from the lock and the manifest, with reserved names refused (5.2) | Yes | Two tables in the program; a release for each change | 3.2a |
| 10 | Two releases, one for each component that moves (11) | Yes | One release for both: one pin fewer, one large review | 3.1a |
| 11 | A size limit: about 1,000 lines of Rust outside tests for the phase; at 1,300 the work stops and the reason comes to you | Yes, after phase 2's nine to one | No limit | 3.1a |
| 12 | A `settings.json` that is not valid JSON (6.4) | **Leave it,** as today, and fail with the position. Overwriting on a reading that may be a half-written file is the worse mistake, and Claude Code itself reports the file at the next interactive start | **Set it aside** under a dated name and write the seed and the enforced layer, so that the guards are active at once | 3.1a |
| 13 | Where the language servers' launchers live | **Beside node, as today.** Nothing on `PATH` changes | **With `wpy`** (`~/.local/bin`; `%LOCALAPPDATA%\workstation\bin`). Simpler: no reshim, no gap after a node bump. But today's launchers in the node directory can come first on `PATH` and would keep running the old generation until they are deleted by hand or node is bumped. If wanted, it is better done by itself, after phase 3 | 3.2a |

The Python, bash, PowerShell and jq that 3.1 and 3.2 replace are about 565 lines (334 and 231), without their tests.

## 13. Other phases

**Stage 2.8b.** Independent. Neither waits for the other, and phase 3 does not touch the notice. Both edit
`CLAUDE.md` and `check-invariants.sh`, so the second to merge may have small conflicts. If 2.8b needs a release, the
version numbers of phase 3 move up by one.

**Phase 4 (bootstrap and update).** What phase 3 leaves ready, and what it leaves alone:

- `environments::sync` and `settings::merge` are library functions. `ws update` and `ws bootstrap` can call them,
  but the hooks remain the way in, because a hand-run `mise bootstrap` must work too.
- The design puts cleanup under the provisioning lock. That lock comes with phase 4. Until then `--clean` holds
  each root's own lock while it deletes, as today, and `mise prune` runs with none. Phase 4 adds the outer
  lock around `clean` and the inherited marker for syncs run by hooks. The order is then always
  provisioning lock, then install lock; phase 3 takes no other lock while it holds an install lock.
- The design's cleanup also removes old `ws` versions and lists `ws` in mise's `prune.exclude`. That depends on
  phase 4's record of the current and previous pair, so phase 3 does not start it. Until then a prune can
  remove old `ws` versions, as today.
- `tool-env-win` and `claude-settings-win` keep their names. Phase 4 decides whether the two systems' task names
  become one.
- `settings.local.json` seeding, plugins and trail stay in `tasks/claude` and `bootstrap.ps1`. Phase 4 should look at the
  seeding: Claude Code documents a `settings.local.json` as one project's file, so the one in `~/.claude` probably has an
  effect only for sessions started in the home directory. Not tested here.

**Phase 5 (health).** `environments::status` returns the facts as a value and the command prints them, so health
can use the value on both systems. The row for `wpy`'s version stays in `tasks/health` until then. A row for "the
enforced hooks are really in `settings.json`" becomes easy and is worth having; it is phase 5's.

**Phase 6 (`wsdev lint`).** The lock-against-manifest checks in `check_tool_environments` stay in the lint. With decision 2
as recommended, phase 6 also takes the tool-list generator, with 7.1 and 7.2 as its contract.

## 14. Risks

| Risk | Answer |
|---|---|
| mise changes what `tools[…].path` means | It is documented; the install checks in `ws-compat.yml` gain a case that runs a task written this way under the pinned mise, on both systems |
| The enforced hooks go missing through a fault in the merge | The differential corpus, and a test that the result of *every* successful merge contains every enforced leaf and hook |
| The person's settings are damaged | Never written unless parsed whole, one atomic rename, the last look before it, the pause for an empty file, and a test that every key of the live file outside the enforced layer survives |
| A bump puts an unexpected command on `PATH` | Reserved names are refused, and the test that lists the ten names fails until a person has looked |
| The way of building changes and hosts keep the old result | The test that pins a build to its recipe number |
| The Rust grows as in phase 2 | Decision 11, and section 5.2's removal of tables instead of their translation |
| An unreachable package index leaves a host without a new environment | As today: the hook fails loudly and the old one keeps working, but for the language servers after a node bump (5.3, decision 13) |

## 15. Not known, and not claimed

- How Claude Code writes `settings.json`: whether it locks it, replaces it or fills it in place. The design relies on
  one thing only: that a file being written is not empty for two seconds.
- How long builds take on RHEL and Windows, and what `mise reshim` costs. To be measured in stage 3.2a.
- What an old sync does on Windows when a new one holds the lock: that it stops is expected, not yet seen (5.3).
- Behaviour with a home on a network file system. All three hosts use local ones, and nothing here is
  offered for others.
