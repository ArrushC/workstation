"""Project workspaces, where something beyond the ws binary is concerned: the preferences
file the repository ships, and what `ws open` promises the shells' own startup files. The
Python has no workspace code any more (stage 2.6c removed the last of it, with `ws resume`):
what `ws open` and `ws resume` do (discovery, identity, the registry, creating, attaching,
layouts, startup commands, the picker, notes) is the ws binary's and is tested there
(crates/ws/tests/open*.rs, resume_reference.rs, registry.rs, held to the records of what
this Python did: fixtures/phase2/open_reference, resume_reference)."""

from __future__ import annotations

import os
import re
import shutil
import subprocess
import unittest
from pathlib import Path

from helpers import GIT, REPO, WS_CMD, Scratch, needs_binary


def git(*args: str, cwd: Path) -> None:
    """The machine's git, by its path, making a scratch repository; `ws` sees the stand-in."""
    subprocess.run([GIT, "-c", "user.name=t", "-c", "user.email=t@example.invalid", "-c", "init.defaultBranch=main",
                    *args], cwd=cwd, check=True, capture_output=True)


class ShippedPreferencesAreToml10(unittest.TestCase):
    """What the repository gives a person for projects.toml reads with a TOML 1.0 parser
    (Python's tomllib).

    Its purpose (the owner's decision on #251): an independent check, by a parser that is not
    ws's, that the configuration examples we ship are valid and portable TOML, readable by any
    TOML 1.0 or 1.1 reader. It is no longer compatibility with a production reader: until
    stage 2.6c the Python's `ws resume` read the file with tomllib, and no Python reads it now.
    It holds only what is shipped (the `ws open --prefs` template and the README's example);
    it puts no TOML 1.0 limit on a person's own projects.toml, which the ws binary reads as
    TOML 1.1 (0.1.12 on). The template is read here from the record of it
    (crates/ws/tests/fixtures/phase2/prefs_template.toml), which the binary's own template is
    held equal to (crates/ws/tests/open.rs).
    """

    TEMPLATE = (REPO / "crates/ws/tests/fixtures/phase2/prefs_template.toml").read_text(encoding="utf-8")

    def uncommented(self, text: str) -> str:
        # The template is all comments: a line that is `# key = …` or `# [table]` is the
        # example a person uncomments.
        out = []
        for line in text.splitlines():
            m = re.match(r"#\s?((?:[A-Za-z_]+\s*=|\[).*)$", line)
            out.append(m.group(1) if m else line)
        return "\n".join(out)

    def test_the_template_and_its_examples(self):
        import tomllib
        self.assertEqual(tomllib.loads(self.TEMPLATE), {})
        doc = tomllib.loads(self.uncommented(self.TEMPLATE))
        self.assertEqual(doc["roots"], ["~/projects", "~/src"])
        self.assertEqual(doc["project"]["~/projects/example"]["startup"]["run"], "mise run dev")

    def test_the_readme_example(self):
        import tomllib
        readme = (REPO / "README.md").read_text(encoding="utf-8")
        after = readme.split("projects.toml` (`ws open --prefs` creates it", 1)[1]
        block = after.split("```toml\n", 1)[1].split("```", 1)[0]
        doc = tomllib.loads(block)
        self.assertEqual(doc["project"]["~/projects/app"]["startup"]["editor"], "nvim .")


# Until stage 2.6c this file held the Python's own workspace module (`wslib/workspace.py`):
# `Identity` (session names stable, distinct and clean) and `Workspaces` (worktrees as
# workspaces, zoxide's history, resolving a word, which holder is preferred, what is live).
# The module went with the Python's `ws resume`; the binary's are held natively: identity.rs's
# own tests and open_reference.rs (names and herdr-core's folding, by the Python's rule),
# open.rs (each path's name and each word's resolution, as the Python gave them), and the
# records of `ws open` and `ws resume` (discovery, worktrees, zoxide, the holders, what is
# live: open_reference/, snapshots/, resume_reference/).


@needs_binary
class OpenKeepsItsPromisesToTheShell(Scratch):
    """Two things `ws open` promises that are about more than the binary: what the shells'
    own startup files do with the editor it sets, and that nothing a project carries is
    run. They were tests of the Python's `open` until stage 2.4c; they are the same tests
    of the binary's, started as a person starts it, among stand-ins in the scratch home
    (zellij is a stand-in; `WS_MUX=zellij` keeps a host's own herdr-core from being asked)."""

    def setUp(self) -> None:
        super().setUp()
        self.projects = self.home / "projects"
        self.app = self.projects / "app repo"
        self.app.mkdir(parents=True)
        git("init", "-q", cwd=self.app)
        self.other = self.projects / "other"
        self.other.mkdir()
        git("init", "-q", cwd=self.other)
        self.log = self.root / "zellij.log"
        # Each call also starts a pane's shell as zellij would, with the env it was given: the
        # rc templates' own EDITOR/VISUAL lines, then what they leave.
        self.panes = self.root / "panes.log"
        for sh in ("zsh", "bash"):
            env = re.findall(r"^export (?:EDITOR|VISUAL)=.*$", (REPO / f"dotfiles/{sh}rc.tera").read_text(), re.M)
            self.assertEqual(len(env), 2, sh)
            self.write(self.root / f"env.{sh}", "\n".join(env) + "\n")
        self.fake("zellij", f"""case "$1" in
  list-sessions) exit 0 ;;
  *) printf '%s|%s|%s\\n' "$PWD" "${{EDITOR:-}}" "$*" >>"{self.log}"
     : >"{self.panes}"
     ! command -v zsh >/dev/null || zsh -f -c '. "$1"; print -r -- "zsh|$EDITOR $VISUAL"' _ "{self.root}/env.zsh" >>"{self.panes}"
     bash --norc --noprofile -c '. "$1"; echo "bash|$EDITOR $VISUAL"' _ "{self.root}/env.bash" >>"{self.panes}" ;;
esac""")
        self.fake("zoxide", "exit 1")
        self.fake("mise", "exit 0")
        os.environ["WS_NO_EXEC"] = "1"
        os.environ["WS_MUX"] = "zellij"
        os.environ["ZELLIJ_CONFIG_DIR"] = str(REPO / "dotfiles/config/zellij")  # the deployed layouts

    def open(self, path: Path, *words: str) -> subprocess.CompletedProcess:
        done = subprocess.run([*WS_CMD, "open", str(path), *words], capture_output=True, text=True,
                              stdin=subprocess.DEVNULL, timeout=60)
        self.assertEqual(done.returncode, 0, done.stderr)
        return done

    def last_call(self) -> tuple[str, ...]:
        return tuple(self.log.read_text().splitlines()[-1].split("|", 2))

    def pane_editors(self) -> dict[str, str]:
        """Each shell's "EDITOR VISUAL" after its startup in the last zellij call's panes."""
        return dict(line.split("|", 1) for line in self.panes.read_text().splitlines())

    def test_the_editor_survives_the_panes_shell_startup(self) -> None:
        self.write(self.root / "cfg/projects.toml", f'roots = ["{self.projects}"]\n[project."{self.app}"]\neditor = "nvim"\n')
        shells = ("zsh", "bash") if shutil.which("zsh") else ("bash",)
        self.open(self.app)
        self.assertEqual(self.last_call()[1], "nvim")
        self.assertEqual(self.pane_editors(), dict.fromkeys(shells, "nvim nvim"))
        self.open(self.other, "--editor", "micro")
        self.assertEqual(self.pane_editors(), dict.fromkeys(shells, "micro micro"))
        # No editor anywhere: the session is given none, and each shell's own default is helix.
        self.write(self.root / "cfg/projects.toml", f'roots = ["{self.projects}"]\n')
        third = self.projects / "third"
        third.mkdir()
        git("init", "-q", cwd=third)
        self.open(third)
        self.assertEqual(self.last_call()[1], "")
        self.assertEqual(self.pane_editors(), dict.fromkeys(shells, "hx hx"))

    def test_project_config_is_never_run(self) -> None:
        # A project's own files can't add startup commands: only the person's projects.toml
        # and --run do. Nothing here is started but the session, with the plain layout.
        self.write(self.root / "cfg/projects.toml", f'roots = ["{self.projects}"]\n')
        self.write(self.app / "mise.toml", '[tasks.dev]\nrun = "touch pwned"\n')
        self.write(self.app / "projects.toml", '[project."."]\nstartup = { run = "touch pwned" }\n')
        self.open(self.app)
        self.assertFalse((self.app / "pwned").exists())
        cwd, _, args = self.last_call()
        self.assertEqual(cwd, str(self.app.resolve()))
        self.assertRegex(args, r"^--session app-repo-[0-9a-f]{6} --new-session-with-layout dev$")
        self.assertEqual(len(self.log.read_text().splitlines()), 1)


# Until stage 2.6c `RegistryWriters` measured the Python's registry writer
# (`workspace.remember`, the only Python that wrote `workspaces.json`) racing itself. It went
# with the Python's `ws resume --note`: no Python writes the registry any more. The binary's
# writers racing each other are held in crates/ws/tests/registry.rs
# (`rust_writers_at_the_same_moment`); serialising them is stage 2.6d's.


if __name__ == "__main__":
    unittest.main()
