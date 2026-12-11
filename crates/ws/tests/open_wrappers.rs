//! Stage 2.4b: `ws open` through the shells' own `ws` functions, with the real binary.
//!
//! A program cannot change the directory of the shell that started it: `ws open --cd`
//! hands the directory back in a file, and each shell's `ws` function reads it and
//! changes directory itself. This runs each function as the dotfiles have it (taken from
//! `zshrc.tera`, `bashrc.tera` and the PowerShell profile; Nushell's is held by
//! `scripts/test-config-nu.sh`, which runs its whole `config.nu`), in a closed world, and
//! looks at where the shell ends up: in the project after an open, and where it was
//! after one that was refused.
//!
//! The shell is started by this test with a script as its argument and ends when the
//! script does: nothing is typed into it.

#[path = "support/worlds.rs"]
mod worlds;

use std::path::{Path, PathBuf};
use std::process::Command;

use worlds::World;

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// A function's text from a profile: from the line that opens it to the first line that
/// is only `}`.
fn function(file: &str, opens: &str) -> String {
    let text = std::fs::read_to_string(repo().join(file))
        .unwrap()
        .replace("\r\n", "\n");
    let at = text
        .match_indices(opens)
        .map(|(at, _)| at)
        .find(|at| *at == 0 || text.as_bytes()[at - 1] == b'\n')
        .unwrap_or_else(|| panic!("{file}: no {opens:?}"));
    let body = &text[at..];
    let end = body
        .find("\n}\n")
        .unwrap_or_else(|| panic!("{file}: {opens:?} is not closed"));
    body[..end + 3].to_string()
}

/// A program of the machine's, by its full path.
fn which(name: &str) -> Option<PathBuf> {
    std::env::split_paths(&std::env::var_os("PATH")?)
        .flat_map(|dir| {
            [name.to_string(), format!("{name}.exe")]
                .into_iter()
                .map(move |file| dir.join(file))
        })
        .find(|file| file.is_file())
}

fn projects(world: &World) {
    world.write("only-world-path", "");
    world.project("home/projects/alpha");
    world.project("home/projects/beta tools");
    std::fs::create_dir_all(world.root.join("home/start here")).unwrap();
}

/// A shell started on `script`, in this world: the world's own environment (as the
/// harness gives the binary, and checked by it), the shell found by its full path.
fn shell(world: &World, shell: &Path, flags: &[&str], script: &str) -> (i32, String, String) {
    // (Asking for the command is what runs the harness's check that this world is
    // closed off; its environment is then given to the shell instead.)
    let template = world.command("zsh", &["open", "--cd"]);
    let mut command = Command::new(shell);
    command.args(flags).arg(script);
    command.env_clear();
    for (name, value) in template.get_envs() {
        if let Some(value) = value {
            command.env(name, value);
        }
    }
    // The wrapper sets these itself.
    command.env_remove("WS_OUT").env_remove("WS_SHELL");
    if cfg!(windows) {
        for keep in [
            "SystemRoot",
            "SystemDrive",
            "windir",
            "PATHEXT",
            "COMSPEC",
            "PSModulePath",
        ] {
            if let Some(value) = std::env::var_os(keep) {
                command.env(keep, value);
            }
        }
    }
    command.current_dir(world.root.join("home/start here"));
    let out = command.output().unwrap();
    (
        out.status.code().unwrap_or(-1),
        world.normalise(&String::from_utf8_lossy(&out.stdout)),
        world.normalise(&String::from_utf8_lossy(&out.stderr)),
    )
}

#[cfg(unix)]
#[test]
fn zsh_and_bash_end_up_in_the_project_and_stay_put_when_an_open_is_refused() {
    let mut ran = 0;
    for (name, file, flags) in [
        ("zsh", "dotfiles/zshrc.tera", &["-f", "-c"][..]),
        (
            "bash",
            "dotfiles/bashrc.tera",
            &["--norc", "--noprofile", "-c"],
        ),
    ] {
        let Some(program) = which(name) else {
            eprintln!("no {name}: its wrapper was not run");
            continue;
        };
        ran += 1;
        let wrapper = function(file, "ws() {");
        let world = World::build("open-wrapper", name, &|world: &World| {
            projects(world);
            // The function starts the active binary by its path, and uses two tools.
            let pointer = world.home().join(".local/bin/ws");
            std::fs::create_dir_all(pointer.parent().unwrap()).unwrap();
            std::os::unix::fs::symlink(worlds::WS, &pointer).unwrap();
            for tool in ["mktemp", "rm"] {
                let real = which(tool).unwrap_or_else(|| panic!("no {tool}"));
                std::os::unix::fs::symlink(real, world.root.join("bin").join(tool)).unwrap();
            }
        });
        let script = format!(
            "{wrapper}\n\
             ws open alpha --cd >/dev/null; echo \"rc=$? in=$PWD\"\n\
             cd \"$HOME/start here\"\n\
             ws open 'beta tools' >/dev/null; echo \"rc=$? in=$PWD\"\n\
             cd \"$HOME/start here\"\n\
             ws open no-such-project-anywhere --cd 2>/dev/null; echo \"rc=$? in=$PWD\"\n\
             ws open alpha --run=-x --cd 2>/dev/null; echo \"rc=$? in=$PWD\"\n\
             ws open --bogus 2>/dev/null; echo \"rc=$? in=$PWD\"\n\
             ws open --help >/dev/null; echo \"rc=$? in=$PWD\"\n"
        );
        let (code, out, err) = shell(&world, &program, flags, &script);
        assert_eq!(
            out.lines().collect::<Vec<_>>(),
            [
                "rc=0 in=<ROOT>/home/projects/alpha",
                "rc=0 in=<ROOT>/home/projects/beta tools",
                // Refused, a usage error, the help: the shell is where it was.
                "rc=1 in=<ROOT>/home/start here",
                "rc=1 in=<ROOT>/home/start here",
                "rc=2 in=<ROOT>/home/start here",
                "rc=0 in=<ROOT>/home/start here",
            ],
            "{name} (exit {code}): {err}"
        );
        // And no hand-back file is left behind.
        let left: Vec<String> = std::fs::read_dir(world.root.join("tmp"))
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        assert!(left.is_empty(), "{name}: {left:?}");
    }
    assert!(ran > 0, "neither zsh nor bash is here");
}

/// PowerShell (Windows: Windows PowerShell 5.1 and PowerShell 7, whichever are there).
#[cfg(windows)]
#[test]
fn powershell_ends_up_in_the_project_and_stays_put_when_an_open_is_refused() {
    let wrapper = function(
        "dotfiles/windows/Documents/PowerShell/Microsoft.PowerShell_profile.ps1.tera",
        "function ws {",
    );
    let mut ran = 0;
    for name in ["pwsh", "powershell"] {
        let Some(program) = which(name) else {
            eprintln!("no {name}: its wrapper was not run");
            continue;
        };
        ran += 1;
        let world = World::build("open-wrapper", name, &|world: &World| {
            projects(world);
            let pointer = world
                .root
                .join("local")
                .join("workstation")
                .join("bin")
                .join("ws.exe");
            std::fs::create_dir_all(pointer.parent().unwrap()).unwrap();
            std::fs::copy(worlds::WS, &pointer).unwrap();
        });
        let script = format!(
            "{wrapper}\n\
             $start = (Get-Location).Path\n\
             ws open alpha --cd | Out-Null; \"rc=$LASTEXITCODE in=$((Get-Location).Path)\"\n\
             Set-Location -LiteralPath $start\n\
             ws open 'beta tools' | Out-Null; \"rc=$LASTEXITCODE in=$((Get-Location).Path)\"\n\
             Set-Location -LiteralPath $start\n\
             ws open no-such-project-anywhere --cd 2>$null; \"rc=$LASTEXITCODE in=$((Get-Location).Path)\"\n\
             ws open --bogus 2>$null; \"rc=$LASTEXITCODE in=$((Get-Location).Path)\"\n\
             ws open --help | Out-Null; \"rc=$LASTEXITCODE in=$((Get-Location).Path)\"\n"
        );
        let (code, out, err) = shell(
            &world,
            &program,
            &["-NoLogo", "-NoProfile", "-NonInteractive", "-Command"],
            &script,
        );
        assert_eq!(
            out.lines().collect::<Vec<_>>(),
            [
                r"rc=0 in=<ROOT>\home\projects\alpha",
                r"rc=0 in=<ROOT>\home\projects\beta tools",
                r"rc=1 in=<ROOT>\home\start here",
                r"rc=2 in=<ROOT>\home\start here",
                r"rc=0 in=<ROOT>\home\start here",
            ],
            "{name} (exit {code}): {err}"
        );
    }
    assert!(ran > 0, "no PowerShell is here");
}
