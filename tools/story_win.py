"""Plan and independently replay a full game from one trusted V3 story."""

import argparse
from hashlib import sha256
import json
from pathlib import Path
from tempfile import TemporaryDirectory

from tools import (
    blind_game,
    blind_suspended,
    blind_zork1,
    blind_zork3,
    endings,
    plan_study,
    suspended,
)

POLICIES = {
    endings.PLANET: ("planetfall", blind_game.plan),
    endings.ZORK: ("zork1", blind_zork1.plan),
    "b637a242865d059890184164ce8dec28554cc80901dcbf26c740b2d1ed0d4eb8": (
        "zork3",
        blind_zork3.plan,
    ),
    suspended.DIGEST: ("suspended", blind_suspended.plan),
}


def solve(args):
    """Select a release by content and replay only the committed inputs."""
    data = args.story.read_bytes()
    digest = sha256(data).hexdigest()
    if digest not in POLICIES:
        raise ValueError("unsupported story release")
    game, policy = POLICIES[digest]
    with TemporaryDirectory() as temp:
        story = Path(temp) / "story.z3"
        story.write_bytes(data)
        report = {}
        commands = policy(story, args.solver, args.seed, report=report)
        transcript = plan_study.invoke(
            [args.vm, "-m", "-p", "-w", "240", "-s", str(args.seed), story],
            "\n".join(commands) + "\n",
        )
    markers = plan_study.ENDINGS[game]
    if not all(marker in transcript for marker in markers):
        raise ValueError(("unverified ending", game, args.seed, transcript[-500:]))
    return {
        **report,
        "game": game,
        "story_sha256": digest,
        "seed": args.seed,
        "commands": commands,
        "ending": markers,
        "solved": True,
    }


def main(argv=None):
    """Write a private JSON witness after both ending checks succeed."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("story", type=Path)
    parser.add_argument("--seed", type=int, default=1)
    parser.add_argument(
        "--solver", type=Path, default=Path("target/release/invisisolver")
    )
    parser.add_argument("--vm", type=Path, default=Path("/usr/games/dfrotz"))
    args = parser.parse_args(argv)
    if not 0 < args.seed < 2**32:
        parser.error("expected a positive 32-bit seed")
    print(json.dumps(solve(args)))


if __name__ == "__main__":
    main()
