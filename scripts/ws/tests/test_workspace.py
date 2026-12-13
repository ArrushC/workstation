"""Project workspaces, as the Python still has them: session identity, worktrees, discovery,
resolution, which session holder is preferred, and the registry's writer. What `ws open`
does (creating, attaching, layouts, startup commands, the picker, the preview, the
preferences file) is the ws binary's and is tested there (crates/ws/tests/open*.rs, held
to the records of what this Python did: fixtures/phase2/open_reference)."""

from __future__ import annotations

import os
import re
import shutil
import subprocess
import unittest
from pathlib import Path

from helpers import REPO, WS_CMD, Scratch, needs_binary

from wslib import workspace
from wslib.workspace import Project


def git(*args: str, cwd: Path) -> None:
    subprocess.run(["git", "-c", "user.name=t", "-c", "user.email=t@example.invalid", "-c", "init.defaultBranch=main",
                    *args], cwd=cwd, check=True, capture_output=True)


class ShippedPreferencesAreToml10(unittest.TestCase):
    """What the repository gives a person for projects.toml reads with the Python's parser.

    The ws binary reads TOML 1.1 (0.1.12 on) and writes the template (`ws open --prefs`,
    native from 0.1.16); `ws resume` is still this Python and reads the same file through
    `workspace.load_prefs`, whose tomllib is a TOML 1.0 parser. Until it is native, the
    template and the README's example must be files both read. The template is read here
    from the record of it (crates/ws/tests/fixtures/phase2/prefs_template.toml), which the
    binary's own template is held equal to (crates/ws/tests/open.rs).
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


class Identity(unittest.TestCase):
    def test_stable_distinct_and_clean(self) -> None:
        a = workspace.session_name(Path("/srv/a/app"))
        self.assertEqual(a, workspace.session_name(Path("/srv/a/app")))
        self.assertNotEqual(a, workspace.session_name(Path("/srv/b/app")))
        self.assertRegex(a, r"^app-[0-9a-f]{6}$")
        odd = workspace.session_name(Path("/x/my project (copy)"), "my project (copy)")
        self.assertRegex(odd, r"^my-project-copy-[0-9a-f]{6}$")
        long = workspace.session_name(Path("/x/" + "n" * 80))
        self.assertLessEqual(len(long), 31)


class Workspaces(Scratch):
    def setUp(self) -> None:
        super().setUp()
        self.projects = self.home / "projects"
        self.app = self.projects / "app repo"
        self.app.mkdir(parents=True)
        git("init", "-q", cwd=self.app)
        git("commit", "-q", "--allow-empty", "-m", "init", cwd=self.app)
        self.wt = self.projects / "app-feature"
        git("worktree", "add", "-q", "-b", "feature", str(self.wt), cwd=self.app)
        self.write(self.root / "cfg/projects.toml", f'roots = ["{self.projects}"]\n')
        # Stand-ins for the two session holders, for `mux` and `sessions`: each only lists.
        self.fake("zellij", 'case "$1" in list-sessions) exit 0 ;; *) exit 64 ;; esac')
        os.environ["WS_MUX"] = "zellij"  # a host's own hc must not be asked anything

    def test_worktrees_are_distinct_workspaces(self) -> None:
        main, wt = workspace.describe(self.app.resolve()), workspace.describe(self.wt.resolve())
        self.assertFalse(main.linked)
        self.assertTrue(wt.linked)
        self.assertEqual((wt.main, wt.branch, wt.label), (self.app.resolve(), "feature", "app repo-app-feature"))
        self.assertNotEqual(main.session, wt.session)
        found = {p.path for p in workspace.discover()}
        self.assertEqual(found, {self.app.resolve(), self.wt.resolve()})

    def test_zoxide_history_maps_to_projects(self) -> None:
        sub = self.app / "src"
        sub.mkdir()
        plain = self.home / "notes"
        plain.mkdir()
        self.fake("zoxide", f'printf "  9.0 {sub}\\n  4.0 {plain}\\n  1.0 {self.home}\\n"')
        self.write(self.root / "cfg/projects.toml", 'roots = []\n')
        found = {p.path: p for p in workspace.discover()}
        self.assertIn(self.app.resolve(), found)          # a subdir counts as its repo
        self.assertNotIn(plain.resolve(), found)          # not a project
        self.assertNotIn(self.home.resolve(), found)      # never the home
        self.assertIn(self.wt.resolve(), found)           # and the repo's worktrees come along

    def test_resolve(self) -> None:
        other = self.home / "src/app repo"
        other.mkdir(parents=True)
        git("init", "-q", cwd=other)
        self.write(self.root / "cfg/projects.toml", f'roots = ["{self.projects}", "{self.home / "src"}"]\n')
        projects = workspace.discover()
        proj, cands = workspace.resolve("app-feature", projects)
        self.assertEqual(proj.path if proj else None, self.wt.resolve())
        proj, cands = workspace.resolve("app repo", projects)  # two checkouts of that name
        self.assertIsNone(proj)
        self.assertEqual({c.path for c in cands}, {self.app.resolve(), other.resolve()})
        proj, _ = workspace.resolve(str(self.app / "."), projects)  # a path with a space
        self.assertEqual(proj.path if proj else None, self.app.resolve())
        self.assertEqual(workspace.resolve("nothing-like-it", projects), (None, []))

    # --- herdr-core (hc) ------------------------------------------------------------

    def fake_hc(self, live: str = "") -> None:
        """An hc that lists `live` (terminals as JSON objects) and does nothing else."""
        self.write(self.root / "hc-ls.json", '{"hidden_finished":0,"terminals":[' + live + ']}')
        self.fake("hc", f'case "$1" in ls) cat "{self.root}/hc-ls.json" ;; *) exit 64 ;; esac')
        os.environ["WS_MUX"] = "hc"

    def test_mux_prefers_hc_and_obeys_the_preference(self) -> None:
        os.environ.pop("WS_MUX")
        self.fake_hc()
        os.environ.pop("WS_MUX")
        self.assertEqual(workspace.mux({}), "hc")              # both installed: herdr-core
        self.assertEqual(workspace.mux({"mux": "zellij"}), "zellij")
        os.environ["WS_MUX"] = "hc"
        self.assertEqual(workspace.mux({"mux": "zellij"}), "hc")  # the environment wins
        self.assertEqual(workspace.hc_name("App.Repo v2-1a2b3c"), "app-repo-v2-1a2b3c")
        self.assertLessEqual(len(workspace.hc_name("x" * 24 + "-1a2b3c")), 32)

    def test_what_is_live_is_read_from_the_holders_listing(self) -> None:
        # `ws resume` shows a state beside each project: herdr-core's named terminals
        # (the one this shell is in is "current"), or zellij's sessions.
        self.fake_hc('{"name":"app-1a2b3c","address":"t3"},{"name":"main","address":"t1"},{"address":"t9"}')
        os.environ["HC_TERMINAL_ID"] = "t1"
        self.assertEqual(workspace.sessions(), {"app-1a2b3c": "running", "main": "current"})
        os.environ.pop("HC_TERMINAL_ID")
        os.environ["WS_MUX"] = "zellij"
        self.fake("zellij", "printf 'one [Created 1m ago]\\ntwo [Created 1h ago] (EXITED - attach to resurrect)\\nthree [Created 2s ago] (current)\\n'")
        self.assertEqual(workspace.sessions(), {"one": "running", "two": "exited", "three": "current"})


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


class RegistryWriters(Scratch):
    """Stage 2.4b, step 0: what the registry's writer (`workspace.remember`) does when
    several run at the same moment. It reads the file, adds an entry and replaces the file,
    with no lock. This writes down what that gives and holds what must hold.

    Held: the file is whole and readable after every round, an entry that was there before
    is still there, no temporary file is left, and at least one of the writers' entries is
    there. NOT held, because it is not true: that every writer's entry is there. Entries
    are lost (measured on the first host, 2026-12-10: 6 of 200 with two writers, 122 of 800
    with eight); how many were lost in this run is printed, never asserted to be none.

    Each writer is a process of its own with its own limit, in this test's scratch state
    directory; nothing here opens a workspace or starts a tool."""

    ONE = ("import sys; sys.path.insert(0, sys.argv[1]); from pathlib import Path; "
           "from wslib import workspace; workspace.remember(workspace.describe(Path(sys.argv[2])))")

    def round(self, writers: int) -> tuple[int, int]:
        """One round: `writers` processes started together. Returns (entries lost, writers failed)."""
        import json
        import sys

        registry = self.state / "workspaces.json"
        registry.write_text(json.dumps({"version": 1, "workspaces": {
            "seed-000000": {"path": "/seed", "opened": "2026-01-01T00:00:00+00:00"}}}, indent=1) + "\n", encoding="utf-8")
        projects = [self.home / f"p{i}" for i in range(writers)]
        for project in projects:
            project.mkdir(exist_ok=True)
        started = [subprocess.Popen([sys.executable, "-c", self.ONE, str(REPO / "scripts/ws"), str(project)],
                                    stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.PIPE)
                   for project in projects]
        failed, late = 0, 0
        for process in started:
            try:
                process.communicate(timeout=60)
            except subprocess.TimeoutExpired:
                process.kill()      # this test's own process, by its own handle
                process.communicate()
                late += 1
            failed += process.returncode != 0
        # (Every writer of the round has been waited for, or ended and waited for, by now.)
        self.assertEqual(late, 0, "a registry writer did not finish in 60 s")
        doc = json.loads(registry.read_text(encoding="utf-8"))   # whole, or this raises
        self.assertEqual(doc["version"], 1)
        entries = doc["workspaces"]
        self.assertIn("seed-000000", entries, "an entry that was there before is gone")
        written = len(entries) - 1
        self.assertGreaterEqual(written, 1, "no writer's entry is there")
        left = [p.name for p in self.state.iterdir() if ".ws-tmp-" in p.name]
        if os.name == "nt":
            # A writer whose replace was refused leaves its temporary file (measured on
            # Windows 11, 2026-12-11: 7 of 100 writers, two at a time): one a failed writer.
            self.assertLessEqual(len(left), failed, "a temporary file was left by a writer that did not fail")
            for name in left:
                (self.state / name).unlink()
        else:
            self.assertEqual(left, [], "a temporary file was left")
        return writers - written, failed

    def test_writers_at_the_same_moment_never_leave_a_broken_file_and_can_lose_entries(self):
        for writers, rounds in ((2, 20), (4, 10)):
            lost = failed = 0
            for _ in range(rounds):
                round_lost, round_failed = self.round(writers)
                lost += round_lost
                failed += round_failed
            print(f"registry: {writers} Python writers at once, {rounds} rounds: {lost} of {writers * rounds} entries lost, "
                  f"{failed} writer(s) failed")
            if os.name != "nt":
                # (On Windows a replace onto a file another process holds open can be refused:
                # a writer that failed there is counted above and is not this test's failure.)
                self.assertEqual(failed, 0)


if __name__ == "__main__":
    unittest.main()
