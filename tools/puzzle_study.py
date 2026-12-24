"""Score fresh unordered-predicate searches. Only calibration opens walkthroughs."""

from importlib.metadata import version
import json
from pathlib import Path

from stoneburner import exact_plan
from tqdm import tqdm

from tools import budget_score, model, panel, plan_study, repair_study, world

METRICS = {
    "solved": "max",
    "coherent": "max",
    "coverage": "max",
    "probes": "min",
    "length": "min",
}


def holds(state, atom):
    """Translate typed predicates into the VM delta namespace."""
    ((kind, args),) = atom.items()
    return state[":".join([kind, *map(str, args[:-1])])] == args[-1]


def checkpoints(solver, story, seed, commands, goals):
    """Reconstruct every first simultaneous match from a fresh IR replay."""
    state = {k: v["initial"] for k, v in world.inventory(story.read_bytes()).items()}
    result = {}
    for turn in panel.replay_trace(solver, story, seed, commands):
        state.update((k, v) for k, _, v in model.deltas(turn))
        for name, group in goals.items():
            if name not in result and all(holds(state, f) for f in group):
                if not turn["turn"]:
                    raise ValueError("milestone already true at boot")
                result[name] = turn["turn"]
    return result


def ending(args, game, seed, commands):
    """Check score and ending in a second interpreter."""
    output = plan_study.invoke(
        [args.vm, "-m", "-p", "-w", "240", "-s", str(seed), args.target / f"{game}.z3"],
        "\n".join(commands) + "\n",
    )
    return all(marker in output for marker in plan_study.ENDINGS[game])


def calibrate(args, game, seed):
    """Validate supplied predicates separately from autonomous evaluation."""
    story, guide = plan_study.inputs(args.target, game)
    task = json.loads((args.tasks / f"{game}.json").read_bytes())
    oracle = json.loads(
        plan_study.invoke([args.solver, story, "--" + game, guide, str(seed)])
    )
    if (
        task["story_sha256"] != oracle["story_sha256"]
        or task["terminal_pc"] != oracle["ending_pc"]
        or not ending(args, game, seed, oracle["commands"])
    ):
        raise ValueError("fixture mismatch")
    hits = checkpoints(args.solver, story, seed, oracle["commands"], task["goals"])
    if hits.keys() != task["goals"].keys():
        raise ValueError((game, seed, task["goals"].keys() - hits.keys()))
    return hits


def verify(args, story, seed, row, goals):
    """Check every credited branch and keep the best path distinct from the union."""
    union = set()
    for witness in [*row["witnesses"], row]:
        commands = witness["commands"]
        if len(commands) > args.depth:
            raise ValueError("depth exceeded")
        hits = checkpoints(args.solver, story, seed, commands, goals)
        if hits.keys() != set(witness["achieved"]):
            raise ValueError("inconsistent witness")
        union.update(hits)
    if union != set(row["reached"]):
        raise ValueError("unverified coverage")
    row["first"] = hits
    row["coherent"] = len(hits)
    row["coverage"] = len(union)
    row["missing"] = sorted(goals.keys() - union)


def measure(args, case, arm, limit):
    """Only story bytes, goals, bounds, policy and seed enter the search."""
    game, seed = case
    story = args.target / f"{game}.z3"
    path = args.tasks / f"{game}.json"
    task = json.loads(path.read_bytes())
    row = json.loads(
        plan_study.invoke(
            [
                args.solver,
                story,
                "--puzzles",
                path,
                arm,
                str(limit),
                str(args.depth),
                str(seed),
            ]
        )
    )
    if (row["seed"], row["policy"], row["story_sha256"]) != (
        seed,
        arm,
        task["story_sha256"],
    ) or not 0 < row["probes"] <= limit:
        raise ValueError("invalid puzzle report")
    verify(args, story, seed, row, task["goals"])
    if row["terminal"] and not ending(args, game, seed, row["commands"]):
        raise ValueError("unconfirmed terminal")
    row.update(
        solved=int(row["terminal"]),
        length=len(row["commands"]) if row["terminal"] else None,
    )
    return row


def freeze(args, cases):
    """Bind each release and declarative fixture to both policies."""
    files = [
        args.solver,
        args.vm,
        Path(__file__),
        *(
            Path(m.__file__)
            for m in (panel, world, plan_study, model, budget_score, repair_study)
        ),
    ]
    for game in plan_study.ENDINGS:
        files.extend([args.target / f"{game}.z3", args.tasks / f"{game}.json"])
    inputs = {str(path): repair_study.digest(path) for path in files}
    stories = {
        k: inputs[str(args.target / f"{game}.z3")] for k, (game, _) in cases.items()
    }
    plan = exact_plan(cases, METRICS, paired={"length": "solved"}, censored=True)
    plan.update(
        project="invisisolver",
        scope="development",
        budget=1,
        units=sorted(set(stories.values())),
        stories=stories,
        policies=args.policies,
        gates=["replay"],
    )
    plan["protocol"].update(
        inputs=inputs,
        pystoneburner=version("pystoneburner"),
        probes=args.probes,
        match_work=args.match_work,
        depth=args.depth,
        cases=cases,
    )
    return plan


def main(argv=None):
    """Freeze a deterministic panel or check the independent reference."""
    parser = budget_score.parser_for(__doc__)
    policies = parser.add_mutually_exclusive_group()
    parser.set_defaults(policies=["flat", "milestones"])
    for baseline, candidate in (
        ("milestones", "subsets"),
        ("subsets", "inferred"),
        ("inferred", "access"),
    ):
        policies.add_argument(
            f"--{candidate}",
            action="store_const",
            dest="policies",
            const=[baseline, candidate],
            help=f"compare {baseline} with {candidate}",
        )
    parser.add_argument("--tasks", type=Path, default=Path("tests/puzzles"))
    parser.add_argument("--seeds", type=int, nargs="+", default=[1, 2, 3, 42])
    parser.add_argument("--depth", type=int, default=512)
    parser.add_argument("--probes", type=int, default=20000)
    parser.add_argument("--calibrate", action="store_true")
    parser.add_argument(
        "--match-work",
        action="store_true",
        help="cap each candidate at its reference probe count",
    )
    args = parser.parse_args(argv)
    if min(*args.seeds, args.depth, args.probes) < 1 or len(set(args.seeds)) != len(
        args.seeds
    ):
        parser.error("expected positive bounds and distinct positive seeds")
    cases = {f"{g}-{s}": (g, s) for g in plan_study.ENDINGS for s in args.seeds}
    if args.calibrate:
        result = {key: calibrate(args, *cases[key]) for key in tqdm(cases)}
    else:
        plan = freeze(args, cases)
        work = {}

        def evaluate(key, arm):
            limit = (
                work[key]
                if args.match_work and arm == plan["policies"][1]
                else args.probes
            )
            row = measure(args, cases[key], arm, limit)
            if arm == plan["policies"][0]:
                work[key] = row["probes"]
            return row

        result = budget_score.score_pair(
            args.study,
            plan,
            evaluate,
            cases=cases,
            metrics=METRICS,
        )
    print(json.dumps(result))


if __name__ == "__main__":
    main()
