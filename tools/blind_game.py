"""Run Planetfall-specific planning schemas on a story and a victory output PC."""

from functools import partial
import json


from tools import (
    story_access,
    story_registration,
    story_device,
    story_session,
    story_resets,
    blind_tasks,
    story_passage,
    joint_slice,
    location_ir,
    puzzle_study,
    recursive_search,
    room_history,
    plan_study,
    story_goal,
    task_plan,
)


def transport(access, arcs, report):
    """Split recurring and downstream objectives at the inferred transport cut."""
    (motion,) = (cut["motion"] for cut in report["cuts"] if cut["motion"])
    (cycle,) = report["cycles"]
    switches = dict(story_access.switches(access, report)).values()
    (service,) = (s for s in switches if cycle["target"] in s["goals"])
    (passage,) = (s for s in switches if report["target"] in s["goals"])
    repairs = [s for s in report["repairs"] if s["room"] in passage["goals"]]
    (actor,) = {p["actor"] for s in repairs for p in s["actors"]}
    return {
        "motion": motion,
        "cycle": cycle,
        "service": service,
        "transport": passage,
        "repairs": repairs,
        "recruit": story_session.recruit(access.compiler, arcs, actor, passage["key"]),
    }


def bind(access, arcs, report, table):
    """Ground producers from the active story without reading an itinerary."""
    c = access.compiler
    task = transport(access, arcs, report)
    task.update(story_resets.recover(c, arcs, report))
    task["boot"] = story_access.landing(table, report)
    (task["pool"],) = report["pools"]
    task["credentials"] = {
        task["service"]["key"],
        task["water"]["card"],
        *story_access.carried(task["motion"]["guards"], c.player),
    }
    task["pickups"] = [
        s for s in report["pickups"] if s["item"] not in task["credentials"]
    ]
    (task["remote"],) = report["remote"]
    task["device"] = story_device.recover(c, arcs, report)
    ((task["portal"], task["permit"]),) = story_passage.portal(
        access, arcs, task["remote"]["room"]
    )
    task["lab"] = story_registration.recover(c, arcs, task["permit"])
    return task


def finish(run, entrance):
    """Satisfy all exit tests at once before taking the terminal action."""
    story_passage.return_path(run, entrance["room"])
    run.solve(entrance)
    run.issue(*entrance["commands"])


def requests(run, task):
    """Describe macro inputs and outputs using fields from the story."""
    motion = task["motion"]
    stock = task["cycle"]["vessel"]
    credentials = {f"parent:{i}" for i in task["credentials"]}
    reserve = f"parent:{task['pool']['parent']}"
    yield "provision", partial(blind_tasks.provision, run, task), set(), credentials | {
        reserve
    }
    inputs = {f"parent:{s['item']}" for s in task["pickups"]}
    inputs.add(f"parent:{task['transport']['key']}")
    yield "supply", partial(blind_tasks.supply, run, task), {reserve}, inputs | {
        stock
    } | {f"available:{t['actor']}" for site in task["repairs"] for t in site["actors"]}
    cycle = task["cycle"]["test"][0]
    delivery = {
        stock,
        f"parent:{task['service']['key']}",
        f"parent:{task['water']['card']}",
    }
    yield cycle, partial(blind_tasks.deliver, run, task), delivery, {cycle}
    before = {
        s["test"][0]
        for s in run.report["repairs"]
        if s["room"] not in task["transport"]["goals"]
    }
    needed = {
        f"parent:{k}"
        for k in story_access.carried(motion["guards"], run.compiler.player)
    }
    yield motion["position"], partial(
        blind_tasks.depart, run, task
    ), before | needed | inputs, {
        motion["position"],
        f"parent:{task['device']['device']}",
    }


def arrival(run, task):
    """Protect actor use from a destructive transfer and bind the guarded return."""
    crossing = task["motion"]["position"]
    lab = task["lab"]
    removed = set()
    for site in task["repairs"]:
        field = site["test"][0]
        actors = {f"available:{t['actor']}" for t in site["actors"]}
        yield field, partial(blind_tasks.repair, run, site), {crossing} | actors, {
            field
        }
        for transfer in site["actors"]:
            if lab["arrival"].get(f"parent:{transfer['actor']}") == 0:
                removed.add(f"available:{transfer['actor']}")
    permit = f"parent:{task['permit']}"
    yield permit, partial(story_passage.obtain, run, lab, task["permit"]), {crossing}, {
        permit
    }, removed
    device = task["device"]
    remote = task["remote"]["test"][0]
    yield remote, partial(story_passage.operate, run, task), {
        permit,
        f"parent:{device['device']}",
    }, {remote}
    escape = device["heat"][0]
    yield escape, partial(story_passage.clear, run, device), {remote}, {escape}
    (entrance,) = run.report["entrances"]
    yield "victory", partial(finish, run, entrance), {
        escape,
        remote,
        *[t[0] for t in run.report["tests"]],
    }, set()


def objectives(operators):
    """Select producers and protect consumed resources through the last use."""
    return task_plan.schedule(operators, "victory")


def solve(args, analysis, arcs, table):
    """Execute a grounded partial order and check arrival in the native VM."""
    _, graph, goal, report = analysis
    access = story_access.Access(analysis[0], graph, arcs)
    task = bind(access, arcs, report, table)
    run = story_session.Run(args, analysis, access, task["boot"])
    tasks = objectives([*requests(run, task), *arrival(run, task)])

    def step(_name, operation):
        operation()
        return True

    history = task_plan.execute(tasks, run, step)
    changes = room_history.verify_arrival(args, run.commands, goal, report["target"])
    return {
        "seed": args.seed,
        "story": report["story_sha256"],
        "dependencies": list(tasks.edges(data=True)),
        "objectives": history,
        "changes": changes,
        "commands": run.commands,
        "rejected": run.rejected,
    }


def compile_plan(args):
    """Bind the victory output and ground game actions from the supplied story."""
    args.wait_limit = args.horizon
    compiler, arcs, boot, ir = location_ir.compile_story(args)
    goal = None
    if args.output is None:
        goal = story_goal.discover(
            args.story,
            args.solver,
            ir,
            compiler.index.roots,
            plan_study.ENDINGS["planetfall"][0],
        )
        args.output = goal["pc"]
    analysis = joint_slice.derive_from(compiler, arcs, ir, args.output)
    recursive_search.binding(compiler, arcs, ir, analysis[-1])
    arcs.extend(location_ir.timed(args, compiler.index, boot, compiler.initial))
    table = recursive_search.bootstrap(args, compiler, arcs)
    result = solve(args, analysis, arcs, table)
    if goal:
        result["goal"] = goal
    return result


def plan(story, solver, seed, report=None):
    """Recover the promotion site from the decoded story."""
    args = room_history.parser_for(__doc__).parse_args([])
    args.story, args.solver, args.seed = story, solver, seed
    args.target, args.output, args.limit = story.parent, None, 10000
    result = compile_plan(args)
    if report is not None:
        report.update(
            {
                k: result[k]
                for k in ("dependencies", "objectives", "changes", "rejected", "goal")
            }
        )
    return result["commands"]


def main(argv=None):
    """Accept story location, interpreter paths, seed and goal only."""
    parser = room_history.parser_for(__doc__)
    parser.add_argument("output", type=int)
    parser.add_argument("--limit", type=int, default=10000)
    args = parser.parse_args(argv)
    args.story = args.target / "planetfall.z3"
    result = compile_plan(args)
    if not puzzle_study.ending(args, "planetfall", args.seed, result["commands"]):
        raise ValueError("unconfirmed ending")
    print(json.dumps(result))


if __name__ == "__main__":
    main()
