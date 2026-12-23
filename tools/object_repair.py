"""Schedule an IR producer between a field writer and a blocked consumer."""

from tools import constraints, demands, panel, producers


def prior_parents(rules, past, user):
    """Project parent updates from mandatory predecessors in dependency order."""
    parents = {}
    for i in past.nodes:
        if past.rows[user] & past.bit[i]:
            for e in rules[i]["changes"]:
                if e["field"] == 4:
                    parents[e["object"]] = e["after"]
    return parents


def location(rules, past, boot, effect, user):
    """Resolve the needed object's enclosing room before the consumer."""
    actors = {a for r in rules for a, _ in r["locations"]}
    locations = dict(rules[user]["locations"])
    if not locations:
        return None
    actor = next(iter(locations))
    obj = effect["object"]
    if effect["field"] == 4:
        src, dst = effect["before"], effect["after"]
        if dst in actors:
            actor, obj = dst, src
        elif src in actors:
            actor, obj = src, dst
        else:
            return None
    rooms = {room for r in rules for a, room in r["locations"] if a == actor}
    parents = prior_parents(rules, past, user)
    seen = set()
    while obj and obj not in seen:
        if obj in rooms:
            return actor, obj
        if obj == actor and actor in locations:
            return actor, locations[actor]
        seen.add(obj)
        obj = parents.get(obj, boot.get((obj, 4, 255)))
    return None


def insert(model, order, past, proposal):
    """Require the producer before the final departure from its usable room."""
    rules = model["rules"]
    move, writer, user = proposal
    index = len(rules)
    if writer is not None:
        order.add_edge(writer, index)
    order.add_edge(index, user)
    ((actor, room),) = move["locations"]
    for i in reversed(past.nodes):
        if not past.rows[user] & past.bit[i]:
            continue
        if writer is not None and not past.rows[i] & past.bit[writer]:
            continue
        rule = rules[i]
        if [actor, room] in rule["locations"] and any(
            e["object"] == actor and e["field"] == 4 for e in rule["changes"]
        ):
            order.add_edge(index, i)
            break
    return constraints.Reachability(order).project(
        dict(model, rules=[*rules, dict(move, id=index)])
    )


def recover(model, boot, blocked, story, ir):
    """Ground only discontinuities observed at a failed native guard."""
    order = constraints.graph(model["rules"])
    past = constraints.Reachability(order.reverse(copy=False))
    proposal = None
    report = {"demands": 0, "blocked": 0, "located": 0, "grounded": 0}
    for effect, previous, user in demands.detect(model, boot):
        report["demands"] += 1
        if not any(
            i == user
            and obj == effect["object"]
            and field == effect["field"]
            and mismatch & effect["mask"]
            for i, obj, field, mismatch in blocked
        ):
            continue
        report["blocked"] += 1
        place = location(model["rules"], past, boot, effect, user)
        if not place:
            continue
        report["located"] += 1
        for cmd in producers.commands(story, ir, *place, effect):
            move = panel.action(cmd, [list(place)], [effect])
            report["grounded"] += 1
            proposal = move, previous, user
    if report["grounded"] != 1:
        return None, report
    report.update(producer=proposal[0], consumer=proposal[2])
    return insert(model, order, past, proposal), report
