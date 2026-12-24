"""Resolve guarded access through an actor's inventory release callback."""

from dataclasses import dataclass
import subprocess

from tools import finite_plan, location_ir, model, panel, story_barriers, story_effects


def releases(compiler, fn, mode, items):
    """Match a removal callback's local transfer helper to container access bits."""
    for call in fn["effects"]:
        if call["op"] != "call" or (
            "input:0",
            [mode],
            True,
        ) not in story_barriers.conditions(fn, call["pc"]):
            continue
        root = call["args"][0].get("word", 0) * 2
        helper = compiler.index.functions.get(root, {})
        for e in helper.get("effects", ()):
            if e["op"] != "set_attribute":
                continue
            obj, bit = (a.get("word") for a in e["args"])
            key = f"attribute:{obj}:{bit}"
            if obj in items and (key, [1], True) in compiler.boundaries.get(obj, ()):
                yield obj, key


def offers(compiler, fn, actor):
    """Find commands transferring the direct object to the receiving actor."""
    for e in fn["effects"]:
        if e["op"] != "move":
            continue
        src, dst = e["args"]
        if (
            dst.get("word") != actor
            or compiler.roles.get(f"global:{src.get('global',{}).get('slot')}")
            != "direct"
        ):
            continue
        for k, vs, p in story_barriers.conditions(fn, e["pc"]):
            if p and compiler.roles.get(k) == "action":
                yield finite_plan.Relation({"actions": vs})


def stations(compiler, actor):
    """Locate rooms whose handlers bring the actor to the player."""
    for room, _, root in story_barriers.roots(compiler):
        if room in compiler.rooms:
            for e in compiler.index.functions[root]["effects"]:
                if (
                    e["op"] == "move"
                    and e["args"][0].get("word") == actor
                    and e["args"][1].get("global", {}).get("slot")
                    == int(location_ir.HERE.split(":")[1])
                ):
                    yield room


@dataclass
class Exchange:
    """An inventory transfer followed by an observed actor removal."""

    actor: int
    box: int
    key: str
    room: int
    offer: tuple
    weapons: list
    wait: str

    def resolve(self, args, table, point):
        """Stage cargo and a usable instrument before entering the encounter."""
        player = table.compiler.player
        weapon = next(iter(self.weapons), None)
        if not weapon or point.state[self.key]:
            return None
        current = table.estimate.resume(table, point.state, point.room)
        plan = current.solve(
            point.room,
            self.room,
            [(f"parent:{self.box}", [player], True), weapon.rule["guards"][0]],
            args.limit,
        )
        if not plan.get("path"):
            return None
        commands = story_effects.execute_plan(args, current, plan, point.commands)
        last = table.arcs[plan["path"][-1]]
        back = next(
            (
                a.commands
                for a in table.arcs
                if a.source == self.room and a.target == last.source and a.commands
            ),
            None,
        )
        if not commands or not back or last.source == self.room:
            return None
        prefix = commands[: -len(last.commands)]
        entry = [*last.commands, *self.offer, *back, self.wait, *last.commands]
        for _ in range(args.wait_limit):
            try:
                found = self.fight(args, point, prefix + entry, weapon.commands)
                if found:
                    return found
            except (ValueError, subprocess.CalledProcessError):
                pass
            prefix.append(self.wait)
        return None

    def fight(self, args, point, commands, attack):
        """Stop at the first verified release, discarding interrupted branches."""
        trial = commands + list(attack) * args.wait_limit
        turns = panel.replay_trace(args.solver, args.story, args.seed, trial)
        state = point.state.copy()
        for i, turn in enumerate(
            turns[len(point.commands) + 1 :], len(point.commands) + 1
        ):
            state.update((k, v) for k, _, v in model.deltas(turn))
            room = state[location_ir.HERE]
            state[f"@visited:{room}"] = 1
            if i >= len(commands):
                if room != self.room:
                    break
                if not state[f"parent:{self.actor}"] and state[self.key]:
                    return type(point)(trial[:i], state, room)
        return None


def exchanges(compiler, ir, items):
    """Join parser transfer, room arrival and release handlers by receiver."""

    for form, mode, actor, root in story_barriers.eliminations(compiler):
        fn = compiler.index.functions[root]
        for box, key in releases(compiler, fn, mode, items):
            for room in stations(compiler, actor):
                weapons = list(story_barriers.weapons(compiler, form, actor, room, {}))
                special = {
                    f"parent:{obj}"
                    for e in fn["effects"]
                    for k, vs, p in story_barriers.conditions(fn, e["pc"])
                    if p and compiler.roles.get(k) == "direct"
                    for obj in vs
                }
                weapons.sort(
                    key=lambda w, preferred=special: w.rule["guards"][0][0]
                    not in preferred
                )
                for rule in offers(compiler, fn, actor):
                    offer = compiler.render(rule, room, [box], [actor])
                    if offer and story_effects.standby(ir["grammar"]):
                        yield Exchange(
                            actor,
                            box,
                            key,
                            room,
                            offer,
                            weapons,
                            story_effects.standby(ir["grammar"]),
                        )
