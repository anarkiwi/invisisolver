"""Ground unary object effects and directional exits using static grammar evidence."""

from collections import defaultdict

from tools import action_model, action_sites, invert


def actors(report, roles, sites):
    """Collect literal actor assignments and literal recipients of GET."""
    for key, role in roles.items():
        if role == "actor":
            yield from report["fields"][key].get("assigned", ())
    for form in report["grammar"]["forms"]:
        if any(t["template"] == "get <direct>" for t in form["templates"]):
            for site in sites[form["routine"]]:
                if (
                    site["op"] == "move"
                    and site["object"] == "direct"
                    and isinstance(site["value"], int)
                ):
                    yield site["value"]


def moves(report, players):
    """Use decoded room adjacency, recording door checks as unresolved."""
    for form in report["grammar"]["forms"]:
        if not any(t["template"] == "go <direct>" for t in form["templates"]):
            continue
        for row in report["exits"]:
            if not row.get("to") or str(row["to"]) not in report["objects"]:
                continue
            field = row["field"]
            direction = int(field.split(":")[2])
            for actor in players:
                key = f"parent:{actor}"
                guards = [[key, [row["object"]], True]]
                if "condition" in row:
                    guards.append([row["condition"], [0], False])
                yield {
                    "routine": form["routine"],
                    "pc": None,
                    "exit": field,
                    "effects": {key: row["to"]},
                    "guards": guards,
                    "params": [["direct", [direction], True], ["actor", [actor], True]],
                    "actions": [form["action"]],
                    "gaps": [field] if "door" in row else [],
                }


def instances(site, players, nouns):
    """Share each command variable across every guard and assignment."""
    terms = set(invert.pattern(site))
    for guard in site["guards"]:
        terms.update(guard)
    variables = terms.intersection(("direct", "indirect", "room"))
    if "room" in variables or len(variables) > 1:
        return
    role = next(iter(variables), None)
    for actor in players if "actor" in terms else [None]:
        for obj in nouns if role else [None]:
            args = {role: obj} if role else {}
            if actor:
                args["actor"] = actor
            if args and (write := action_model.ground(site, args)):
                yield args, write


def ground(report, roles, nouns):
    """Retain helper call context when lifting grammar-local schemas."""
    sites = action_sites.compile_sites(report)
    players = sorted(
        set(actors(report, roles, sites)) & set(map(int, report["objects"]))
    )
    yield from moves(report, players)
    actions = defaultdict(set)
    for form in report["grammar"]["forms"]:
        actions[form["routine"]].add(form["action"])
    for root, group in sites.items():
        for site in group:
            for params, write in instances(site, players, nouns):
                obj, slot, value = write["effect"]
                yield {
                    "routine": site["owner"],
                    "pc": site["pc"],
                    "effects": {invert.field(obj, slot): value},
                    "guards": [
                        [invert.field(o, f), [v], True] for o, f, v in write["guards"]
                    ],
                    "params": [[k, [v], True] for k, v in params.items()],
                    "actions": sorted(actions[root]),
                    "gaps": site["skipped_guards"],
                }
