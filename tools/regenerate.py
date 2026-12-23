"""Regress missing operator demands from surviving guards and terminal parents."""

from collections import Counter, defaultdict

import networkx as nx

from tools import action_audit, constraints, demands, object_repair, panel, producers


def parent_goals(goal, names, actors):
    """Resolve parent targets while excluding duplicate inactive actor names."""
    if not goal.startswith("in="):
        return

    def resolve(name):
        matches = {
            int(k) for k, v in names.items() if v.lower() == name.strip().lower()
        }
        if len(matches) > 1 and matches & actors:
            matches &= actors
        if len(matches) != 1:
            matches = {i for i in matches if names[str(i)] == name.strip()}
        return next(iter(matches)) if len(matches) == 1 else None

    for pair in goal[3:].split(";"):
        if ":" in pair:
            child, parent = map(resolve, pair.split(":", 1))
            if child and parent:
                yield child, parent


def _template(site, field, value, actor, room):
    if site["object"] != "direct":
        return False
    if field == "parent":
        role = "actor" if value == actor else "room" if value == room else "indirect"
        return site["op"] == "move" and (
            site["value"] == role or (value == actor == site["value"])
        )
    return (
        site["value"] == field
        and site["op"] == ("set_attribute" if value else "clear_attribute")
        and ["direct", field, 1 - value] in site["guards"]
    )


def _forms(schema, effect, actor, room):
    ((_, field, value),) = action_audit.facts([effect])
    arity = 2 if field == "parent" and value not in (actor, room) else 1
    for form in schema["forms"]:
        if form["arity"] != arity:
            continue
        sites = schema["handlers"][str(form["routine"])]
        if any(_template(s, field, value, actor, room) for s in sites):
            for t in form["templates"]:
                text = t["template"]
                if text and "<direct>" in text and (arity == 1 or "<indirect>" in text):
                    yield text


def _exchange(schema, lexicon, carried, effect):
    """Ground a two-object swap only with an independently supplied replacement."""
    _, nouns, adjs = lexicon
    obj = effect["object"]
    for part, old, src, forms in schema["exchanges"]:
        if old != obj or src != effect["before"] or part not in carried:
            continue
        shared = set(nouns.get(obj, ())) & set(nouns.get(part, ()))
        if len(shared) != 1 or not adjs.get(obj) or not adjs.get(part):
            continue
        noun = shared.pop()
        for text in forms:
            cmd = text.replace("<direct>", adjs[obj][0] + " " + noun).replace(
                "<indirect>", adjs[part][0] + " " + noun
            )
            yield cmd, part, carried[part]


def _parent(obj, before, after):
    return {"object": obj, "field": 4, "mask": 255, "before": before, "after": after}


def _swap(context, place, effect, prefix):
    schema, lexicon, rules = context
    actor = place[0]
    carried = defaultdict(list)
    for rule in rules:
        for change in rule["changes"]:
            if change["field"] == 4 and change["after"] == actor:
                carried[change["object"]].append(rule["id"])
    swaps = list(_exchange(schema, lexicon, carried, effect))
    if len(swaps) == 1 and len(swaps[0][2]) == 1:
        cmd, part, deps = swaps[0]
        return (
            panel.action(
                prefix + cmd,
                [list(place)],
                [effect, _parent(part, actor, effect["before"])],
            ),
            deps,
        )
    return None


def ground(context, place, effect):
    """Return a fresh action and prerequisites for an independently demanded fact."""
    schema, lexicon, _ = context
    actor, room = place
    name = schema["objects"][str(actor)].lower()
    prefix = name + "," if name in lexicon[1].get(actor, ()) else ""
    if effect["field"] == 4 and effect["after"] == actor:
        if swap := _swap(context, place, effect, prefix):
            return swap
    obj = producers.object_phrase(lexicon, effect["object"], actor, room)
    if not obj:
        return None
    options = set(_forms(schema, effect, actor, room))
    if not options:
        return None
    text = min(options, key=lambda s: (len(s.split()), len(s), s)).replace(
        "<direct>", obj
    )
    if "<indirect>" in text:
        target = producers.object_phrase(lexicon, effect["after"], actor, room)
        if not target:
            return None
        text = text.replace("<indirect>", target)
    return panel.action(prefix + text, [list(place)], [effect]), []


def _terminal(model, boot, goal, names):
    rules = model["rules"]
    rooms = defaultdict(set)
    for r in rules:
        for actor, room in r["locations"]:
            rooms[actor].add(room)
        if r["arrival"]:
            a, room = r["arrival"]
            rooms[a].add(room)
    for obj, dest in parent_goals(goal, names, rooms.keys()):
        src = boot.get((obj, 4, 255))
        if (
            dest not in rooms
            or not src
            or src == dest
            or any(
                e["field"] == 4 and e["object"] == obj and e["after"] == dest
                for r in rules
                for e in r["changes"]
            )
        ):
            continue
        room = src
        seen = set()
        while room and room not in rooms[dest] and room not in seen:
            seen.add(room)
            room = boot.get((room, 4, 255))
        if room in rooms[dest]:
            yield _parent(obj, src, dest), (dest, room)


def _requests(model, boot, goal, names):
    rules = model["rules"]
    past = constraints.Reachability(constraints.graph(rules).reverse(copy=False))
    for effect, previous, user in demands.detect(model, boot):
        place = object_repair.location(rules, past, boot, effect, user)
        yield effect, place, previous, user
    for effect, place in _terminal(model, boot, goal, names):
        yield effect, place, None, None


def _attach(order, rules, move, deps, user):
    """Locate a producer in a visit using forced entry and departure bounds."""
    ((actor, room),) = move["locations"]
    entries = []
    exits = []
    for rule in rules:
        i = rule["id"]
        if rule["arrival"] == [actor, room]:
            entries.append(i)
        for e in rule["changes"]:
            if e["field"] == 4 and e["object"] == actor:
                if e["after"] == room and not rule["arrival"]:
                    entries.append(i)
                if e["before"] == room:
                    exits.append(i)
    index = len(rules)
    if len(entries) == 1 and entries[0] != user:
        deps = [*deps, entries[0]]
    after = [] if user is None else [user]
    if len(exits) == 1 and exits[0] not in deps:
        after.append(exits[0])
    order.add_node(index)
    order.add_edges_from((p, index) for p in deps)
    order.add_edges_from((index, q) for q in after)
    if not nx.is_directed_acyclic_graph(order):
        order.remove_node(index)
        return False
    rules.append(dict(move, id=index))
    return True


def recover(model, boot, goal, story, schema):
    """Use no withheld IDs, slot counts, traces or class labels."""
    lexicon = producers.object_vocabulary(
        story.read_bytes(), tuple(schema["objects"].items())
    )
    rules = model["rules"].copy()
    order = constraints.graph(rules)
    stats = Counter()
    for effect, place, previous, user in _requests(
        model, boot, goal, schema["objects"]
    ):
        stats["terminal" if user is None else "guard"] += 1
        if not place:
            stats["unlocated"] += 1
            continue
        proposal = ground((schema, lexicon, model["rules"]), place, effect)
        if not proposal:
            stats["ungrounded"] += 1
            continue
        deps = proposal[1] if previous is None else [*proposal[1], previous]
        if _attach(order, rules, proposal[0], deps, user):
            stats["inserted"] += 1
        else:
            stats["cycle"] += 1
    return constraints.Reachability(order).project(dict(model, rules=rules)), dict(
        stats
    )
