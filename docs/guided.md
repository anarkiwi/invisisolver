# Guided wins in Suspended and Zork I–III

These Rust policies use the puzzle sequence from human walkthroughs. They read the seeded interpreter state and issue player commands. The Zork policies can restore earlier prompts to try alternative timings. A fresh dfrotz process needs only the successful commands and seed. The generic planner remains unchanged.

The [shared planning IR](plan-ir.md) defines the executable policies for these four games and Planetfall. Use `--show-plan` to inspect one or `--plan=FILE` to run an edited copy.

## Run

Follow the [build instructions](../README.md#build-and-run). Run `tests/guide-fixtures.sh` to refresh missing walkthroughs in an existing checkout. The script verifies SHA-256 digests for [Suspended](https://www.ifarchive.org/if-archive/infocom/hints/solutions/suspended.txt) and [Jericho’s game information](https://github.com/microsoft/jericho/blob/aa11f7724523e53a5f10adfd31089d8de8ff67d9/jericho/game_info.py). The Zork policies parse the walkthrough strings as data. No Python code from that file runs.

To solve and verify all four titles, install jq and dfrotz 2.54 at `/usr/games/dfrotz`. The first argument selects the game. Remaining arguments are positive seeds, defaulting to 1.

```sh
set -e
for game in suspended zork1 zork2 zork3; do
    tests/guided-solve.sh "$game" 1 2 3 42
done
```

Each run writes JSON, a command file and a transcript under `target/guided/GAME`. Keep them private. For the solver alone, use the following commands.

```sh
umask 077
solver=target/release/invisisolver
"$solver" target/suspended.z3 --suspended target/oracle/suspended.txt 42 >target/robots.json
for game in zork1 zork2 zork3; do
    "$solver" "target/$game.z3" "--$game" target/ablation/zork1.jericho 42 >"target/$game.json"
done
```

The JSON includes story and guide hashes, seed, winning instruction address, score or rank, commands and probe count. Probes include speculative commands discarded by checkpoint restoration. A command may consume multiple game turns. The native checks require the pinned ending instruction and the maximum score or rank. Independent replay checks both the ending text and the reported result. Set `INVISISOLVER_TRACE=1` to log command index, room and input on stderr, including discarded attempts.

## Game-specific decisions

* **Suspended, release 8.** Execute the numbered robot orders. Capture the six-letter reset code from the live camera report. Prepare the panel before the last cable exchange, then bind the two three-letter circle labels to the code. Completion requires rank 1.
* **Zork I, release 119.** Vary the timing of the cellar descent and thief encounter using greetings from a safe prompt. Require a clear troll room and wait for the thief to deposit the egg, painting and trunk. Attack until the thief is gone. Drop the knives before collecting treasure to accommodate reduced carrying capacity after injury. Require 350 points and entry to the barrow.
* **Zork II, release 63.** Detour through Shallow Ford, follow carousel exits by actual room, check supplies between stages, monitor balloon movement and read the baseball diamond’s direction table. Retry departures from the carousel when the Wizard interferes. If that fails, move the delay to the initial prompt before using lamp power. Adapt the wand command to this release. Require 400 points and the landing beyond the wizard.
* **Zork III, release 25.** Cache the bread and cross the aqueduct before waiting for the old man. Check the lake inventory, Scenic Vista, sailor, shadow encounter, time machine and guard movements. Verify the required possessions before issuing orders to the Dungeon Master. Require the completed quest and 7/7 potential.

The policies rely on the exact story and walkthrough hashes. They can fail if an encounter cannot be resolved within the policy’s search limits. A failed solve exits with an error. See also [Planetfall](planetfall.md) and the separate [assisted IR experiments](ir-panel.md).

## Development verification

The release build passed the following independent replays for seeds 1 through 100. The same seeds informed development. Results apply to these pinned files and seeds.

| Game | Verified wins | Result | Commands | Distinct plans | VM probes |
|---|---:|---|---:|---:|---:|
| Suspended | 100/100 | Rank 1 | 71 | 52 | 71 |
| Zork I | 100/100 | 350/350 | 395–514 | 75 | 395–2,825 |
| Zork II | 100/100 | 400/400 | 271–357 | 100 | 271–18,899 |
| Zork III | 100/100 | 7/7 | 244–339 | 100 | 244–606 |

To repeat the panel in Bash, substitute `{1..100}` for the seed list in the verification loop. The two protected Stoneburner suites compared the default exact policy with the saved reference at `bedc6ee`. Both returned `retain` without losses. Those suites check the shared solver. The independent replays test these game-specific policies.
