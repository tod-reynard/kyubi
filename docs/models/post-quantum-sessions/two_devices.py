#!/usr/bin/env python3
# SPDX-FileCopyrightText: 2027 The Kyubi contributors
# SPDX-License-Identifier: GPL-3.0-or-later
"""Two honest devices and a homeserver that delays, reorders, drops and
damages their messages: every state they can reach, within small bounds.

It asks whether the two can get stuck on different sessions, and whether the
homeserver can make one of them ask its user without a cause. The rules of
`step` are those of `kyubi_core::pq_session` in short, without the shared
secret and the hour between two touches. Arguments are names of scenarios;
without any all of them run, which takes some minutes and 4 GB.
"""
import sys
from collections import deque
from typing import NamedTuple, Optional

MAX_TRIES, MAX_MISSED = 2, 2  # 4 and 3 in the core


class Pair(NamedTuple):
    greeted: bool = False
    session: Optional[tuple] = None  # (number, offerer)
    lost: str = "No"
    offer: Optional[int] = None
    answer: Optional[tuple] = None
    mine: int = 0
    theirs: int = 0
    tries: int = 0
    missed: int = 0
    outside: bool = False
    plain: bool = False


def heard(p, via):
    if p.session is None:
        return True
    return {"No": via == "used", "Asked": False, "Agreed": via == "other"}[p.lost]


def offer(p, now):
    if p.plain or p.tries >= MAX_TRIES:
        return p._replace(offer=None), None
    number = max(now, p.mine + 1)
    way = "used" if p.session and p.lost == "No" else "other"
    return p._replace(offer=number, mine=number, tries=p.tries + 1), ("Offer", number, way)


def start_over(p, now, by_itself):
    if by_itself:
        return offer(p._replace(lost="Agreed", offer=None, tries=0, missed=0), now)
    return p._replace(lost="Asked", offer=None, missed=0), ("Ask",)


def used(p, session):
    return Pair(greeted=True, session=session, mine=p.mine, theirs=p.theirs)


def step(p, me, kind, *a, by_itself=False):
    """One step: the pair after it, and what the device does then."""
    nothing = (p, None)
    if kind == "Hello":
        (now,) = a
        if p.session and p.lost != "Agreed":
            return nothing
        q = p._replace(greeted=True, tries=0, missed=0)
        return offer(q, now) if p.offer is None else (q, None)
    if kind == "Due":
        (now,) = a
        return offer(p, now) if p.greeted and p.lost != "Asked" else nothing
    if kind == "Offer":
        via, number, peer_first = a
        if not heard(p, via):
            return nothing
        if p.answer and p.answer[0] == number:
            return p, ("Answer", number, via)
        if p.plain or number <= p.theirs or (p.offer is not None and not peer_first):
            return nothing
        q = p._replace(greeted=True, offer=None, answer=(number, 1 - me), theirs=number,
                       outside=bool(p.session) and via == "other")
        return q, ("Answer", number, via)
    if kind == "Answer":
        via, number = a
        if heard(p, via) and p.offer == number:
            return used(p, (number, me)), ("Touch",)
        return nothing
    if kind == "Finish":
        return used(p, p.answer), None
    if kind == "Read":
        q = p._replace(lost="No", tries=0, missed=0, outside=False,
                       answer=None if p.outside else p.answer)
        return (q if p.lost == "No" else q._replace(offer=None)), None
    if kind == "Elsewhere":
        return p, (("Touch",) if p.session and p.lost == "No" else None)
    if kind == "Unreadable":
        (now,) = a
        if p.lost == "Asked":
            return nothing
        if not (p.session or p.answer or p.greeted):
            return (p._replace(missed=p.missed + 1), ("SayLost",)) if p.missed < MAX_MISSED else nothing
        if p.lost == "Agreed" or not (p.session or p.answer):
            return p, ("SayLost",)
        if p.missed < MAX_MISSED:
            return p._replace(missed=p.missed + 1), ("Touch",)
        if p.session:
            return start_over(p, now, by_itself)
        return p, ("SayLost",)
    if kind == "Lost":
        (now,) = a
        if p.session and p.lost == "No":
            return start_over(p, now, by_itself)
        return nothing
    if kind == "StartAgain":
        (now,) = a
        if p.lost == "Asked":
            return offer(p._replace(lost="Agreed", tries=0), now)
        return nothing
    if kind == "GoOnWithout":
        return Pair(greeted=p.greeted, mine=p.mine, theirs=p.theirs, plain=True), None
    if kind == "TryAgain":
        (now,) = a
        return offer(p._replace(tries=0, plain=False), now) if p.greeted and p.lost != "Asked" else nothing
    raise ValueError(kind)


class Device(NamedTuple):
    pair: Pair = Pair()
    earlier: frozenset = frozenset()  # kept for reading


class World(NamedTuple):
    devices: tuple
    net: frozenset  # (to, session or "classical", what, number)
    now: int
    asked: bool = False
    damage: int = 0  # how many more messages may be damaged


def act(w, x, kind, *a, unread=None, came=None, by_itself=False):
    d = w.devices[x]
    p, does = step(d.pair, x, kind, *a, by_itself=by_itself)
    earlier = d.earlier
    if d.pair.session and p.session != d.pair.session:
        earlier |= {d.pair.session}
    net, asked, y = set(w.net), w.asked, 1 - x
    way = p.session if p.session and p.lost == "No" else "classical"
    match does:
        case ("Offer", number, _):
            net.add((y, way, "offer", number))
        case ("Answer", number, _):
            net.add((y, came, "answer", number))
        case ("Touch",):
            net.add((y, way, "touch", None))
        case ("SayLost",):
            net.add((y, "classical", "lost", unread))
        case ("Ask",):
            asked = True
    devices = list(w.devices)
    devices[x] = Device(p, earlier)
    now = max(w.now, p.mine + 1) if does and does[0] == "Offer" else w.now
    return World(tuple(devices), frozenset(net), now, asked, w.damage)


def deliver(w, m, by_itself=False, damaged=False):
    x, session, what, number = m
    w = w._replace(net=w.net - {m})
    d = w.devices[x]
    known = session == "classical" or session in d.earlier | {d.pair.session, d.pair.answer}
    if damaged or not known:
        return act(w, x, "Unreadable", w.now, unread=session, by_itself=by_itself)
    if session == d.pair.session:
        w = act(w, x, "Read")
    elif session == d.pair.answer:
        w = act(w, x, "Finish")
    else:
        w = act(w, x, "Elsewhere")
    p = w.devices[x].pair
    via = "used" if session == p.session else "other"
    if what == "hello":
        return act(w, x, "Hello", w.now)
    if what == "offer":
        return act(w, x, "Offer", via, number, x == 1, came=session)
    if what == "answer":
        return act(w, x, "Answer", via, number)
    if what == "lost" and number == p.session:
        return act(w, x, "Lost", w.now, by_itself=by_itself)
    return w


def moves(w, last, rules):
    by_itself = "by itself" in rules
    for m in w.net:
        yield ("deliver", m), deliver(w, m, by_itself)
        if "drop" in rules and m[2] != "hello":
            yield ("drop", m), w._replace(net=w.net - {m})
        if m[1] != "classical" and w.damage:
            yield ("damage", m), deliver(w, m, by_itself, damaged=True)._replace(damage=w.damage - 1)
    for x in (0, 1):
        p = w.devices[x].pair
        if w.now <= last or p.tries >= MAX_TRIES:
            yield ("due", x), act(w, x, "Due", w.now)
        if "without" in rules and x == 0:
            if p.plain and w.now <= last:
                yield ("try again", x), act(w, x, "TryAgain", w.now)
            elif p.session and w.now == 2:
                yield ("go on without", x), act(w, x, "GoOnWithout")
        if "yes" in rules and w.now <= last:
            yield ("start again", x), act(w, x, "StartAgain", w.now)
        if p.session and p.lost == "No":
            yield ("key", x), w._replace(net=w.net | {(1 - x, p.session, "key", None)})
        elif "chat" in rules and p.session is None:
            yield ("key", x), w._replace(net=w.net | {(1 - x, "classical", "key", None)})


def agreed(w):
    a, b = (d.pair for d in w.devices)
    return bool(a.session) and a.session == b.session and a.lost == b.lost == "No"


def explore(start, last, rules):
    seen, before, queue = {start: None}, {}, deque([start])
    while queue:
        w = queue.popleft()
        for label, n in moves(w, last, rules):
            if n == w:
                continue
            before.setdefault(n, []).append(w)
            if n not in seen:
                seen[n] = (w, label)
                queue.append(n)
    good = {w for w in seen if agreed(w)}
    queue = deque(good)
    while queue:
        for p in before.get(queue.popleft(), ()):
            if p not in good:
                good.add(p)
                queue.append(p)
    return seen, good


def trace(seen, w):
    out = []
    while seen[w]:
        w, label = seen[w]
        out.append(label)
    return out[::-1]


S = (1, 0)
IN_USE = Device(used(Pair(mine=1, theirs=1), S))
NEW = Device()
EMPTY = frozenset()
HELLO = frozenset({(0, "classical", "hello", None)})
HELLOS = frozenset({(0, "classical", "hello", None), (1, "classical", "hello", None)})
# name, start, last number of an offer, rules, whether a question may come
SCENARIOS = [
    ("first upgrade", World((NEW, NEW), HELLOS, 1), 3, {"drop", "chat"}, False),
    ("repeat", World((IN_USE, IN_USE), EMPTY, 2), 4, {"drop"}, False),
    ("damaged messages", World((IN_USE, IN_USE), EMPTY, 2, damage=4), 3, {"yes"}, True),
    ("two damaged messages", World((IN_USE, IN_USE), EMPTY, 2, damage=2), 3, set(), False),
    ("one lost everything", World((IN_USE, NEW), HELLO, 2), 4, {"yes"}, True),
    ("one came back from an older copy",
     World((Device(used(Pair(mine=3, theirs=1), (3, 0))), IN_USE), EMPTY, 4), 6, {"yes"}, True),
    ("one lost everything, and the setting agrees", World((IN_USE, NEW), HELLO, 2), 4,
     {"by itself"}, False),
    ("one goes on without, and takes it back", World((IN_USE, IN_USE), EMPTY, 2), 4, {"without"}, False),
]


def main():
    wrong = 0
    only = sys.argv[1:]
    for name, start, last, rules, may_ask in SCENARIOS:
        if only and name not in only:
            continue
        seen, good = explore(start, last, rules)
        asked = [w for w in seen if w.asked]
        stuck = [w for w in seen if w not in good and w.now <= last - 2]
        ok = not stuck and (may_ask or not asked)
        wrong += not ok
        print(f"{'ok' if ok else 'WRONG'}  {name}: {len(seen)} states, asked in {len(asked)}, stuck in {len(stuck)}", flush=True)
        for bad in (stuck, [] if may_ask else asked):
            if bad:
                w = min(bad, key=lambda w: len(trace(seen, w)))
                print(*trace(seen, w), *w.devices, w.net, sep="\n    ")
    return wrong


if __name__ == "__main__":
    sys.exit(main())
