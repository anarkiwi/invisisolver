"""Bidirectional fixed point over guarded, delete-relaxed IR transitions."""

from collections import defaultdict, deque
from dataclasses import asdict, dataclass
import json

from tools import action_sites, model, panel, victory_slice


@dataclass(frozen=True, order=True)
class Fact:
    """Membership or exclusion in a finite set of field values."""

    field: str
    values: tuple = (1,)
    exclude: bool = False

    def accepts(self, value):
        """Test one concrete value."""
        return (value in self.values) != self.exclude


@dataclass(frozen=True)
class Rule:
    """One possible producer, requiring every condition simultaneously."""

    site: str
    needs: frozenset
    gaps: tuple = ()


def conflicts(needs):
    """Detect empty intersections for constraints on the same field."""
    groups = defaultdict(list)
    for fact in needs:
        if fact.field != "scope":
            groups[fact.field].append(fact)
    for field, group in groups.items():
        choices = next((p.values for p in group if not p.exclude), None)
        if choices is not None and not any(
            all(p.accepts(v) for p in group) for v in choices
        ):
            yield field


def _index(producers):
    waiting = defaultdict(list)
    missing = {}
    blocked = {}
    seeds = set()
    for effect, rules in producers.items():
        for rule in set(rules):
            key = (effect, rule)
            clash = tuple(conflicts(rule.needs))
            if rule.gaps or clash:
                blocked[key] = clash
            elif not rule.needs:
                seeds.add(effect)
            else:
                missing[key] = len(rule.needs)
                for condition in rule.needs:
                    waiting[condition].append(key)
    return seeds, waiting, missing, blocked


def propagate(producers, initial, goal):
    """Layered AND/OR reachability and reverse relevance with unit site costs."""
    seeds, waiting, missing, blocked = _index(producers)
    forward = set(initial)
    back = {goal}
    cost = {}
    distance = {}
    history = []
    while forward or back or seeds:
        cost.update(dict.fromkeys(forward, len(history)))
        distance.update(dict.fromkeys(back, len(history)))
        history.append(
            {
                "pass": len(history),
                "forward": len(cost),
                "backward": len(distance),
                "joined": len(cost.keys() & distance.keys()),
            }
        )
        ready = seeds
        seeds = set()
        for fact in forward:
            for key in waiting[fact]:
                missing[key] -= 1
                if not missing[key]:
                    ready.add(key[0])
        forward = ready - cost.keys()
        back = {
            p
            for fact in back
            for rule in producers.get(fact, ())
            for p in rule.needs
            if p not in distance
        }
    return cost, distance, history, blocked


def _binding(read):
    return Fact(
        read["field"],
        tuple(sorted(set(read.get("in", read.get("not_in", ()))))),
        "not_in" in read,
    )


def _scope(objects):
    return Fact("scope", tuple(sorted(set(objects))))


def _open_bit(ir):
    sites = action_sites.compile_sites(ir)
    bits = {
        e["value"]
        for form in ir["grammar"]["forms"]
        if any(t["template"] == "open <direct>" for t in form["templates"])
        for e in sites[form["routine"]]
        if e["op"] == "set_attribute"
        and e["object"] == "direct"
        and ["direct", e["value"], 0] in e["guards"]
    }
    return next(iter(bits)) if len(bits) == 1 else None


class Compiler:
    """Expand each requested guard once, including alternate producers."""

    def __init__(self, analysis, ir, state):
        self.analysis = analysis
        self.state = state
        self.rooms = set()
        self.open_bit = _open_bit(ir)
        self.routes = defaultdict(list)
        for row in model.exits(analysis.fields, ir["grammar"]["directions"]):
            self.rooms.add(row["object"])
            if "to" in row:
                self.rooms.add(row["to"])
                self.routes[row["to"]].append(row)
            elif "routine" in row:
                for site, value in analysis.writers.get(f"return:{row['routine']}", ()):
                    if value.get("word", 0) > 1:
                        self.rooms.add(value["word"])
                        self.routes[value["word"]].append(dict(row, site=site))

    def guards(self, key):
        """Keep complex conditions as open obligations, never true by default."""
        node = self.analysis.describe(key)
        needs = set()
        owners = [
            int(label.split(":")[1])
            for label in node["roots"]
            if label.startswith("property:")
        ]
        if owners and len(owners) == len(node["roots"]):
            needs.add(_scope(owners))
        gaps = []
        for guard in node["guards"]:
            tested = [r for r in guard["reads"] if "in" in r or "not_in" in r]
            if len(tested) != 1:
                gaps.append(f"predicate:{guard['pc']}")
                continue
            read = tested[0]
            fact = _binding(read)
            if read.get("role"):
                if not fact.exclude and read["role"] != "action":
                    needs.add(_scope(fact.values))
                if (
                    read["role"] == "action"
                    and not fact.exclude
                    and not any(read["templates"].values())
                ):
                    gaps.append(f"action:{guard['pc']}")
            elif "call_site" in read:
                needs.add(
                    Fact(
                        f"return:{2*self.analysis.sites[read['call_site']][1]['args'][0]['word']}",
                        fact.values,
                        fact.exclude,
                    )
                )
            elif fact.field in self.state:
                needs.add(fact)
            else:
                gaps.append(f"unbound:{guard['pc']}:{fact.field}")
        return needs, gaps

    def access(self, obj):
        """Reach a room by an exit or an object through its initial enclosing room."""
        if obj not in self.rooms:
            parent = self.state.get(f"parent:{obj}")
            if parent:
                yield Rule(f"containment:{obj}", frozenset([_scope([parent])]))
            return
        for row in self.routes[obj]:
            needs = {_scope([row["object"]])}
            gaps = []
            if "condition" in row:
                needs.add(Fact(row["condition"], (0,), True))
            if "door" in row:
                if self.open_bit is None:
                    gaps.append(f"door:{row['door']}")
                else:
                    needs.add(Fact(f"attribute:{row['door']}:{self.open_bit}"))
            if "site" in row:
                guards, gaps = self.guards(row["site"])
                needs.update(guards)
            yield Rule(row["field"], frozenset(needs), tuple(gaps))

    def alternatives(self, fact):
        """Keep computed writes explicit even when their values remain unknown."""
        if fact.field == "scope":
            for obj in fact.values:
                yield from self.access(obj)
            return
        for key, value in self.analysis.writers.get(fact.field, ()):
            if "word" in value and not fact.accepts(value["word"]):
                continue
            needs, gaps = self.guards(key)
            if "word" not in value:
                gaps.append("computed")
            yield Rule(key, frozenset(needs), tuple(gaps))

    def compile(self, pc):
        """Regress from a single terminal output or call, without a demonstration."""
        keys = [
            k
            for k, (_, e, _) in self.analysis.sites.items()
            if e["pc"] == pc and e["op"] in ("output", "call")
        ]
        if len(keys) != 1:
            raise ValueError("expected a unique output or call")
        key = keys[0]
        needs, gaps = self.guards(key)
        goal = Fact("terminal")
        rules = {goal: [Rule(key, frozenset(needs), tuple(gaps))]}
        queue = deque(sorted(needs))
        initial = set()
        while queue:
            fact = queue.popleft()
            if fact in rules:
                continue
            value = self.state.get("global:0" if fact.field == "scope" else fact.field)
            if value is not None and fact.accepts(value):
                initial.add(fact)
            rules[fact] = list(self.alternatives(fact))
            for rule in rules[fact]:
                queue.extend(sorted(rule.needs))
        return rules, initial, goal


def _metrics(history, rows):
    for step in history:
        active = [
            r
            for r in rows
            if r["backward"] is not None and r["backward"] <= step["pass"]
        ]
        options = [op for r in active for op in r["options"]]
        step.update(
            missing_producers=sum(
                not r["options"] and not r["initial"] for r in active
            ),
            alternatives=sum(len(r["options"]) > 1 for r in active),
            unresolved=sum(bool(op["gaps"]) for op in options),
            incompatible=sum(bool(op["conflicts"]) for op in options),
        )


def report(producers, initial, goal):
    """Expose levels, alternatives, provenance and gaps without a guessed schedule."""
    cost, distance, history, blocked = propagate(producers, initial, goal)
    ids = {fact: i for i, fact in enumerate(sorted(producers))}
    rows = []
    for fact in ids:
        options = []
        for rule in producers[fact]:
            enabled = (fact, rule) not in blocked and rule.needs <= cost.keys()
            options.append(
                {
                    "site": rule.site,
                    "needs": sorted(ids[p] for p in rule.needs),
                    "gaps": rule.gaps,
                    "conflicts": blocked.get((fact, rule), ()),
                    "enabled": enabled,
                    "earliest": enabled
                    and cost[fact] == 1 + max((cost[p] for p in rule.needs), default=0),
                }
            )
        rows.append(
            {
                **asdict(fact),
                "forward": cost.get(fact),
                "backward": distance.get(fact),
                "initial": fact in initial,
                "options": options,
            }
        )
    _metrics(history, rows)
    return {"passes": history, "predicates": rows, "goal": ids[goal]}


def _doors(compiler, rules):
    doors = defaultdict(list)
    for dest, rows in compiler.routes.items():
        if compiler.open_bit is None or _scope([dest]) not in rules:
            continue
        for row in rows:
            if "door" in row and row["object"] == compiler.state["global:0"]:
                field = f"attribute:{row['door']}:{compiler.open_bit}"
                doors[field].append(
                    (dest, min(row["directions"], key=lambda x: (len(x), x)))
                )
    return doors


def _openings(args, doors):
    if not doors:
        return
    waits = ["wait"] * args.wait_limit
    turns = panel.replay_trace(args.solver, args.story, args.seed, waits)
    for turn in turns[1:]:
        for field, _, value in model.deltas(turn):
            if value:
                for dest, cmd in doors.get(field, ()):
                    yield field, dest, waits[: turn["turn"]] + [cmd]


def probe(args, compiler, ir, rules):
    """Replay newly opened starting exits and inject observed arrivals."""
    if args.wait_limit < 0:
        raise ValueError("negative wait limit")
    if not any("wait" in verbs for verbs in ir["grammar"]["verbs"].values()):
        return []
    source = compiler.state["global:0"]
    probes = []
    for field, dest, commands in _openings(args, _doors(compiler, rules)):
        arrival = panel.replay_trace(args.solver, args.story, args.seed, commands)[-1]
        ok = ("global:0", source, dest) in model.deltas(arrival)
        site = f"probe:{len(probes)}"
        rules[Fact(field)].append(Rule(site, frozenset()))
        if ok:
            rules[_scope([dest])].append(Rule(site, frozenset([Fact(field)])))
        probes.append(
            {"commands": commands, "door": field, "destination": dest, "verified": ok}
        )
    return probes


def main(argv=None):
    """Run static inference from the first prompt of a pinned story."""
    parser = victory_slice.arguments(__doc__)
    parser.add_argument("--wait-limit", type=int, default=0)
    parser.add_argument("--seed", type=int, default=1)
    args = parser.parse_args(argv)
    analysis, ir = victory_slice.lift(args)
    (boot,) = panel.replay_trace(args.solver, args.story, args.seed, [])
    state = {k: v["initial"] for k, v in analysis.fields.items()}
    state.update({k: v for k, _, v in model.deltas(boot)})
    compiler = Compiler(analysis, ir, state)
    problem = compiler.compile(args.output)
    result = report(*problem)
    if args.wait_limit:
        probes = probe(args, compiler, ir, problem[0])
        baseline = result["passes"]
        result = report(*problem)
        result.update(probes=probes, baseline=baseline)
    print(
        json.dumps(
            dict(
                result, story_sha256=ir["story_sha256"], seed=args.seed, pc=args.output
            )
        )
    )


if __name__ == "__main__":
    main()
