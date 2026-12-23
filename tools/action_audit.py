"""Compare candidate writes with panel rules and independently replayed turns."""

from collections import Counter, defaultdict

from tools import action_model, constraints, demands, panel, turns as composition


def facts(changes, side="after"):
    """Expand a native object mask into individual equalities."""
    for change in changes:
        obj, field, mask = (change[k] for k in ("object", "field", "mask"))
        if field == 4:
            yield obj, "parent", change[side]
        elif 0 <= field < 4:
            while mask:
                bit = mask & -mask
                yield obj, 8 * field + 8 - bit.bit_length(), int(
                    bool(change[side] & bit)
                )
                mask ^= bit


def replay(args, rules, commands, seed):
    """Sample pre-state guards before each uniquely aligned command."""
    turns = panel.replay_trace(args.solver, args.story, seed, commands)
    positions = {t: i for i, t in constraints.positions(rules, commands).items()}
    initial = demands.initial(args.story, turns)
    state = set(
        facts(
            {"object": o, "field": f, "mask": m, "after": v}
            for (o, f, m), v in initial.items()
        )
    )
    for turn, row in enumerate(turns[1:]):
        changes = list(panel.changes(row))
        after = set(facts(changes))
        if turn in positions:
            yield positions[turn], state, after, row
        state.difference_update(facts(changes, "before"))
        state.update(after)


def predictions(compiled, rules):
    """Only command text and explicit actor locations enter grounding."""
    return {
        r["id"]: list(action_model.predict(compiled, r["cmd"], r["locations"]))
        for r in rules
    }


def movement(rows):
    """Select the entire class of uniquely grounded unconditional exits."""
    if len(rows) == 1 and rows[0]["direction"] is not None and rows[0]["writes"]:
        write = rows[0]["writes"][0]
        if not write["redirects"]:
            return write
    return None


def _travel(counts, rule, choices, predicted, expected):
    travel = movement(choices)
    counts["static"] += bool(travel)
    counts["static_exact"] += bool(
        travel
        and predicted == expected
        and rule["duration"] == 1
        and not rule["arrival"]
    )
    if rule["arrival"]:
        counts["timed"] += 1
        arrivals = [c["arrival"] for c in choices if c["arrival"]]
        counts["timed_match"] += any(
            [a["actor"], a["room"]] == rule["arrival"]
            and a["duration"] == rule["duration"]
            for a in arrivals
        )


def _inventory(rules, rows, counts, report):
    writers = defaultdict(set)
    readers = defaultdict(set)
    for rule in rules:
        i = rule["id"]
        choices = rows[i]
        counts["rules"] += 1
        counts["parsed"] += bool(choices)
        counts["unique"] += len(choices) == 1
        writes = [w for c in choices for w in c["writes"]]
        predicted = {tuple(w["effect"]) for w in writes}
        expected = set(facts(rule["changes"]))
        guards = {tuple(g) for w in writes for g in w["guards"]}
        counts["expected"] += len(expected)
        counts["covered"] += len(predicted & expected)
        counts["predicted"] += len(predicted)
        counts["guarded"] += bool(guards)
        counts["partial"] += any(w.get("skipped_guards") for w in writes)
        for fact in predicted:
            writers[fact].add(i)
        for fact in guards:
            readers[fact].add(i)
        _travel(counts, rule, choices, predicted, expected)
        report[i] = {
            "candidates": choices,
            "missing": sorted(expected - predicted, key=str),
        }
    return writers, readers


def _check(turns, rows, counts, report):
    for i, state, actual, turn in turns:
        report[i]["chains"] = composition.compare(turn, actual, counts)
        report[i]["counters"] = list(composition.counter_writes(turn))
        counts["counter_turns"] += bool(report[i]["counters"])
        composition.score(rows[i], state, actual, counts, report[i])
        counts["aligned"] += 1
        observed = set()
        enabled = set()
        for choice in rows[i]:
            for write in choice["writes"]:
                fact = tuple(write["effect"])
                observed.add(fact)
                if all(tuple(g) in state for g in write["guards"]):
                    enabled.add(fact)
        counts["vm_predicted"] += len(observed)
        counts["vm_changed"] += len(observed & actual)
        counts["vm_enabled"] += len(enabled)
        counts["vm_enabled_changed"] += len(enabled & actual)
        report[i].update(
            changed=sorted(actual & observed, key=str), enabled=sorted(enabled, key=str)
        )


def audit(args, rules, rows, commands, seed):
    """Keep existential coverage, replay agreement and unsupported effects distinct."""
    counts = Counter()
    report = {}
    writers, readers = _inventory(rules, rows, counts, report)
    _check(replay(args, rules, commands, seed), rows, counts, report)
    _links(
        constraints.Reachability(constraints.graph(rules)),
        writers,
        readers,
        counts,
        report,
    )
    return {"counts": dict(counts), "rules": report}


def _links(order, writers, readers, counts, report):
    for fact, users in readers.items():
        for user in users:
            possible = writers[fact] - {user}
            if len(possible) == 1:
                writer = possible.pop()
                counts["links"] += 1
                supported = bool(order.rows[writer] & order.bit[user])
                counts["ordered"] += supported
                report[user].setdefault("links", []).append([writer, fact, supported])


def source_diagnostics(source, rows):
    """Group source diagnostics by candidate handler or helper, after prediction."""
    owners = {c["routine"] for choices in rows.values() for c in choices}
    owners.update(
        w["owner"]
        for choices in rows.values()
        for c in choices
        for w in c["writes"] + c["overrides"]
        if "owner" in w
    )
    owners.discard(None)
    names = {name: pc for name, pc in source["bindings"].items() if pc in owners}
    groups = defaultdict(list)
    for site in source["sites"]:
        if site["routine"] in names:
            groups[names[site["routine"]]].append(site)
    return {
        "summary": source["summary"],
        "layout_issue": source["layout_issue"],
        "routines": names,
        "sites": groups,
        "unmapped": sorted(owners - set(names.values())),
    }
