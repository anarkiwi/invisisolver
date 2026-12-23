"""Replay one counterfactual command from each mainline prompt in a single VM run."""

from tempfile import NamedTemporaryFile

from tools.panel import trace_report


def paired(solver, story, seed, commands, alternates):
    """Return mainline turns including boot and one independent probe per command."""
    if len(commands) != len(alternates):
        raise ValueError("expected one fork command per trace command")
    if any(not cmd.strip() or "\n" in cmd or "\r" in cmd for cmd in alternates):
        raise ValueError("expected single nonempty fork commands")
    with NamedTemporaryFile(dir=story.parent, mode="w", encoding="utf8") as stream:
        stream.writelines(f"{cmd}\n" for cmd in alternates)
        stream.flush()
        trace = trace_report(solver, story, seed, commands, [f"--forks={stream.name}"])
    probes = trace["forks"]
    if (
        trace["fork_checks"]["mismatches"]
        or len(probes) != len(alternates)
        or any(
            row["turn"] != i or row["command"] != cmd.strip()
            for i, (row, cmd) in enumerate(zip(probes, alternates), 1)
        )
    ):
        raise ValueError("unverified counterfactual trace")
    return trace["turns"], probes


def forks(solver, story, seed, commands, alternates):
    """Return probe turns with a prompt flag indicating whether input can resume."""
    return paired(solver, story, seed, commands, alternates)[1]
