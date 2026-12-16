"""A process of the identity reference's own (tests/identity_reference.rs), whose number a
case writes into a record. Only that suite starts it, and only from a world's `work`
directory.

Every process this file starts is the test's and nothing else's: the test started it and
holds it (its handle on Windows; on Linux it is the test's unreaped child, so its number
cannot pass to another process), and asks after it by that number and the start time it
read when it made it, never by a name. It ends by itself after LIMIT seconds whatever else
happens (an alarm on Unix, whose default action ends the process; a timer elsewhere), and
when the file `stop` appears beside this file.

Its arguments are steps, done in order:

  name:TEXT    Linux: this process's name, as /proc/<pid>/stat and /proc/<pid>/comm show
               it, made TEXT (at most 15 bytes)
  ready:ROLE   make the file `ready-ROLE` beside this file
  linger       wait for the file `stop` beside this file
  exit:N       end with status N
"""
import os
import signal
import sys
import threading
import time

HERE = os.path.dirname(os.path.abspath(__file__))
LIMIT = 45


def limit():
    if hasattr(signal, "alarm"):
        signal.signal(signal.SIGALRM, signal.SIG_DFL)
        signal.alarm(LIMIT)
    else:
        timer = threading.Timer(LIMIT, lambda: os._exit(99))
        timer.daemon = True
        timer.start()


def named(text):
    import ctypes

    # PR_SET_NAME: the name of the calling thread, which for the first thread is the
    # process's own (`comm`).
    if ctypes.CDLL(None).prctl(15, text.encode(), 0, 0, 0) != 0:
        sys.exit("identity_workload: the name could not be set")


def main(steps):
    limit()
    for step in steps:
        name, _, value = step.partition(":")
        if name == "name":
            named(value)
        elif name == "ready":
            open(os.path.join(HERE, "ready-" + value), "w").close()
        elif name == "linger":
            while not os.path.exists(os.path.join(HERE, "stop")):
                time.sleep(0.02)
        elif name == "exit":
            sys.stdout.flush()
            os._exit(int(value))
        else:
            sys.exit("identity_workload: no step %r" % step)


if __name__ == "__main__":
    main(sys.argv[1:])
