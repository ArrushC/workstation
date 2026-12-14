"""A test's own workload for `ws runs start` (tests/records_reference.rs).

Every process this file starts is the test's and nothing else's:

- it says who it is in `pids/<role>` beside this file (its pid and, on Linux, its start
  time, so the test asks after exactly this process and never after a name);
- it ends when the file `stop` appears beside this file (`linger`);
- it ends by itself after LIMIT seconds whatever else happens: an alarm on Unix, whose
  default action ends the process even when it ignores interrupts; a timer elsewhere.

Its arguments are steps, done in order:

  out:TEXT  err:TEXT   write TEXT to stdout / stderr (escapes as Python writes them: \\n, \\xff)
  flood:N              write N bytes to stdout in one write
  stdin                write what stdin holds to stdout
  exit:N               end with status N
  die:NAME             send itself the signal NAME (TERM, KILL, INT)
  on-int:polite        on an interrupt: say "interrupted", end with status 7
  on-int:cleanup       on an interrupt: say "cleaning 1", "cleaning 2" and "cleaned", 300 ms
                       apart, then end with status 7
  on-int:deaf          ignore interrupts
  on-int:default       an interrupt ends it, as the system does by default
  on-hup:polite        on a hangup (SIGHUP): say "hung up", end with status 7
  on-hup:deaf          ignore hangups
  who:ROLE             write pids/ROLE
  ready                make the file `ready` (the test waits for it)
  linger               wait for the file `stop`
  sleep:MS             wait MS milliseconds
  peek                 say what the record store holds for this run right now
  lock                 take away write permission on this run's record directory
  chatter:MS           write "tick" every MS milliseconds until the file `stop` appears
  zleader:SECONDS      let go of stdout and stderr, go on in a second thread until the file
                       `stop` appears or SECONDS pass, and end this process's first thread
                       (Linux then shows the process as `Z`, though it runs)
  args                 write each argument after this one as the bytes it arrived as, and end
  holder:STEPS         start a descendant (STEPS separated by commas) that keeps this
                       process's stdout and stderr, and do not wait for it to end
  detached:STEPS       start a descendant in a session of its own with no stream of this
                       process's, and do not wait for it to end
  escaped:STEPS        start a descendant in a session of its own that keeps this process's
                       stdout and stderr (beyond its process group), and do not wait for it

A descendant that says who it is (`who:ROLE` among its steps) has said so before the step
that started it is over: the test never looks for a process that is still on its way.
"""
import codecs
import os
import signal
import subprocess
import sys
import threading
import time

HERE = os.path.dirname(os.path.abspath(__file__))
LIMIT = 30


def limit():
    if hasattr(signal, "alarm"):
        # (Its default action, whatever this process was started with.)
        signal.signal(signal.SIGALRM, signal.SIG_DFL)
        signal.alarm(LIMIT)
    else:
        timer = threading.Timer(LIMIT, lambda: os._exit(99))
        timer.daemon = True
        timer.start()


def who(role):
    start = ""
    try:
        with open("/proc/self/stat", "rb") as stat:
            start = stat.read().rsplit(b")", 1)[1].split()[19].decode()
    except OSError:
        pass
    os.makedirs(os.path.join(HERE, "pids"), exist_ok=True)
    tmp = os.path.join(HERE, "pids", "." + role)
    with open(tmp, "w") as fh:
        fh.write("%d %s\n" % (os.getpid(), start))
    os.replace(tmp, os.path.join(HERE, "pids", role))


def text(value):
    return codecs.decode(value, "unicode_escape").encode("latin-1")


def polite(signum, frame):
    os.write(1, b"interrupted\n")
    os._exit(7)


def cleanup(signum, frame):
    for said in (b"cleaning 1\n", b"cleaning 2\n"):
        os.write(1, said)
        time.sleep(0.3)
    os.write(1, b"cleaned\n")
    os._exit(7)


def hung_up(signum, frame):
    os.write(1, b"hung up\n")
    os._exit(7)


def record_dir():
    root = os.path.join(os.environ["WS_STATE_DIR"], "runs")
    return [os.path.join(root, name) for name in sorted(os.listdir(root))]


def peek():
    import json

    for path in record_dir():
        with open(os.path.join(path, "record.json"), encoding="utf-8") as fh:
            doc = json.load(fh)
        log = os.path.join(path, "output.log")
        size = os.path.getsize(log) if os.path.exists(log) else None
        mine = doc.get("pid") == os.getppid()
        os.write(1, ("record: status=%s, exit_code %s, its pid is my parent's: %s; output.log: %s\n" % (
            doc.get("status"), "there" if "exit_code" in doc else "not there", mine,
            "not there" if size is None else "%d bytes" % size)).encode())


def zombie_leader(seconds):
    import ctypes

    quiet = os.open(os.devnull, os.O_WRONLY)
    os.dup2(quiet, 1)
    os.dup2(quiet, 2)

    def go_on():
        until = time.monotonic() + seconds
        while time.monotonic() < until and not os.path.exists(os.path.join(HERE, "stop")):
            time.sleep(0.02)
        os._exit(0)

    threading.Thread(target=go_on).start()
    ctypes.CDLL(None).pthread_exit(None)


def descendant(steps, detached, escaped=False):
    argv = [sys.executable, os.path.abspath(__file__), *steps.split(",")]
    if detached:
        subprocess.Popen(argv, stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL,
                         stderr=subprocess.DEVNULL, start_new_session=True)
    elif escaped:
        subprocess.Popen(argv, stdin=subprocess.DEVNULL, start_new_session=True)
    else:
        subprocess.Popen(argv, stdin=subprocess.DEVNULL)
    for step in steps.split(","):
        if step.startswith("who:"):
            said = os.path.join(HERE, "pids", step[4:])
            until = time.monotonic() + 10
            while not os.path.exists(said) and time.monotonic() < until:
                time.sleep(0.01)


def main(steps):
    limit()
    for at, step in enumerate(steps):
        name, _, value = step.partition(":")
        if name == "args":
            for arg in steps[at + 1:]:
                os.write(1, ascii(os.fsencode(arg)).encode() + b"\n")
            return
        if name == "out":
            os.write(1, text(value))
        elif name == "err":
            os.write(2, text(value))
        elif name == "flood":
            os.write(1, b"0123456789abcdef" * (int(value) // 16))
        elif name == "stdin":
            os.write(1, sys.stdin.buffer.read())
        elif name == "exit":
            sys.exit(int(value))
        elif name == "die":
            os.kill(os.getpid(), getattr(signal, "SIG" + value))
        elif name == "on-int":
            signal.signal(signal.SIGINT, {"polite": polite, "cleanup": cleanup,
                                          "deaf": signal.SIG_IGN,
                                          "default": signal.SIG_DFL}[value])
        elif name == "on-hup":
            signal.signal(signal.SIGHUP, {"polite": hung_up, "deaf": signal.SIG_IGN}[value])
        elif name == "zleader":
            zombie_leader(int(value))
        elif name == "chatter":
            while not os.path.exists(os.path.join(HERE, "stop")):
                os.write(1, b"tick\n")
                time.sleep(int(value) / 1000)
        elif name == "who":
            who(value)
        elif name == "ready":
            open(os.path.join(HERE, "ready"), "w").close()
        elif name == "linger":
            while not os.path.exists(os.path.join(HERE, "stop")):
                time.sleep(0.02)
        elif name == "sleep":
            time.sleep(int(value) / 1000)
        elif name == "peek":
            peek()
        elif name == "lock":
            for path in record_dir():
                os.chmod(path, 0o500)
        elif name == "holder":
            descendant(value, False)
        elif name == "detached":
            descendant(value, True)
        elif name == "escaped":
            descendant(value, False, escaped=True)
        else:
            sys.exit("records_workload: no step %r" % step)


if __name__ == "__main__":
    main(sys.argv[1:])
