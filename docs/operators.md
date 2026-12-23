# Single-operator ablation

How much of a winning model can the scheduler reconstruct if an entire action is missing? Each case withholds one rule from a [recovered panel model](ir-panel.md). This includes generated travel, puzzle actions, unused probes and terminal rules. Each run starts from the intact model. The study does not compose successful deletions.

See [object recovery](object-recovery.md) to extend this movement baseline with parent and attribute producers.

## Run

Build the current release solver and run the IR panel first. Activate the [Python environment](stoneburner.md). Use a fresh private output directory when inputs change.

```sh
export RAYON_NUM_THREADS=2
tests/operators.sh target/panel target/operators
tests/operator-losses.sh target/operators/{zork1,planetfall,suspended}
```

Append game names to the first script to run a subset. The summary for each game is in `target/operators/GAME.json`. Its sibling directory contains the frozen plan, Stoneburner ledger and evidence bundles. The plan identifies a case as `sSEED-rID` using the original model's dense zero-based rule ID. Keep the rule inventory and transcripts private.

## What the experiment measures

1. **Control.** Freeze the release, seed, model, native solver, interpreter, Python sources, task and search budget. The intact model must reproduce its verified win and trial count. An empty model must fail. Recovery must leave both controls unchanged.
2. **Deletion.** Remove the command, locations, changes, arrival, duration, goal flag and incident edges. Connect predecessors to successors to preserve the order among surviving rules. Renumber the survivors and remove the demonstration diagnostics. A deletion that still wins counts as `already_solved`.
3. **Repair.** On a miss, pass only the remaining rules, initial parents and static exits to the inference function. Order actor parent writes against that actor's location guards. Account for the final destination of a timed trip. If exactly one location change is missing and a direct exit exists, insert a movement rule and reduce the resulting precedence graph. The native VM checks the proposed transition. Dispatch for addressed robot orders remains unsupported.
4. **Verification.** Run each distinct candidate schedule from boot. Check the ending and score or rank independently in dfrotz. Suspended retains the panel's physical repair objective. Its symbolic reset handler uses the candidate's own prompt. The reset commands lie outside the withheld inventory.

The optional `trial_limit` field in the native regression request bounds total attempted commands over all discrepancy passes, including [cached transitions](regression.md#vm-reuse-and-search-budgets). Here it equals the intact model's work for the same seed. A `trial limit` stop leaves further schedules unexplored. A `no schedule` stop exhausts this model and planner. Neither establishes that the game itself is unsolvable.

## Read a loss

```sh
dir=target/operators/zork1
study=$(jq -er .study "$dir.json")
case_id=$(jq -r 'first(.native.after | to_entries[] | select(.value.solved == 0) | .key)' "$dir/recover/evidence.json")
stoneburner --db "$dir/study.sqlite" explain "$study" recover --coordinate "$case_id" solved
```

The recovery stage records whether the location constraints expose a single gap. `no_gap` means no discontinuity was visible, `ambiguous` means the order or destination was underdetermined, and `no_exit` means no supported move could be grounded. `inserted` records a proposal. Only `inserted/win` counts as a restored win. The withheld class is attached by the evaluator after inference. An opaque rule has no modeled object writes and may still affect timers, globals or parser state.

The target metric counts retained panel operators. Stoneburner protects verified solves, command length and search trials on paired wins. Each release is one sampling unit. A single lost win blocks nomination against the intact control.

## Development results

| Game | Cases | Won after deletion | Restored by insertion | No schedule | Missing producer | Trial limit |
|---|---:|---:|---:|---:|---:|---:|
| Zork I | 393 | 2 | 222 | 115 | 0 | 54 |
| Planetfall | 334 | 12 | 128 | 108 | 0 | 86 |
| Suspended | 268 | 68 | 0 | 0 | 12 | 188 |

Both deletion and recovery were blocked for each release. Every proposed insertion passed independent replay. The three failure columns describe the remaining cases after recovery.

Suspended repeats 67 rules on seeds 1, 2, 3 and 42. The same 17 deletions per seed still won. Every other case produced an ambiguous order. Even the intact model has incomparable actor writes or guards, so the inference function cannot identify a unique transition. Addressed commands would also need robot dispatch. This result leaves the feasibility of recovering individual robot actions open.

## Interpreting the single-player results

| Game | Withheld class | Cases | Won after deletion | Restored by insertion | Still missing |
|---|---|---:|---:|---:|---:|
| Zork I | Movement | 236 | 0 | 222 | 14 |
| Zork I | Other object writes | 149 | 2 | 0 | 147 |
| Zork I | Opaque | 7 | 0 | 0 | 7 |
| Zork I | Terminal | 1 | 0 | 0 | 1 |
| Planetfall | Movement | 156 | 0 | 128 | 28 |
| Planetfall | Other object writes | 101 | 3 | 0 | 98 |
| Planetfall | Opaque | 76 | 9 | 0 | 67 |
| Planetfall | Terminal | 1 | 0 | 0 | 1 |

The two models retain enough context to infer 350 individual moves. These runs share a demonstration and most of the same rules. They do not establish that all 350 moves can be removed together. The final Planetfall approach illustrates the boundary. The next action starts the hand-selected ending and has no location guard. Even a known direct exit lacks a destination requirement in that case.

The largest unresolved group across the two games contains 245 operators with object writes outside movement. The class describes the observed write, which can include incidental changes by other actors. To test recovery there, first look for a surviving consumer that requires a missing parent or attribute value. Rules without such a consumer need additional evidence from handler reads or terminal conditions.

### Check for consumers of an object write

Of those 245 unresolved cases, 161 had a downstream rule testing the same parent value. Another 23 matched an attribute value only. The remaining 61 had neither kind of match. This is a retrospective test of what the model exposes. Repeated writes or alternate producers can make a match incidental. The recovery function never sees the withheld effects.

Run this analysis after the study. The bit sets encode all strict successors, so independent actions cannot count as downstream consumers.

```sh
python - <<'PY'
from collections import Counter, defaultdict
import json
from pathlib import Path

from tools import constraints

for game in ("zork1", "planetfall"):
    rules = json.loads(Path("target/panel", game, "recover.rules").read_bytes())["rules"]
    report = Path("target/operators", game, "recover/evidence.json")
    rows = json.loads(report.read_bytes())["native"]["after"]
    order = constraints.Reachability(constraints.graph(rules))
    reads = defaultdict(int)
    for rule in rules:
        for e in rule["changes"]:
            reads[e["object"], e["field"], e["mask"], e["before"]] |= order.bit[rule["id"]]
    counts = Counter()
    for rule in rules:
        row = rows[f"s1-r{rule['id']}"]
        if row["solved"] or row["diagnostics"]["withheld"] != "object":
            continue
        later = order.rows[rule["id"]]
        fields = {
            e["field"] for e in rule["changes"]
            if later & reads[e["object"], e["field"], e["mask"], e["after"]]
        }
        counts["parent" if 4 in fields else "attribute" if fields else "unknown"] += 1
    print(game, counts)
PY
```
