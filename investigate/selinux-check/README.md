# `ws claude-settings` where SELinux enforces: el8 and el9

**This branch is never merged.** It runs the acceptance procedure of stage 3.1a (`docs/superpowers/acceptance/stage3.1a-selinux-host.md` on `ws/stage-3.1a`) in two disposable machines, by the owner's approval of 2026-12-28. What is asked, and what has to come out, was written here before the first run.

## What is compared with what

| | |
|---|---|
| The accepted source | `e657dd7f`, whatever this branch's head is. Its program (`crates/`) is the tree `fd9d81e8`, the same as at `c8f40477` |
| The acceptance script | From a later commit of `ws/stage-3.1a`, by its own SHA-256 (`pins.env`). It was corrected for case 4 after `e657dd7f`; the program was not touched |
| The acceptance program | Built once: the release's own command, **with debug assertions**, and without `WS_RELEASE`. It says `0.3.0-dev`. **It is not the file that will be released** |
| The broken program | The same with `no-comparison.patch`: it replaces the settings whatever their label is. It says `broken-no-comparison` |
| The machines | AlmaLinux 8.10 and 9.9, the publisher's cloud images by name, SHA-256 and signature (`pins.env`). **AlmaLinux is no RHEL,** and this says nothing about any host of the owner's |

## What has to come out

`judge.sh` decides, and not a reader:

1. **The machine:** enforcing by `getenforce` and by the kernel's own word, before and after each of the two runs. Nothing that `facts.sh` marks as `keep` (release, kernel, policy files, file contexts, booleans, the process's label) changes.
2. **Enforcement that is shown, and not only said:** before the first case and after the last one the script has the kernel refuse this very process a relabelling, by the policy (`before`, and case 15).
3. **The acceptance program:** status 0, last line `result: passed, with SELinux enforcing`, each of the 19 cases there once, and `ok`. The one exception is case 4 as "not tried", with the kernel's refusal (`EACCES`) and the policy's own answer. Cases 5 and 6 also: the message names the label, and the settings were not replaced.
4. **The broken program, after that, in a directory of its own:** status **1**, last line `result: NOT passed`, cases 5 and 6 `FAILED` with "status 0", their label changed before the start, their settings replaced, no word about a label; and every other case as in 3. Any other status (255 is ssh's) is trouble with the machine, and no result.

**Anything else is a stop and a report:** a case that comes out differently, a `VOID`, a refusal that is not explained. No policy, mode, boolean or file context is changed to make a case pass, and no case is left out or weakened. What may be corrected here without asking is the machine around it (packages, waiting, collecting). Each such correction is written down below.

## The machine

QEMU runs as an account of its own without a password, shell, home or sudo, in a unit of systemd's that sees no home directory, can write to one directory, has no capabilities and is ended after an hour. The one way in is a port on the runner's `127.0.0.1`, with a key made for this machine. No directory of the runner is shared, no agent or credential is passed on, and the workflow has `contents: read` and no secret. KVM if the runner lets that account have it, else software. Which it was is in `vm.tsv`, and by the machine's own word in `facts-before.tsv` (`machine`: `kvm` or `qemu`).

`vm.sh stop` runs on success, on failure and after a step that took too long. The record is uploaded only if `look.sh` knows every file of it by name and finds no key, token or image in it.

What this branch has that `main` has not: this directory, its workflow, and two lines in `scripts/ci-scope.sh` that name the directory (the repository's own lint asks for them).

## Runs and corrections

| | Run | What came out |
|---|---|---|
| 1 | [52332897967](https://github.com/ArrushC/workstation/actions/runs/52332897967), at `d5e5c0cd` | **el8: as it has to be, both programs.** el9: ended in the machine's first setup, before anything was copied into it, so it says nothing about the program or the script |

**Correction 1, of the waiting (`vm.sh`, `wait_for`).** The machine with el9 had done its setup, without an error, and `strace` was there. `cloud-init status --wait` writes dots while it waits. Version 23.4 (el8) then begins a new line; version 24.4 (el9) ends the same one: `....status: done`. Only a line with nothing before it was accepted. Now dots may stand before it, and `errors: []` has to be there too. Nothing that is run in the machine, compared or judged is changed by it.
