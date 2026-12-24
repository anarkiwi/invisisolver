"""Bind inventory transfers enabled by a carrier encounter and a state change."""

from collections import defaultdict

import networkx as nx

from tools import (
    finite_plan,
    location_ir,
    location_events,
    location_plan,
    model,
    panel,
    story_transfer,
    story_motion,
    story_equipment_grid,
    story_equipment_vehicle,
    victory_slice,
)


def callers(index):
    """Associate helper invocations with their enclosing parser or event roots."""
    result = defaultdict(list)
    for owner, fn in index.functions.items():
        for effect in fn["effects"]:
            if effect["op"] == "call" and "word" in effect["args"][0]:
                result[effect["args"][0]["word"] * 2].append((owner, effect["pc"]))
    return result


def appearances(compiler, calls, carrier):
    """Find room properties that invoke a helper moving the carrier to HERE."""
    index = compiler.index
    for site, value in index.writers[f"parent:{carrier}"]:
        if value.get("global", {}).get("slot") != 0:
            continue
        root = index.sites[site][0]
        for owner, _ in calls[root]:
            for label in index.roots[owner]:
                if label.startswith("property:"):
                    room = int(label.split(":")[1])
                    if room in compiler.rooms:
                        yield room, root


def binding(compiler, fn, pc):
    """Extract parser role guards attached to a call site."""
    params = []
    for guard in fn["guards"].get(str(pc), ()):
        key, values, truth = victory_slice.predicate(fn, *guard)
        if key in compiler.roles:
            params.append((compiler.roles[key], values, truth))
    return finite_plan.Relation({"params": params})


def grants(compiler, item):
    """Find helpers moving a literal object to the actor."""
    for site, value in compiler.index.writers[f"parent:{item}"]:
        if (
            compiler.roles.get(f"global:{value.get('global',{}).get('slot')}")
            == "actor"
        ):
            yield compiler.index.sites[site][0]


def operations(compiler, calls, transfer):
    """Bind a helper writing the transfer condition to a binary carrier action."""
    index = compiler.index
    carrier = transfer["carrier"]
    roots = {index.sites[site][0] for site, _ in index.writers[transfer["condition"]]}
    for root in sorted(roots):
        for owner, pc in calls[root]:
            if not any(
                s.startswith(f"property:{carrier}:") for s in index.roots[owner]
            ):
                continue
            rule = binding(compiler, index.functions[owner], pc)
            indirect = location_ir.positive(rule, "indirect")
            if len(indirect) == 1 and location_ir.positive(rule, "action"):
                yield rule, indirect[0]


def encounters(compiler, calls, transfer, standby):
    """Regress tool possession through assignments made at carrier appearance."""
    carrier = transfer["carrier"]
    for rule, tool in operations(compiler, calls, transfer):
        provided = set(grants(compiler, tool))
        for room, root in appearances(compiler, calls, carrier):
            command = compiler.render(rule, room, [carrier], [tool])
            if not command:
                continue
            guards = [(compiler.actor, [room], True)]
            if root not in provided:
                guards.append((f"parent:{tool}", [compiler.player], True))
            items = [transfer["item"], *transfer["released"]]
            effects = {f"parent:{item}": compiler.player for item in items}
            spec = {
                "encounter": transfer,
                "guards": guards,
                "effects": effects,
                "standby": standby,
                "before": compiler.initial[transfer["condition"]],
            }
            yield location_plan.Arc(
                room, room, spec, command, len(transfer["commands"])
            )


def expand(compiler, ir, arcs, goal, standby):
    """Add grounded operations for each simultaneous release at a custody gate."""
    if not standby or not goal.get("gates"):
        return
    arcs.extend(list(delayed(compiler, arcs, standby)))
    calls = callers(compiler.index)
    for gate in goal["gates"]:
        arcs.extend(scheduled(compiler, gate["equipment"], standby))
        for transfer in story_transfer.transfers(ir, gate["equipment"], room=0):
            arcs.extend(encounters(compiler, calls, transfer, standby))


def windows(args, commands, arc):
    """Enumerate distinct instants when the enabling equality becomes true."""
    transfer = arc.rule["encounter"]
    key = transfer["condition"]
    carrier = f"parent:{transfer['carrier']}"
    trials = list(arc.commands) * args.wait_limit
    turns = panel.replay_trace(args.solver, args.story, args.seed, commands + trials)
    state = {key: arc.rule["before"]}
    for i, turn in enumerate(turns):
        state.update((k, v) for k, _, v in model.deltas(turn))
        if i < len(commands):
            continue
        if (
            state.get(location_ir.HERE) != arc.source
            or state.get(carrier) != arc.source
        ):
            break
        if state[key] == transfer["value"]:
            yield commands + trials[: i - len(commands)] + transfer["commands"]


def execute(args, commands, arc):
    """Synchronize with a room event and confirm all transferred items together."""
    if "stages" in arc.rule:
        synchronize(args, commands, arc)
        return
    for elapsed in range(args.wait_limit + 1):
        history = commands + [arc.rule["standby"]] * elapsed
        for candidate in windows(args, history, arc):
            turns = panel.replay_trace(args.solver, args.story, args.seed, candidate)
            state = {k: v for turn in turns for k, _, v in model.deltas(turn)}
            if all(state.get(k) == v for k, v in arc.rule["effects"].items()):
                commands[:] = candidate
                return
    raise ValueError("unconfirmed carrier transfer")


def retries(args, arc, commands, turns):
    """Retain later enabling instants and branch at an ineffective action."""
    guard = arc.rule["encounter"]["condition"]
    release = arc.rule["encounter"]["commands"]
    for end in range(len(commands) - len(release) + 1):
        if commands[end : end + len(release)] != release:
            continue
        suffix = commands[end + len(release) :]
        for alternate in windows(args, commands[:end], arc):
            if len(alternate) > end + len(release):
                yield alternate + suffix
        for i in range(end - 1, -1, -1):
            if commands[i] != arc.commands[0]:
                break
            if any(k == guard for k, _, _ in model.deltas(turns[i + 1])):
                continue
            for alternate in windows(args, commands[:i] + [arc.rule["standby"]], arc):
                yield alternate + suffix


def recoveries(compiler, tests, turns):
    """Locate the last room visit after a required item falls out of inventory."""
    lost = {}
    visits = {}
    room = compiler.initial[location_ir.HERE]
    for i, turn in enumerate(turns):
        for key, old, value in model.deltas(turn):
            if key == location_ir.HERE:
                room = value
            if key not in tests or not key.startswith("parent:"):
                continue
            if finite_plan.matches(value, tests[key]):
                lost.pop(key, None)
            elif old == compiler.player and value in compiler.rooms:
                lost[key] = i, value
        visits[room] = i
    take = finite_plan.Relation({"actions": sorted(compiler.take)})
    for key, (time, site) in lost.items():
        if visits.get(site, -1) >= time:
            if cmd := compiler.render(take, site, [int(key.split(":")[1])], []):
                yield visits[site], cmd


def restore(args, table, bindings, commands):
    """Take a displaced item at the last visit, respecting automatic departure."""
    tests = finite_plan.normalize(bindings)

    def trace(inputs):
        return panel.replay_trace(args.solver, args.story, args.seed, inputs)

    def state(turns):
        return table.initial | {
            k: v for turn in turns for k, _, v in model.deltas(turn)
        }

    turns = trace(commands)
    if finite_plan.satisfies(tests, state(turns)):
        return commands
    for i, cmd in recoveries(table.compiler, tests, turns):
        before = commands[:i] + list(cmd)
        after = state(trace(before))
        moved = i < len(commands) and any(
            k == location_ir.HERE and v == after[k]
            for k, _, v in model.deltas(turns[i + 1])
        )
        candidate = before + commands[i + int(moved) :]
        if finite_plan.satisfies(tests, state(trace(candidate))):
            return candidate
    return None


def reconcile(args, table, bindings, steps, commands):
    """Keep retries only when a fresh replay realizes the whole conjunction."""
    if result := restore(args, table, bindings, commands):
        return result
    turns = panel.replay_trace(args.solver, args.story, args.seed, commands)
    for arc in steps:
        if "encounter" not in arc.rule or "stages" in arc.rule:
            continue
        for candidate in retries(args, arc, commands, turns):
            if result := restore(args, table, bindings, candidate):
                return result
    return commands


def destinations(compiler, item):
    """Find guarded callbacks transferring the actor and awarding an item together."""
    index = compiler.index
    for root in grants(compiler, item):
        if not any(label.startswith("callback:") for label in index.roots[root]):
            continue
        fn = index.functions[root]
        moves = [e for e in fn["effects"] if e["op"] == "move"]
        for move in moves:
            obj, dest = move["args"]
            if obj.get("word") != item or "global" not in dest:
                continue
            guards = fn["guards"].get(str(move["pc"]), [])
            tests = [victory_slice.predicate(fn, *g) for g in guards]
            sources = [
                vs[0]
                for k, vs, p in tests
                if k == location_ir.HERE and p and len(vs) == 1
            ]
            for effect in moves:
                actor, target = effect["args"]
                if (
                    len(sources) == 1
                    and actor.get("global", {}).get("slot") == dest["global"]["slot"]
                    and target.get("word") in compiler.rooms
                    and fn["guards"].get(str(effect["pc"]), []) == guards
                ):
                    yield root, sources[0], target["word"], tests


def timers(index):
    """Match timer registrations followed by a callback scheduling a guarded award."""
    triggers = defaultdict(list)
    for owner, site, routine in location_events.registrations(index):
        for effect in index.functions[routine]["effects"]:
            if effect["op"] == "call" and len(effect["args"]) >= 3:
                triggers[2 * effect["args"][1].get("word", 0)].append((owner, site))
    return triggers


def scheduled(compiler, items, standby):
    """Ground timer-enabled transfers at their guarded locations."""
    triggers = timers(compiler.index)
    for item in items:
        for root, src, dst, tests in destinations(compiler, item):
            for owner, site in triggers[root]:
                for stages in chains(compiler, owner, site, src, tests):
                    field = f"parent:{item}"
                    before = {
                        k: compiler.initial[k]
                        for guards, _ in stages
                        for k, _, _ in guards
                    }
                    spec = {
                        "encounter": root,
                        "stages": stages,
                        "standby": standby,
                        "before": before,
                        "effects": {
                            field: compiler.player,
                            location_ir.HERE: dst,
                            compiler.actor: dst,
                        },
                        "guards": [(compiler.actor, [src], True)],
                    }
                    yield location_plan.Arc(
                        src, dst, spec, tuple(cmd for _, cmd in stages), len(stages)
                    )


def chains(compiler, owner, site, room, tests):
    """Find enabling actions sharing a property handler and a custody dependency."""
    rows = [r for r in compiler.rules if r["routine"] == owner]
    receivers = [
        int(r.split(":")[1])
        for r in compiler.index.roots[owner]
        if r.startswith("property:")
    ]
    for finish in rows:
        if not any(
            k in finish["effects"] and finite_plan.matches(finish["effects"][k], test)
            for test in tests
            for k in [test[0]]
        ):
            continue
        for start in rows:
            if site not in start["gaps"]:
                continue
            for key, values, pos in finish["guards"]:
                if (
                    key.startswith("parent:")
                    and pos
                    and start["effects"].get(key) in values
                ):
                    obj = int(key[7:])
                    first = compiler.render(
                        finite_plan.Relation(start), room, [obj], receivers
                    )
                    last = compiler.render(
                        finite_plan.Relation(finish), room, receivers, []
                    )
                    if first and last:
                        yield [(start["guards"], first[0]), (finish["guards"], last[0])]


def synchronize(args, commands, arc):
    """Execute the first prompt satisfying each stage's entire guard."""
    bound = arc.rule.get("delay", args.wait_limit)
    for tests, cmd in arc.rule["stages"] + [
        ([(k, [v], True) for k, v in arc.rule["effects"].items()], None)
    ]:
        guards = finite_plan.normalize(tests)
        waits = [arc.rule["standby"]] * bound
        turns = panel.replay_trace(args.solver, args.story, args.seed, commands + waits)
        state = arc.rule["before"].copy()
        for i, turn in enumerate(turns):
            state.update((k, v) for k, _, v in model.deltas(turn))
            if i >= len(commands) and all(
                k in state and finite_plan.matches(state[k], test)
                for k, test in guards.items()
            ):
                commands.extend(waits[: i - len(commands)])
                if cmd:
                    commands.append(cmd)
                break
        else:
            raise ValueError("unconfirmed scheduled transfer")


def boards(args, compiler, arcs, goal):
    """Bind indexed inventory systems to the equipment requirements."""
    for gate in goal.get("gates", ()):
        arcs.extend(
            list(story_equipment_grid.boards(args, compiler, arcs, gate["equipment"]))
        )


def delay_bounds(index):
    """Bound delayed callback activation from a literal plus a random duration."""
    for fn in index.functions.values():
        random = {
            e["pc"]: e["args"][0].get("word")
            for e in fn["effects"]
            if e["op"] == "random"
        }
        if not random:
            continue
        for effect in fn["effects"]:
            if effect["op"] != "call" or len(effect["args"]) != 3:
                continue
            _, target, delay = effect["args"]
            callback = 2 * target.get("word", 0)
            duration = fn["defs"].get(str(delay.get("ref")), {})
            if duration.get("op") != "add":
                continue
            base, offset = duration["args"]
            extra = random.get(offset.get("result"))
            if (
                extra
                and "word" in base
                and any(s.startswith("callback:") for s in index.roots[callback])
            ):
                yield callback, base["word"] + extra


def delayed(compiler, arcs, standby):
    """Ground dormant room-exit flags set by registered random-delay callbacks."""
    if not standby:
        return
    index = compiler.index
    deadlines = dict(delay_bounds(index))
    done = set()
    for arc in arcs:
        if arc.source == arc.target:
            continue
        for test in arc.rule.get("guards", ()):
            key = test[0]
            if key not in compiler.initial or finite_plan.matches(
                compiler.initial[key], test
            ):
                continue
            for site, value in index.writers.get(key, ()):
                root = index.sites[site][0]
                if (
                    root not in deadlines
                    or "word" not in value
                    or not finite_plan.matches(value["word"], test)
                ):
                    continue
                fact = (arc.source, key, value["word"])
                if fact in done:
                    continue
                done.add(fact)
                row = {
                    "guards": [(compiler.actor, [arc.source], True)],
                    "effects": {key: value["word"]},
                    "encounter": root,
                    "stages": [],
                    "before": {key: compiler.initial[key]},
                    "standby": standby,
                    "delay": deadlines[root],
                }
                yield location_plan.Arc(arc.source, arc.source, row, (standby,))


def losses(table):
    """Identify transport helpers moving iterated objects into a room."""
    for i, arc in enumerate(table.arcs):
        helper = arc.rule.get("helper")
        if not helper:
            continue
        fn = table.compiler.index.functions[helper[0]]
        if any(
            e["op"] == "move"
            and "ref" in e["args"][0]
            and e["args"][1].get("word") in table.compiler.rooms
            for e in fn["effects"]
        ):
            yield i, arc.target


def groups(args, table, tests):
    """Collect all goals behind the same destructive crossing before other pickups."""
    barriers = dict(losses(table))
    grouped = defaultdict(list)
    ordinary = []
    failures = []
    for test in tests:
        plan = table.solve(0, None, [test], args.limit)
        if "path" not in plan:
            failures.append([test, plan["status"]])
            continue
        if site := next((barriers[i] for i in plan["path"] if i in barriers), None):
            grouped[site].append(test)
        else:
            ordinary.append(test)
    return grouped, ordinary, failures


def protection(compiler, turns, barrier):
    """Find an acquired tool removed when entering the hazardous area."""
    room = compiler.initial[location_ir.HERE]
    visits = {}
    acquired = {}
    for i, turn in enumerate(turns):
        delta = list(model.deltas(turn))
        room = next((v for k, _, v in delta if k == location_ir.HERE), room)
        visits.setdefault(room, i)
        for key, old, value in delta:
            if not key.startswith("parent:") or key == compiler.actor:
                continue
            if value == compiler.player:
                acquired[key] = i
            if room == barrier and old == compiler.player and key in acquired:
                for place, start in visits.items():
                    if acquired[key] < start < i:
                        yield key, place, start


def detour(table, state, key, barrier):
    """Regress a return route excluding all approaches to the destructive helper."""
    optimistic = state | {key: table.compiler.player}
    result = table.estimate.resume(table, optimistic, state[location_ir.HERE])
    result.incoming = table.incoming.copy()
    result.incoming[barrier] = []
    return result


def transfer_commands(compiler, key, place):
    """Bind a drop and subsequent pickup to the same local noun."""
    item = int(key.split(":")[1])
    take = finite_plan.Relation({"actions": sorted(compiler.take)})
    noun = compiler.noun(take, place, item, None)
    if noun and (recover := compiler.render(take, place, [item], [])):
        return ["drop " + noun], list(recover)
    return [], []


def literal_inputs(table, plan):
    """Read parser bindings along a symbolic route."""
    return [cmd for i in plan["path"] for cmd in table.arcs[i].commands]


def observe(args, table, commands):
    """Read the prompt state and preserve the causal trace."""
    turns = panel.replay_trace(args.solver, args.story, args.seed, commands)
    return turns, table.initial | {
        k: v for turn in turns for k, _, v in model.deltas(turn)
    }


def trips(args, table, barrier, tests):
    """Validate alternate caches through the actual transport and recovery."""
    plan = table.solve(0, None, tests, args.limit)
    if "path" not in plan:
        return
    commands = literal_inputs(table, plan)
    turns, state = observe(args, table, commands)
    for key, place, start in protection(table.compiler, turns, barrier):
        hypothetical = detour(table, state, key, barrier)
        route = hypothetical.solve(state[location_ir.HERE], place, tests, args.limit)
        if "path" not in route:
            continue
        leave, recover = transfer_commands(table.compiler, key, place)
        yield place, key, commands[:start] + leave + commands[start:] + literal_inputs(
            table, route
        ) + recover


def awards(table):
    """Find transfers of an unclaimed bonus to the V3 score register."""
    compiler = table.compiler
    index = compiler.index
    score = "global:1"
    for site, value in index.writers.get(score, ()):
        owner, _, _ = index.sites[site]
        expr = index.functions[owner]["defs"].get(str(value.get("ref")), {})
        if (
            expr.get("op") != "add"
            or story_equipment_vehicle.field(expr["args"][0]) != score
        ):
            continue
        credit = story_equipment_vehicle.field(expr["args"][1])
        if not compiler.initial.get(credit):
            continue
        for arc in table.arcs:
            if (
                arc.rule.get("routine") == owner
                and arc.rule.get("effects", {}).get(credit) == 0
                and arc.commands
            ):
                yield arc, credit


def round_trips(table, turns, destination):
    """Minimize the round trip cost to a temporary transport."""
    graph = nx.DiGraph()
    for arc in table.arcs:
        if (
            arc.commands
            and arc.target != arc.source
            and not graph.has_edge(arc.source, arc.target)
        ):
            graph.add_edge(arc.source, arc.target, commands=arc.commands)
    inward = nx.single_source_shortest_path(graph.reverse(copy=False), destination)
    outward = nx.single_source_shortest_path(graph, destination)
    choices = []
    for i, turn in enumerate(turns):
        for key, _, room in model.deltas(turn):
            if key == location_ir.HERE and room in inward and room in outward:
                cost = len(inward[room]) + len(outward[room])
                choices.append((cost, i, room))

    def route(nodes):
        return [
            cmd for u, v in nx.utils.pairwise(nodes) for cmd in graph[u][v]["commands"]
        ]

    for _, i, room in sorted(choices):
        yield i, route(inward[room][::-1]), route(outward[room])


def lights(compiler, room):
    """Bind spare light sources that can be deposited along a dark return route."""
    for bit in story_motion.risk_bits(compiler):
        for obj in compiler.lexicon[1]:
            if compiler.initial.get(f"parent:{obj}") == room and compiler.initial.get(
                f"attribute:{obj}:{bit}"
            ):
                leave, take = transfer_commands(compiler, f"parent:{obj}", room)
                if take:
                    yield take, leave


def returns(args, table, commands, room):
    """Resume at the first prompt where a temporary move is undone."""
    for _ in range(args.wait_limit):
        if observe(args, table, commands)[1][location_ir.HERE] == room:
            return True
        commands.append("z")
    return False


def excursions(args, table, prefix):
    """Use a score-bearing temporary move to illuminate the upcoming return."""
    turns, state = observe(args, table, prefix)
    for arc, credit in awards(table):
        if not state.get(credit):
            continue
        visit = next(round_trips(table, turns, arc.source), None)
        if not visit:
            continue
        i = visit[0]
        remaining = {
            v
            for turn in turns[i:]
            for k, _, v in model.deltas(turn)
            if k == location_ir.HERE
        }
        for take, leave in lights(table.compiler, arc.source):
            commands = prefix[:i] + visit[1] + take + list(arc.commands)
            current = observe(args, table, commands)[1]
            if current.get(credit) or current[location_ir.HERE] not in remaining:
                continue
            commands += leave
            if returns(args, table, commands, arc.source):
                yield commands + visit[2] + prefix[i:]
    yield prefix


def caches(args, table, grouped):
    """Admit recovery only at an observed prompt retaining the planned inventory."""
    for barrier, tests in grouped.items():
        for place, key, original in trips(args, table, barrier, tests):
            for prefix in excursions(args, table, original):
                _, state = observe(args, table, prefix)
                if (
                    state[key] == table.compiler.player
                    and state[location_ir.HERE] == place
                    and finite_plan.satisfies(finite_plan.normalize(tests), state)
                ):
                    yield table.estimate.resume(
                        table, state, place
                    ), place, prefix, tests


def collect(args, table, tests, execute_plan):
    """Secure tools against involuntary inventory loss, then resume from a replay."""
    grouped, ordinary, failures = groups(args, table, tests)
    if len(grouped) != 1:
        return None
    for resumed, place, prefix, behind in caches(args, table, grouped):
        goals = behind + ordinary
        plan = resumed.solve(place, None, goals, args.limit)
        if "path" not in plan:
            continue
        candidate = execute_plan(args, resumed, plan, prefix)
        if not candidate:
            continue
        candidate = story_equipment_vehicle.extend(args, table, candidate, goals)
        result = assess(
            goals, behind, candidate, observe(args, table, candidate)[1], failures
        )
        if result:
            return result
    return None


def assess(goals, behind, candidate, state, failures):
    """Report only the attained conjunction, retaining unresolved failures."""
    achieved = [t for t in goals if finite_plan.matches(state[t[0]], t)]
    if len(achieved) <= len(behind) or not all(t in achieved for t in behind):
        return None
    missed = [[t, "final guard mismatch"] for t in goals if t not in achieved]
    return {"prefix": candidate, "achieved": achieved, "failed": failures + missed}
