"""Whose permission rule is whose: section 6.5 of the phase 3 design as a model. Pure computation: it reads and writes no
file and starts nothing.

Design evidence, not production code and not a test of ws: nothing installs, imports or runs it, neither ws nor its tests nor CI. What it
shows is about the rule, not about the program. Stage 3.1a writes its cases again in Rust, and reports those results by themselves.

usage: python -I <this file> cases                                   every written-out case, right and with its fault
       python -I <this file> histories <count> <first seed> [fault]  generated histories; exit 1 when one is read wrongly

The rule knows the file, the repository's lists and the record. Beside them the model keeps what the rule cannot see: who
put each rule into the file ("ws" or "person"), and what a person was shown before they decided. After every step:

  - no rule may be misread: "claimed" (a person's rule counts as ours) or "let go" (one of ours counts as a person's in a
    settled list), but for the residual cases the design names, each allowed only at the step that makes it;
  - an ordinary run never claims a rule that was in the file already;
  - a decision reaches no rule that the person was not shown;
  - no rule of a person's is removed without a decision; an obsolete rule of ours is gone, reported, or waits;
  - a second run changes nothing.

A fault puts a wrong form of the rule back. All but the last two were once in a draft of the design:
  subset        an unsettled list that holds nothing but the repository's rules is ours
  exact         an unsettled list that is the repository's, rule for rule, is ours
  no-pending    the old and the new sets are written together before the settings
  raw-base      a run that finds a pending step goes on from the raw old entries
  unnamed       an unsettled list that the repository does not name is entered as settled
  stale-ours    a waiting list keeps rules in `ours` that are no longer in the file
  lost-is-first a lost record is treated as if there had never been one
  unbound       a decision is applied to whatever waits when it is carried out
  looked-once   a decision is checked when the run starts, and not again when the file changed under it
  adopt-instead adoption puts the repository's rules in the place of `ours`, and does not add them (histories do not show this
                one: a dropped rule of ours is then asked about, not misread; its case does)
"""
import copy
import random
import sys
from collections import Counter, namedtuple

LISTS = ("allow", "ask")
NAMES = "abcde"
KEEP, DROP, ADOPT = "keep", "drop", "adopt"
AGAIN = "1: ours, and written again, wanted as well, or brought back by a person"
OLDER = "3: an older record was put back"
BEFORE = "4: ours from before the record began, and no trace of an earlier one"
FAULTS = set()

Entry = namedtuple("Entry", "ours seen settled")
Result = namedtuple("Result", "end waits state")            # what the message of a run holds
NONE = frozenset()


# ---------------------------------------------------------------------------------------------------------------- the rule
def begin(R, trace):
    """The entries of a run that has no usable record. `trace`: something shows that there was one."""
    if "lost-is-first" in FAULTS:
        trace = False
    return {name: Entry(NONE, NONE, R[name] is None and not trace) for name in LISTS}


def settle(R, L, entry, decision=None):
    """One list: (what it becomes, its new entry, the unclear rules it waits for)."""
    rules, live = list(R or ()), list(L or ())
    ours, seen, settled = entry
    if R is None and settled and not ours and not seen:
        return L, entry, NONE                               # never named here: not looked at
    if not settled and "unnamed" in FAULTS and R is None:
        return L, Entry(NONE, NONE, True), NONE
    if not settled and R is not None and live and (
            "exact" in FAULTS and live == rules or "subset" in FAULTS and set(live) < set(rules)):
        ours = ours | frozenset(rules)
    if decision == ADOPT:
        ours = (NONE if "adopt-instead" in FAULTS else ours) | (frozenset(rules) & frozenset(live))
    extra = [x for x in live if x not in rules]
    unclear = frozenset(x for x in extra if x not in ours and (x in seen or not settled))
    if decision == ADOPT:                                   # (since 2026-12-23) about the record alone: no list is changed
        return L, Entry(ours & frozenset(live), seen | frozenset(rules), settled), unclear
    if unclear and decision not in (KEEP, DROP):
        left = ours if "stale-ours" in FAULTS else ours & frozenset(live)
        return L, Entry(left, seen | frozenset(rules), settled), unclear
    new = rules + [x for x in extra if x not in ours and not (x in unclear and decision == DROP)]
    mine = frozenset(x for x in rules if x in ours or x not in live)
    heard = (seen | frozenset(rules)) - (unclear if decision == KEEP else NONE)
    return (L if L is None and R is None else new), Entry(mine, heard, True), NONE


def counts(record, digest):
    """The entries that count for a file with this digest. record: (salt, entries, None or (before, after, new entries))."""
    _, entries, pending = record
    if pending is None or digest == pending[0]:
        return entries
    if digest == pending[1]:
        return pending[2]
    return {name: Entry(old.ours & new.ours, old.seen | new.seen, old.settled and new.settled)
            for name in LISTS for old, new in [(entries[name], pending[2][name])]}


def state(salt, R, L, entries):
    """What a decision is about: the lists as an ordinary run would leave them, the repository's, and what the record knows.
    The message shows 8 hex digits of a digest of this; the salt is the record's own."""
    left = {name: settle(R[name], L[name], entries[name]) for name in LISTS}
    return salt, tuple((name, frozen(R[name]), frozen(left[name][0]), left[name][1]) for name in LISTS)


def frozen(rules):
    return None if rules is None else tuple(rules)


# --------------------------------------------------------------------------------------- the world around it, and the truth
class World:
    def __init__(self, rng, R, L, truth):
        self.rng = rng
        self.R, self.L, self.truth, self.other = R, L, truth, 0
        self.record, self.trace, self.salts = None, False, 0
        self.ever = {name: set(R[name] or ()) for name in LISTS}
        self.gap = {}                                       # misreadings that a residual case allows
        self.last = {name: set() for name in LISTS}         # what the file had when a run last finished, and what runs wrote since
        self.older = False                                  # an older record was put back, and no run has finished since
        self.declared = {}                                  # what a person has said by a decision
        self.shown = {}                                     # state -> what a person was shown with it
        self.states = []
        self.files, self.records = [], []
        self.breaches = []
        self.gaps = Counter()

    def digest(self, L=None):
        L = self.L if L is None else L
        return tuple(frozen(L[name]) for name in LISTS) + (self.other,)

    def snap(self):
        self.files.append((copy.deepcopy(self.L), copy.deepcopy(self.truth), self.other))
        self.records.append(self.record)

    # --- judging
    def misread(self, entries):
        for name in LISTS:
            ours, seen, settled = entries[name]
            for x in self.L[name] or ():
                if self.truth[name][x] == "person" and x in ours:
                    yield name, x, "claimed"
                if self.truth[name][x] == "ws" and settled and x not in ours and x not in seen:
                    yield name, x, "let go"

    def judge(self, event, entries, why):
        """`why(name, x, kind)`: the residual case that allows a misreading made by this event, or None."""
        now = set(self.misread(entries)) if entries else set()
        self.gap = {item: case for item, case in self.gap.items() if item in now}
        for item in sorted(now - set(self.gap)):
            case = why(*item)
            if case is None:
                self.breaches.append(f"{event}: {item[2]}")
            else:
                self.gap[item] = case
                self.gaps[case] += 1

    def now(self):
        return None if self.record is None else counts(self.record, self.digest())

    def by_person(self, name, x, kind):
        known = self.record is not None and self.record[2] is not None and self.digest() in self.record[2][:2]
        if known or kind == "claimed" and x in self.last[name]:
            return AGAIN                                    # the second: no finished run has seen it gone
        return OLDER if self.older and kind == "claimed" else None

    # --- what a person or another program does
    def edit(self, name, what, x=None):
        rules = self.L[name]
        if what == "add" and x not in (rules or ()):
            self.L[name] = [*(rules or ()), x]
            self.truth[name][x] = "person"
            self.declared.pop((name, x), None)
        elif what == "delete" and x in (rules or ()):
            rules.remove(x)
            del self.truth[name][x]
        elif what == "reorder" and rules:
            self.rng.shuffle(rules)
        elif what == "other":
            self.other += 1

    def person(self, *edit):
        self.snap()
        self.edit(*edit)
        self.judge("an edit", self.now(), self.by_person)

    def repository(self, name, rules):
        self.snap()
        self.R[name] = None if rules is None else list(rules)
        self.ever[name] |= set(rules or ())

    def lose_record(self):
        self.snap()
        self.trace = self.trace or self.record is not None
        self.record, self.gap = None, {}

    def lose_state(self):
        self.snap()
        self.record, self.trace, self.gap = None, False, {}

    def put_back_record(self, record):
        self.snap()
        self.record = record
        self.trace = self.trace or record is not None
        self.older = True
        self.judge("a record put back", self.now(), lambda *_: OLDER)

    def put_back_file(self, saved):
        self.snap()
        self.L, self.truth, self.other = copy.deepcopy(saved)
        for (name, x), whose in self.declared.items():
            if x in self.truth[name]:
                self.truth[name][x] = whose
        self.judge("a settings file put back", self.now(), lambda name, x, kind: AGAIN if kind == "claimed" else BEFORE)

    # --- what ws does
    def show(self, salt, entries):
        what = state(salt, self.R, self.L, entries)
        unclear = {(n, x) for n in LISTS for x in settle(self.R[n], self.L[n], entries[n])[2]}
        there = {(n, x) for n in LISTS for x in set(self.R[n] or ()) & set(self.L[n] or ()) if x not in entries[n].ours}
        self.shown[what] = (unclear, there)
        self.states.append(what)
        return what

    def compare(self):
        """Read-only."""
        return self.show(self.record[0], self.now()) if self.record else None

    def run(self, decision=None, about=None, stop=0, edits=(), swapped=False, older=None):
        """stop: dies after the first or second write. edits: one for each attempt, made between the first write and the last
        look. swapped: the directory is replaced. older: a record put back between the first and the last write."""
        self.snap()
        had, trace = self.record, self.trace
        if decision == ADOPT:
            return self.adopt(about, list(edits))
        if had is None:
            self.salts += 1
            salt, entries = self.salts, begin(self.R, trace)
        else:
            salt, entries = had[0], counts(had, self.digest())
        base = had[1] if had and "raw-base" in FAULTS else entries
        self.trace = True

        def why(name, x, kind):
            return BEFORE if had is None and not trace and kind == "let go" else None

        if had is None:
            self.judge("a run without a record", entries, why)
        edits, valid = list(edits), None
        for _ in range(3):
            before = self.digest()
            if valid is None or "looked-once" not in FAULTS:
                valid = decision is not None and ("unbound" in FAULTS or state(salt, self.R, self.L, entries) == about)
            apply = decision if valid else None
            left = {n: settle(self.R[n], self.L[n], entries[n], apply) for n in LISTS}
            lists, new = {n: left[n][0] for n in LISTS}, {n: left[n][1] for n in LISTS}
            for n in LISTS:
                if left[n][2] and base is not entries:
                    new[n] = base[n]
                if apply != ADOPT and (new[n].ours - entries[n].ours) & set(self.L[n] or ()):
                    self.breaches.append("an ordinary run claims a rule that was there")
            reach = self.reach(apply, entries)
            if reach - set().union(*self.shown.get(about, ((), ()))):
                self.breaches.append("a decision reaches a rule the person was not shown")
            after = self.digest(lists)
            if after == before:
                break
            if "no-pending" in FAULTS:
                self.record = (salt, {n: Entry(entries[n].ours | new[n].ours, entries[n].seen | new[n].seen, new[n].settled) for n in LISTS}, None)
            else:
                self.record = (salt, base, (before, after, new))
            if stop == 1 or swapped:
                if swapped:
                    self.files.append((copy.deepcopy(lists), self.outcome(lists, apply, reach), self.other))
                self.judge("a stop after the record" if stop else "a replaced directory", self.now(), why)
                return Result("stopped" if stop else "replaced", {}, None)
            if edits:
                self.edit(*edits.pop(0))
                self.judge("an edit during a run", entries, self.by_person)
                if self.digest() != before:
                    continue
            for n in LISTS:
                for x in set(self.L[n] or ()) - set(lists[n] or ()):
                    if self.truth[n][x] == "person" and (n, x) not in reach and (n, x, "claimed") not in self.gap:
                        self.breaches.append("a rule of the person's is removed")
            self.truth = self.outcome(lists, apply, reach, True)
            self.L = copy.deepcopy(lists)
            for n in LISTS:
                self.last[n] |= set(lists[n] or ())
            if stop == 2:
                self.judge("a stop after the settings", self.now(), why)
                return Result("stopped", {}, None)
            if older is not None:
                self.record, self.older = older, True
                self.judge("a record put back during a run", self.now(), lambda *_: OLDER)
                return Result("unfinished", {}, None)
            break
        else:
            self.record = (salt, entries, None)              # what counted when it began
            self.judge("a run that gave up", self.now(), lambda *item: self.by_person(*item) or why(*item))
            return Result("changing", {}, None)
        self.truth = self.outcome(self.L, apply, reach, True)
        self.record = (salt, new, None)
        self.judge("a finished run", new, why)
        waits = {n: set(left[n][2]) for n in LISTS if left[n][2]}
        for n in LISTS:
            for x in self.L[n] or ():
                pending = x in waits.get(n, ()) or n in waits and x in new[n].ours
                if x not in (self.R[n] or ()) and self.truth[n][x] == "ws" and not pending and (n, x, "let go") not in self.gap:
                    self.breaches.append("an obsolete rule of ours stays unreported")
            if not new[n].ours | new[n].seen <= self.ever[n]:
                self.breaches.append("the record holds a rule that is only the person's")
            if settle(self.R[n], self.L[n], new[n]) != (self.L[n], new[n], left[n][2]):
                self.breaches.append("a second run is not quiet")
        self.last, self.older = {n: set(self.L[n] or ()) for n in LISTS}, False
        shown = self.show(salt, new)
        return Result("not applied" if decision and not valid else "waits" if waits else "done", waits, shown)

    def adopt(self, about, edits):
        """An adoption (since 2026-12-23): one write, of the record. With another state or no record: nothing."""
        if self.record is None:
            return Result("not applied", {}, None)
        salt = self.record[0]
        for _ in range(3):
            entries = counts(self.record, self.digest())    # each time: nothing was written yet
            if "unbound" not in FAULTS and state(salt, self.R, self.L, entries) != about:
                return Result("not applied", {}, self.show(salt, entries))
            reach = self.reach(ADOPT, entries)
            if reach - set().union(*self.shown.get(about, ((), ()))):
                self.breaches.append("a decision reaches a rule the person was not shown")
            left = {n: settle(self.R[n], self.L[n], entries[n], ADOPT) for n in LISTS}
            if edits:
                before = self.digest()
                self.edit(*edits.pop(0))
                self.judge("an edit during a run", self.now(), self.by_person)
                if self.digest() != before:
                    continue
            new = {n: left[n][1] for n in LISTS}
            self.truth = self.outcome(self.L, ADOPT, reach, True)
            self.record = (salt, new, None)
            self.judge("a finished adoption", new, lambda *_: None)
            for n in LISTS:
                if not new[n].ours | new[n].seen <= self.ever[n]:
                    self.breaches.append("the record holds a rule that is only the person's")
            self.last, self.older = {n: set(self.L[n] or ()) for n in LISTS}, False
            waits = {n: set(left[n][2]) for n in LISTS if left[n][2]}
            return Result("waits" if waits else "done", waits, self.show(salt, new))
        return Result("changing", {}, None)

    def reach(self, decision, entries):
        if decision == ADOPT:
            return {(n, x) for n in LISTS for x in set(self.R[n] or ()) & set(self.L[n] or ()) if x not in entries[n].ours}
        if decision in (KEEP, DROP):
            return {(n, x) for n in LISTS for x in settle(self.R[n], self.L[n], entries[n])[2]}
        return set()

    def outcome(self, lists, decision, reach, real=False):
        """Who put what there, once these lists are the file's and the decision has taken effect."""
        says = {KEEP: "person", ADOPT: "ws"}.get(decision)
        out = {}
        for n in LISTS:
            out[n] = {}
            for x in lists[n] or ():
                out[n][x] = says if says and (n, x) in reach else self.truth[n].get(x, "ws")
                if real and says and (n, x) in reach:
                    self.declared[n, x] = says
                elif real and x not in self.truth[n]:
                    self.declared.pop((n, x), None)
        return out


# ------------------------------------------------------------------------------------------------------- written-out cases
def world(R="", L="", yours="", ask=None, R_ask=None):
    """`R`, `L`: the repository's and the file's `allow` list, a letter for each rule; `yours`: the ones a person put there."""
    lists = {"allow": list(L), "ask": None if ask is None else list(ask)}
    truth = {"allow": {x: "person" if x in yours else "ws" for x in L}, "ask": {x: "person" for x in ask or ""}}
    return World(random.Random(0), {"allow": list(R), "ask": None if R_ask is None else list(R_ask)}, lists, truth)


CASES = {}


def case(*faults):
    def keep(function):
        CASES[function.__name__] = (function, faults)
        return function
    return keep


@case("exact")
def a_list_equal_to_the_repositorys_is_not_claimed():
    w = world("XY", "XY", yours="X")
    first = w.run()
    w.repository("allow", "Y")
    then = w.run()
    return first.end == "done" and then.waits == {"allow": {"X"}} and "X" in w.L["allow"]


@case("subset")
def a_shorter_list_is_not_claimed():
    w = world("XY", "X", yours="X")
    w.run()
    w.repository("allow", "Y")
    return w.run().waits == {"allow": {"X"}} and w.record[1]["allow"].ours == {"Y"}


@case("no-pending")
def written_after_a_stop():
    w = world("Y", "Y")
    w.run()
    w.repository("allow", "XY")
    w.run(stop=1)
    w.person("allow", "add", "X")
    w.repository("allow", "Y")
    return w.run().waits == {"allow": {"X"}} and "X" in w.L["allow"]


@case("exact")
def a_first_run_stopped_after_the_settings():
    w = world("XY", "X", yours="X")
    w.run(stop=2)
    w.person("allow", "other")
    w.run()
    w.repository("allow", "Y")
    return w.run().waits == {"allow": {"X"}} and "X" in w.L["allow"]


@case("raw-base")
def written_again_after_a_stop_and_two_runs():
    w = world("Y", "Y", R_ask="M", ask="")
    w.repository("allow", "XY")
    w.run()                                                 # X is ours
    w.repository("allow", "Y")
    w.run(stop=2)
    w.person("allow", "add", "X")
    w.repository("ask", "MN")                               # the other list is written meanwhile
    one, two = w.run(), w.run()
    return one.waits == two.waits == {"allow": {"X"}} and "X" in w.L["allow"]


@case("raw-base")
def dropped_after_a_stop_and_two_runs():
    w = world("Y", "Y")
    w.run()
    w.repository("allow", "XY")
    w.run(stop=2)
    w.repository("allow", "Y")
    w.person("allow", "other")
    one, two = w.run(), w.run()
    return one.waits == two.waits == {"allow": {"X"}}


@case("unnamed")
def a_waiting_list_the_repository_stops_naming():
    w = world("XY", "XYP", yours="P")
    first = w.run()
    w.repository("allow", None)
    return first.waits == {"allow": {"P"}} and w.run().waits == {"allow": {"X", "Y", "P"}}


@case("stale-ours")
def written_again_while_its_list_waits():
    w = world("Z", "ZU", yours="U")                         # U: in the file, and nobody knows whose
    w.run()
    w.run(KEEP, w.compare())
    w.repository("allow", "ZUY")
    w.run()                                                 # Y is ours, U the person's and now the repository's too
    w.repository("allow", "Z")                              # both dropped: U is asked about, and the whole list waits, Y with it
    waits = w.run().waits
    w.person("allow", "delete", "Y")
    w.run()
    w.person("allow", "add", "Y")
    w.run(KEEP, w.compare())
    return waits == {"allow": {"U"}} and set(w.L["allow"]) == {"Z", "U", "Y"}


@case("lost-is-first")
def a_lost_record_is_not_a_first_run():
    w = world("Z", "Z", R_ask="Q", ask="")
    w.run()                                                 # Q in `ask` is ours
    w.lose_record()
    w.repository("ask", None)
    return w.run().waits == {"ask": {"Q"}}


@case("unbound")
def a_rule_that_came_after_the_question():
    w = world("Z", "ZUV", yours="V")
    w.person("allow", "delete", "V")
    asked = w.run()
    w.person("allow", "add", "V")                           # the list is not settled: V is unclear as well
    then = w.run(DROP, asked.state)
    fresh = w.run(DROP, then.state)
    return then.end == "not applied" and then.waits == {"allow": {"U", "V"}} and fresh.end == "done" and w.L["allow"] == ["Z"]


@case("unbound", "looked-once")
def a_rule_that_came_during_the_answer():
    w = world("Z", "ZU")
    asked = w.run()
    then = w.run(DROP, asked.state, edits=[("allow", "add", "V")])
    return then.end == "not applied" and then.waits == {"allow": {"U", "V"}} and set(w.L["allow"]) == {"Z", "U", "V"}


@case("unbound")
def a_record_lost_after_the_question():
    w = world("Z", "ZU")
    asked = w.run()
    w.lose_record()
    return w.run(DROP, asked.state).end == "not applied" and "U" in w.L["allow"]


@case("unbound")
def a_repository_that_changed_after_the_question():
    w = world("Z", "ZU")
    asked = w.run()
    w.repository("allow", "ZN")
    return w.run(DROP, asked.state).end == "not applied" and "U" in w.L["allow"]


@case()
def another_setting_does_not_undo_a_decision():
    w = world("Z", "ZU")
    asked = w.run()
    w.person("allow", "other")
    return w.run(DROP, asked.state, edits=[("allow", "other")]).end == "done" and w.L["allow"] == ["Z"]


@case()
def a_decision_stopped_before_the_settings_is_asked_for_again():
    w = world("Z", "ZU")
    asked = w.run()
    w.run(DROP, asked.state, stop=1)
    again = w.run()
    return again.waits == {"allow": {"U"}} and again.state == asked.state


@case()
def a_decision_stopped_after_the_settings_is_not():
    w = world("Z", "ZU")
    asked = w.run()
    w.run(KEEP, asked.state, stop=2)
    return w.run().end == "done" and "U" in w.L["allow"] and "U" not in w.record[1]["allow"].seen


@case()
def adoption_is_a_decision():
    w = world("XY", "XY")
    w.run()
    before = w.record[1]["allow"].ours
    w.run(ADOPT, w.compare())
    after = w.record[1]["allow"].ours
    w.repository("allow", "Y")
    return before == NONE and after == {"X", "Y"} and w.run().end == "done" and w.L["allow"] == ["Y"]


@case("unbound")
def adoption_does_not_reach_a_rule_that_came_later():
    w = world("XY", "X")
    w.repository("allow", "X")
    w.run()
    seen = w.compare()
    w.person("allow", "add", "N")
    w.repository("allow", "XN")
    return w.run(ADOPT, seen).end == "not applied" and w.record[1]["allow"].ours == NONE


@case("adopt-instead")
def adoption_forgets_no_rule_of_ours():
    w = world("XYU", "U", yours="U")
    w.run()                                                 # X and Y are ours, U was there
    w.repository("allow", "Y")
    asked = w.run()
    adopted = w.run(ADOPT, asked.state)                     # the list waits for U; X is certain, and waits with it
    w.run(KEEP, adopted.state)
    return asked.waits == adopted.waits == {"allow": {"U"}} and w.L["allow"] == ["Y", "U"]


@case("lost-is-first")
def a_second_switch_with_the_record_set_aside():
    w = world("Z", "Z", R_ask="Q", ask="Q")
    w.run()
    w.L, w.truth = {"allow": ["Z", "N"], "ask": ["Q", "M"]}, {"allow": {"Z": "ws", "N": "ws"}, "ask": {"Q": "ws", "M": "ws"}}
    w.lose_record()                                         # after a revert the old merge wrote N and M; the record is renamed
    w.repository("ask", None)                               # N, M and the `ask` list are dropped before the second switch
    return w.run().waits == {"allow": {"N"}, "ask": {"Q", "M"}}


# The residual cases: what the rule does where nobody can know. These describe, and no fault belongs to them.
@case()
def residual_1_ours_deleted_and_written_again():
    w = world("Y", "Y")
    w.run()
    w.repository("allow", "XY")
    w.run()
    w.person("allow", "delete", "X")
    w.person("allow", "add", "X")
    w.repository("allow", "Y")
    return w.run().end == "done" and w.L["allow"] == ["Y"] and w.gaps[AGAIN] == 1


@case()
def residual_1_after_two_stopped_runs():
    w = world("Y", "Y")
    w.run()
    w.repository("allow", "YX")
    w.run(stop=2)
    w.repository("allow", "YXZ")
    w.run(stop=2)                                           # it found that X is ours
    w.person("allow", "delete", "X")
    w.person("allow", "add", "X")                           # and no finished run has seen it gone
    w.repository("allow", "YZ")
    return w.run().end == "done" and w.L["allow"] == ["Y", "Z"] and w.gaps[AGAIN] == 1


@case()
def residual_2_there_before_the_record():
    w = world("XY", "XY", yours="X")                        # the same file as without `yours`: nothing tells them apart
    w.run()
    w.repository("allow", "Y")
    asked = w.run()                                         # so it is asked about, once
    w.run(DROP, asked.state)
    return asked.waits == {"allow": {"X"}} and w.L["allow"] == ["Y"]


@case()
def residual_3_an_older_record():
    w = world("Y", "Y")
    w.repository("allow", "XY")
    w.run()                                                 # X is ours
    old = w.record
    w.repository("allow", "Y")
    w.run()
    w.put_back_record(old)
    w.person("allow", "add", "X")
    w.run()
    removed = w.L["allow"] == ["Y"]
    old = w.record
    w.repository("allow", "YN")
    w.run()
    w.put_back_record(old)
    w.repository("allow", "Y")
    return removed and w.run().end == "done" and "N" in w.L["allow"] and w.gaps[OLDER] == 2


@case()
def residual_4_from_before_the_record():
    w = world("Z", "ZO")                                    # O: an old rule of ours
    saved = (copy.deepcopy(w.L), copy.deepcopy(w.truth), w.other)
    w.person("allow", "delete", "O")
    w.run()
    w.put_back_file(saved)
    kept = w.run().end == "done" and "O" in w.L["allow"]
    v = world("Z", "Z", R_ask="Q", ask="")
    v.run()
    v.lose_state()                                          # nothing shows that there was a record
    v.repository("ask", None)
    return kept and v.run().end == "done" and v.L["ask"] == ["Q"] and w.gaps[BEFORE] == v.gaps[BEFORE] == 1


def cases():
    bad = 0
    for name, (function, faults) in CASES.items():
        FAULTS.clear()
        right = function()
        found = []
        for fault in faults:
            FAULTS.add(fault)
            found.append((fault, not function()))
            FAULTS.clear()
        ok = right and all(seen for _, seen in found)
        bad += not ok
        print(f"{'ok ' if ok else 'BAD'} {name}" + "".join(f"; with '{fault}' it fails: {'yes' if seen else 'NO'}" for fault, seen in found))
    print(f"{len(CASES)} cases, {bad} bad")
    return 1 if bad else 0


# ----------------------------------------------------------------------------------------------------- generated histories
def start(rng):
    allow = rng.sample(NAMES, rng.randint(1, 3))
    lists = {"allow": list(allow), "ask": rng.choice([None, None, [], rng.sample(NAMES, 1)])}
    shape = rng.random()
    if shape < 0.25:
        lists["allow"] = allow[:-1]
    elif shape < 0.5:
        lists["allow"] = [*allow, rng.choice([x for x in NAMES if x not in allow])]
    truth = {"allow": {x: rng.choice(["ws", "ws", "person"]) for x in lists["allow"]}, "ask": {x: "person" for x in lists["ask"] or ()}}
    return World(rng, {"allow": allow, "ask": rng.choice([None, None, rng.sample(NAMES, 1)])}, lists, truth)


def step(w):
    rng = w.rng
    edit = lambda: (rng.choice(LISTS), rng.choice(["add", "add", "add", "delete", "delete", "reorder", "other"]), rng.choice(NAMES))
    decided = lambda: (rng.choice([KEEP, DROP, ADOPT]), w.states[-1] if rng.random() < 0.7 else rng.choice(w.states)) if w.states else (None, None)
    what = rng.choice(["repository"] * 4 + ["edit"] * 5 + ["run"] * 4 + ["stop"] * 3 + ["race"] * 2 + ["decide"] * 4 + ["decide, stopped", "decide, race", "decide, race",
                      "compare", "record lost", "record put back", "state lost", "file put back", "file lost", "gives up", "directory", "record during a run"])
    if what == "repository":
        name = rng.choice(LISTS)
        rules, how = w.R[name], rng.choice(["add", "add", "drop", "drop", "rename", "unname", "name"])
        free = [x for x in NAMES if x not in (rules or ())]
        if how == "unname":
            rules = None
        elif how == "name" and rules is None:
            rules = rng.sample(NAMES, rng.randint(0, 2))
        elif rules is not None:
            rules = list(rules)
            if how in ("drop", "rename") and rules:
                rules.remove(rng.choice(rules))
            if how in ("add", "rename") and free:
                rules.insert(rng.randint(0, len(rules)), rng.choice(free))
        w.repository(name, rules)
        what = f"repository {name} {how}"
    elif what == "edit":
        it = edit()
        w.person(*it)
        what = f"edit {it}"
    elif what == "run":
        w.run()
    elif what == "stop":
        w.run(stop=rng.choice([1, 2]))
    elif what == "race":
        w.run(stop=rng.choice([0, 0, 1, 2]), edits=[edit() for _ in range(rng.randint(1, 2))])
    elif what == "gives up":
        w.run(edits=[edit()] + [("allow", "other")] * 2)
    elif what.startswith("decide"):
        kind, about = decided()
        w.run(kind, about, stop=rng.choice([1, 2]) if "stopped" in what else 0, edits=[edit()] if "race" in what else [])
        what += f" {kind}"
    elif what == "compare":
        w.compare()
    elif what == "record lost":
        w.lose_record()
    elif what == "state lost":
        w.lose_state()
    elif what == "record put back" and any(w.records):
        w.put_back_record(rng.choice([r for r in w.records if r]))
    elif what == "file put back" and w.files:
        w.put_back_file(rng.choice(w.files))
    elif what == "file lost":
        w.put_back_file(({name: None for name in LISTS}, {name: {} for name in LISTS}, w.other))
    elif what == "directory":
        w.run(*decided(), swapped=True) if rng.random() < 0.5 else w.run(swapped=True)
    elif what == "record during a run" and any(w.records):
        w.run(older=rng.choice([r for r in w.records if r]))
    return what


def histories(count, first):
    found, met, shortest, applied = Counter(), Counter(), {}, 0
    for seed in range(first, first + count):
        rng = random.Random(seed)
        w = start(rng)
        past = []
        for _ in range(rng.randint(4, 18)):
            seen = f"R={w.R} L={w.L} other={w.other} record={w.record}"
            past.append((seen, step(w)))
            if w.breaches:
                break
        met.update(set(w.gaps))
        applied += bool(w.declared)
        if w.breaches:
            kind = w.breaches[0]
            found[kind] += 1
            if kind not in shortest or len(past) < len(shortest[kind][1]):
                shortest[kind] = (seed, past, f"R={w.R} L={w.L} truth={w.truth} record={w.record}")
    print(f"fault={sorted(FAULTS) or 'none'}; {count} histories from seed {first}: {sum(found.values())} read wrongly; {applied} with a decision in effect")
    for case_, number in sorted(met.items()):
        print(f"  met residual case {case_}: {number}")
    for kind, number in found.most_common():
        seed, past, end = shortest[kind]
        print(f"  WRONG {number} x {kind}; shortest: seed {seed}, {len(past)} steps")
        for seen, what in past:
            print(f"      {seen}\n    {what}")
        print(f"      {end}")
    return 1 if found else 0


if __name__ == "__main__":
    if sys.argv[1] == "cases":
        sys.exit(cases())
    FAULTS.update(sys.argv[4:])
    sys.exit(histories(int(sys.argv[2]), int(sys.argv[3])))
