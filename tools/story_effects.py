"""Compose registered timer callbacks with their enabling parser actions."""

from collections import defaultdict
import subprocess

from tools import (
    finite_plan,
    joint_motion,
    joint_remote,
    location_events,
    location_plan,
    location_ir,
    model,
    panel,
    story_cycle,
    story_equipment,
    story_supplies,
)


def standby(grammar):
    """Find an unparameterized parser form denoting a clock advance."""
    for form in grammar["forms"]:
        if form["arity"]:
            continue
        for row in form["templates"]:
            if "wait" in grammar["verbs"][str(row["verb"])]:
                return row["template"]
    return None


def prefix(compiler, trigger, rules):
    """Select writes under the same control dependencies as the timer call."""
    row = trigger.rule
    paths = compiler.index.functions[row["routine"]]["guards"]
    guards = paths.get(str(row["pc"]), [])
    candidates = [
        r
        for r in rules
        if r.get("pc") is not None
        and paths.get(str(r["pc"])) == guards
        and not r.get("deltas")
    ]
    return max(candidates, key=lambda r: r["pc"], default=row)["effects"]


def outcomes(rows):
    """Use the complete assignment prefix for each callback branch."""
    branches = {}
    for row in rows:
        if row.get("gaps") or row.get("deltas") or row.get("params"):
            continue
        key = frozenset(finite_plan.normalize(row["guards"]).values())
        if key not in branches or branches[key]["pc"] < row["pc"]:
            branches[key] = row
    yield from branches.values()


def compose(trigger, immediate, event, wait):
    """Regress callback reads through the stores that preceded registration."""
    guards = list(trigger.rule["guards"])
    for test in event["guards"]:
        key = test[0]
        if key not in immediate:
            guards.append(test)
        elif not finite_plan.matches(immediate[key], test):
            return None
    if any(
        include and not values
        for _, values, include in finite_plan.normalize(guards).values()
    ):
        return None
    return dict(
        trigger.rule,
        guards=guards,
        effects=immediate | event["effects"],
        callback=event["routine"],
        completion=event["effects"],
        standby=wait,
    )


def demands(edges, goal):
    """Index tests that can support movement or a demanded guard."""
    tests = defaultdict(list)
    for arc in edges:
        if arc.source != arc.target:
            for test in arc.rule.get("guards", ()):
                if test not in tests[test[0]]:
                    tests[test[0]].append(test)
    for test in goal["guards"]:
        if test not in tests[test[0]]:
            tests[test[0]].append(test)
    return tests


def timers(compiler, tests, rules, wait, triggers):
    """Join enabled timer registrations to branch-complete callback effects."""
    for trigger, callback, writes in triggers:
        if writes.isdisjoint(tests):
            continue
        immediate = prefix(compiler, trigger, rules[trigger.rule["routine"]])
        for event in outcomes(rules[callback]):
            if not any(
                finite_plan.matches(value, test)
                for key, value in event["effects"].items()
                for test in tests.get(key, ())
            ):
                continue
            if row := compose(trigger, immediate, event, wait):
                row["before"] = {k: compiler.initial[k] for k in event["effects"]}
                yield location_plan.Arc(
                    trigger.source, trigger.source, row, trigger.commands, trigger.cost
                )


def supporting(compiler, edges, tests, wait, paired):
    """Ground helper calls and opposed counter controls at their local sites."""
    for key, group in tests.items():
        writers = {
            compiler.index.sites[site][0] for site, _ in compiler.index.writers[key]
        }
        if not writers or key not in compiler.initial:
            continue
        for test in group:
            if isinstance(test[1], dict) or finite_plan.matches(
                compiler.initial[key], test
            ):
                continue
            if any(compiler.index.roots.get(root) == [] for root in writers):
                for site in joint_remote.recover(compiler, edges, test):
                    yield from (
                        dict(row, room=site["room"])
                        for row in site["rows"]
                        if row.get("helper")
                    )
            if key in paired and (
                plan := joint_motion.recover(compiler, edges, test, standby=wait)
            ):
                yield plan


def arcs(compiler, ir, edges, goal):
    """Regress demanded effects through timer registrations and helper calls."""
    wait = standby(ir["grammar"])
    if not wait:
        return
    rules = defaultdict(list)
    for rule in compiler.rules:
        rules[rule["routine"]].append(rule)
    tests = demands(edges, goal)
    triggers = list(location_events.triggers(compiler))
    yield from timers(compiler, tests, rules, wait, triggers)
    paired = set()
    for _, callback, writes in triggers:
        if writes.intersection(tests) and any(
            len(r.get("deltas", {})) == 2 for r in rules[callback]
        ):
            paired.update(writes)
    for row in supporting(compiler, edges, tests, wait, paired):
        commands = tuple(row["commands"])
        yield location_plan.Arc(row["room"], row["room"], row, commands, len(commands))


def realize(args, steps, history=()):
    """Wait for callback assignments only until first observed completion."""
    commands = list(history)
    for arc in steps:
        if arc.rule.keys() & {"production", "delivery", "encounter"}:
            try:
                handler = story_equipment if "encounter" in arc.rule else story_cycle
                handler.execute(args, commands, arc)
            except (ValueError, KeyError, subprocess.CalledProcessError):
                return None
            continue
        commands.extend(arc.commands)
        if "interrupts" in arc.rule:
            turns = panel.replay_trace(args.solver, args.story, args.seed, commands)
            changes = {k: v for turn in turns for k, _, v in model.deltas(turn)}
            for key, response in arc.rule["interrupts"].items():
                if not changes.get(key):
                    commands.append(response)
        pending = arc.rule.get("completion")
        if not pending:
            continue
        for elapsed in range(args.wait_limit + 1):
            try:
                turns = panel.replay_trace(args.solver, args.story, args.seed, commands)
            except (ValueError, subprocess.CalledProcessError):
                return None
            changes = arc.rule["before"] | {
                k: v for turn in turns for k, _, v in model.deltas(turn)
            }
            if all(changes.get(k) == v for k, v in pending.items()):
                break
            if elapsed == args.wait_limit:
                return None
            commands.append(arc.rule["standby"])
    return commands


def execute_plan(args, table, plan, history=()):
    """Resolve live guards and confirm encounter effects against the suffix."""
    steps = [table.arcs[i] for i in plan["path"]]
    commands = carry(args, table, plan, history, steps)
    if commands and any("encounter" in arc.rule for arc in steps):
        try:
            return story_equipment.reconcile(
                args, table, plan["bindings"], steps, commands
            )
        except (ValueError, subprocess.CalledProcessError):
            return None
    return commands


def carry(args, table, plan, history, steps):
    """Reserve capacity against the regressed demands at each acquisition."""
    compiler = getattr(table, "compiler", None)
    if not compiler or not compiler.loads:
        return realize(args, steps, history)
    needs = location_ir.interfaces(table, plan["path"], plan["bindings"])
    commands = list(history)
    state = table.initial.copy()
    for arc, live in zip(steps, needs):
        if compiler.take.intersection(arc.rule.get("actions", ())):
            try:
                turns = panel.replay_trace(args.solver, args.story, args.seed, commands)
            except (ValueError, subprocess.CalledProcessError):
                return None
            state.update((k, v) for turn in turns for k, _, v in model.deltas(turn))
            drops = location_ir.prepare(compiler, arc, state, live)
            if drops is None:
                return None
            commands.extend(cmd for _, cmd in drops)
        commands = realize(args, [arc], commands)
        if commands is None:
            return None
    return commands


def phase_action(table, cycle, phase):
    """Choose the branch allowed by the live request count."""
    for action in table.arcs:
        if action.rule.get(phase) == cycle and all(
            finite_plan.matches(table.initial[test[0]], test)
            for test in action.rule["guards"]
            if test[0] == cycle["counter"]
        ):
            return action
    return None


def prompt_state(args, table, commands):
    """Apply the VM changes to the original prompt."""
    turns = panel.replay_trace(args.solver, args.story, args.seed, commands)
    state = table.initial.copy()
    state.update((k, v) for turn in turns for k, _, v in model.deltas(turn))
    return state


def acquire(args, table, tests):
    """Secure access before taking custody of the delivery payload."""
    plan = table.solve(0, None, tests, args.limit)
    if "path" in plan:
        history = execute_plan(args, table, plan)
        if history:
            state = prompt_state(args, table, history)
            if finite_plan.satisfies(finite_plan.normalize(tests), state):
                room = state[location_ir.HERE]
                return table.estimate.resume(table, state, room), room, history
    return table, 0, []


def transfers(args, table, cycle):
    """Solve one verified history per workstation, carrying the resulting state."""
    current, start, history = table, 0, []
    if cycle.get("access"):
        current, start, history = acquire(args, table, cycle["access"])
    first = True
    while True:
        for phase in ("production", "delivery"):
            action = phase_action(current, cycle, phase)
            if action is None:
                return
            room = action.source
            plan = current.solve(start, room, action.rule["guards"], args.limit)
            if "path" not in plan:
                return
            commands = execute_plan(args, current, plan, history)
            if commands and first:
                first = False
                commands = story_supplies.stage(args, table, commands)
            if commands is not None:
                commands = realize(args, [action], commands)
            if not commands:
                return
            state = prompt_state(args, table, commands)
            if state["global:0"] != room:
                return
            count = state[cycle["counter"]]
            if phase == "delivery" and count != current.initial[cycle["counter"]] - 1:
                return
            state[f"@matched:{cycle['counter']}"] = int(phase == "production")
            yield phase, count, commands, state
            if count == 0:
                return
            current = table.estimate.resume(table, state, room)
            start, history = room, commands
