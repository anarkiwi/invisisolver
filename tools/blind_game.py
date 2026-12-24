"""Run Planetfall-specific planning schemas on a story and a victory output PC."""

from functools import partial
import json

import networkx as nx
from tqdm import tqdm

from tools import (
    blind_access,
    blind_lab,
    blind_remote,
    blind_run,
    blind_survival,
    blind_tasks,
    blind_terminal,
    joint_slice,
    location_ir,
    recursive_search,
    room_history,
)


def transport(access, arcs, report):
    """Split recurring and downstream objectives at the inferred transport cut."""
    (motion,) = (cut["motion"] for cut in report["cuts"] if cut["motion"])
    (cycle,) = report["cycles"]
    switches = dict(blind_access.switches(access, report)).values()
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
        "recruit": blind_tasks.recruit(access.compiler, arcs, actor, passage["key"]),
    }


def bind(access, arcs, report, table):
    """Ground producers from the active story without reading an itinerary."""
    c = access.compiler
    task = transport(access, arcs, report)
    task.update(blind_survival.recover(c, arcs, report))
    task["boot"] = blind_access.landing(table, report)
    (task["pool"],) = report["pools"]
    task["credentials"] = {
        task["service"]["key"],
        task["water"]["card"],
        *blind_access.carried(task["motion"]["guards"], c.player),
    }
    task["pickups"] = [
        s for s in report["pickups"] if s["item"] not in task["credentials"]
    ]
    (task["remote"],) = report["remote"]
    task["device"] = blind_remote.recover(c, arcs, report)
    ((task["portal"], task["permit"]),) = blind_terminal.portal(
        access, arcs, task["remote"]["room"]
    )
    task["lab"] = blind_lab.recover(c, arcs, task["permit"])
    return task


def finish(run, entrance):
    """Satisfy all exit tests at once before taking the terminal action."""
    blind_terminal.return_path(run, entrance["room"])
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
    yield "supply", partial(blind_tasks.supply, run, task), {reserve}, inputs | {stock}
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
        for k in blind_access.carried(motion["guards"], run.compiler.player)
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
    prior = {crossing}
    for site in task["repairs"]:
        field = site["test"][0]
        yield field, partial(blind_tasks.repair, run, site), {crossing}, {field}
        for transfer in site["actors"]:
            if lab["arrival"].get(f"parent:{transfer['actor']}") == 0:
                prior.add(field)
    permit = f"parent:{task['permit']}"
    yield permit, partial(blind_terminal.obtain, run, lab, task["permit"]), prior, {
        permit
    }
    device = task["device"]
    remote = task["remote"]["test"][0]
    yield remote, partial(blind_terminal.operate, run, task), {
        permit,
        f"parent:{device['device']}",
    }, {remote}
    escape = device["heat"][0]
    yield escape, partial(blind_terminal.clear, run, device), {remote}, {escape}
    (entrance,) = run.report["entrances"]
    yield "victory", partial(finish, run, entrance), {
        escape,
        remote,
        *[t[0] for t in run.report["tests"]],
    }, set()


def objectives(operators):
    """Regress demand through unique macro producers, retaining each shared field."""
    graph = nx.DiGraph()
    writers = {}
    for name, operation, inputs, outputs in operators:
        graph.add_node(name, operation=operation, inputs=inputs)
        for field in outputs:
            if field in writers:
                raise ValueError(("ambiguous writer", field))
            writers[field] = name
    for name, data in graph.nodes(data=True):
        for field in sorted(data["inputs"]):
            writer = writers[field]
            if not graph.has_edge(writer, name):
                graph.add_edge(writer, name, fields=[])
            graph[writer][name]["fields"].append(field)
    return graph.subgraph(nx.ancestors(graph, "victory") | {"victory"})


def solve(args, analysis, arcs, table):
    """Execute a grounded partial order and independently check the ending."""
    _, graph, goal, report = analysis
    access = blind_access.Access(analysis[0], graph, arcs)
    task = bind(access, arcs, report, table)
    run = blind_run.Run(args, analysis, access, task["boot"])
    tasks = objectives([*requests(run, task), *arrival(run, task)])
    history = []
    with tqdm(total=len(tasks), unit="objective") as progress:
        for field in nx.topological_sort(tasks):
            progress.set_description(field)
            tasks.nodes[field]["operation"]()
            history.append([field, len(run.commands)])
            progress.update()
    changes = room_history.confirm(args, run.commands, goal, report["target"])
    return {
        "seed": args.seed,
        "story": report["story_sha256"],
        "dependencies": list(tasks.edges(data=True)),
        "objectives": history,
        "changes": changes,
        "commands": run.commands,
        "rejected": run.rejected,
    }


def main(argv=None):
    """Accept story location, interpreter paths, seed and goal only."""
    parser = room_history.parser_for(__doc__)
    parser.add_argument("output", type=int)
    parser.add_argument("--limit", type=int, default=10000)
    args = parser.parse_args(argv)
    args.story = args.target / "planetfall.z3"
    args.wait_limit = args.horizon
    compiler, arcs, boot, ir = location_ir.compile_story(args)
    analysis = joint_slice.derive_from(compiler, arcs, ir, args.output)
    recursive_search.binding(compiler, arcs, ir, analysis[-1])
    arcs.extend(location_ir.timed(args, compiler.index, boot, compiler.initial))
    table = recursive_search.bootstrap(args, compiler, arcs)
    print(json.dumps(solve(args, analysis, arcs, table)))


if __name__ == "__main__":
    main()
