"""Execute grounded room operations from a fresh interpreter history."""

from tools import story_access, finite_plan, joint_replay, room_history, location_events


class Run:
    """Replay each prefix from boot and check live task postconditions."""

    def __init__(self, args, analysis, access, boot):
        self.args = args
        self.compiler, _, _, self.report = analysis
        self.access = access
        self.commands = list(boot.commands)
        self.rejected = []
        self.room = boot.target

    @property
    def graph(self):
        """Navigation graph from the compiled story."""
        return self.access.graph

    def state(self):
        """Read the entire current prompt from the unmodified VM."""
        return joint_replay.prompt(self.args, self.compiler, self.commands)

    def walk(self, dest):
        """Route only the portion between consecutive work sites."""
        if dest != self.room:
            self.rejected.extend(
                room_history.travel(self.args, self.graph, self.commands, dest)
            )
            self.room = dest

    def issue(self, *commands):
        """Extend the replay with ordinary interpreter inputs."""
        self.commands.extend(commands)

    def steps(self, steps):
        """Run the recursively derived pickups."""
        for room, action, _ in steps:
            self.walk(room)
            if callable(action):
                self.issue(*action(self.args, self.commands))
            elif action:
                self.issue(action)

    def solve(self, site):
        """Preserve established terminal flags during a local repair."""
        self.walk(site["room"])
        self.issue(
            *joint_replay.solve(
                self.compiler, site, self.report["tests"], self.args, self.commands
            )
        )

    def achieve(self, room, tests):
        """Bind a local simultaneous state to the current inventory."""
        self.solve({"room": room, "tests": tests, "rows": self.access.local[room]})

    def wait(self, tests):
        """Advance to the first observed prompt satisfying every guard."""
        self.issue(*joint_replay.until(self.args, self.compiler, self.commands, tests))

    def transfer(self, verb, items):
        """Issue a multi-object transfer qualified by local vocabulary."""
        nouns = [
            story_access.phrase(self.compiler, item, self.room)
            for item in sorted(items)
        ]
        if nouns:
            self.issue(verb + " " + " and ".join(nouns))

    def require(self, tests):
        """Fail at the first unverified joint state."""
        state = self.state()
        if not finite_plan.satisfies(finite_plan.normalize(tests), state):
            raise ValueError(
                (self.room, len(self.commands), [(t, state[t[0]]) for t in tests])
            )

    def ride(self, switch, reverse=False):
        """Use the outside call when needed and regress the requested exit."""
        origin, cabin = switch["origin"], switch["room"]
        if not reverse:
            self.achieve(origin, self.access.exits[origin, cabin])
        end = origin if reverse else switch["destination"]
        self.achieve(cabin, self.access.exits[cabin, end])


def held(item, player):
    """Require direct possession of an operand."""
    return [f"parent:{item}", [player], True]


def recruit(compiler, arcs, actor, key):
    """Join a dormant actor's reward to a callback that can move the actor."""
    (room,) = compiler.homes(actor)
    field = f"parent:{key}"
    handlers = {
        a.rule["routine"]
        for a in arcs
        if a.source == room and a.rule.get("effects", {}).get(field) == compiler.player
    }
    commands = {
        arc.commands
        for arc, _, writes in location_events.triggers(compiler)
        if arc.source == room
        and arc.rule["routine"] in handlers
        and f"parent:{actor}" in writes
        and finite_plan.satisfies(
            finite_plan.normalize(arc.rule["guards"]), compiler.initial
        )
    }
    (activation,) = commands
    return room, activation


def eat(run, pool):
    """Use an arbitrary accessible member of the discovered reset class."""
    if finite_plan.satisfies(finite_plan.normalize(pool["guards"]), run.state()):
        run.issue(*joint_replay.consume(run.compiler, pool, run.args, run.commands))
