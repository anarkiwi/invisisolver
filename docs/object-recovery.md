# Recovering a missing object change

Use the same [single-operator deletions](operators.md) and the same [IR panel](ir-panel.md) for both studies. The first run recovers movement. The second adds object repair only after the deletion loses and the movement procedure declines to insert a move.

## Compare the studies

Use the current release binary and the [Stoneburner environment](stoneburner.md). Use fresh output directories, including when any source digest changes.

```sh
export RAYON_NUM_THREADS=2
tests/operators.sh target/panel target/operators
tests/operators.sh --objects target/panel target/fields
tests/operator-losses.sh target/fields/{zork1,planetfall,suspended}
for game in zork1 planetfall suspended; do
    before=target/operators/$game
    after=target/fields/$game
    jq -s -f tests/object-report.jq "$before/plan.json" "$after/plan.json" \
        "$before/recover/evidence.json" "$after/recover/evidence.json" \
        "$before/drop/evidence.json" "$after/drop/evidence.json"
done
```

The paired report checks the story, supplied model, seed tasks, interpreter, evidence, case IDs and deletion measurements. A changed command sequence or trial count on any previous win fails the comparison. The Stoneburner decision within each study still compares the candidate with the intact model. Keep the reports private.

## How a command is recovered

1. **Find a missing value.** Read parents and attribute bits at the boot prompt. Order writes to each field by the retained dependencies. Skip a field with incomparable writes. A prior value that disagrees with a consumer's required input identifies a possible missing transition. Split composite attribute masks into individual bits.
2. **Check the failed schedule.** A bounded native failure records unsatisfied object guards at the deepest reached depth. Each tuple gives the surviving rule ID, object, byte field and differing bits. Require a match on the same consumer and field. This filters gaps caused by incidental changes during regenerated movement. The deepest prompts may come from different search branches.
3. **Ground a producer.** Resolve the actor and room through containment. For parent transfers, use GET, DROP and PUT IN forms with lifted move sites. For flags, find a unary handler writing the requested bit on its direct object. Decode noun and adjective forms from story data. Include the actor for robot orders. Only a single grounded proposal advances.
4. **Schedule and verify.** Place the new rule after the prior writer, before the consumer and before the last applicable departure. Require its predicted change in the native VM. Run the resulting schedule independently in dfrotz and check both ending and score or rank. A repair gets the same scheduler trial limit as the intact control. Trials exclude the earlier deletion search, static analysis and final replay.

The inference function receives the stripped model, boot state, native failure observations, story and lifted handlers. The evaluator keeps the deleted rule for retrospective labels. No command is copied from the hidden rule. A command can also occur elsewhere in the retained model.

## Inspect a decision

```sh
dir=target/fields/zork1
jq '.native.after | to_entries[] | select(.value.diagnostics.stage=="object")
    | {case: .key, solved: .value.solved, repair: .value.diagnostics.repair}' \
    "$dir/recover/evidence.json"
```

The repair record counts candidate discontinuities, matches to blocked guards, resolved locations and grounded proposals. A single proposal also includes the synthesized rule and consumer ID. The ID refers to the renumbered model. The case key identifies the original deletion.

Static grammar and vocabulary matching cannot prove parser scope or all handler conditions. A missing action can also prevent reaching its consumer, change the clock or affect a global outside the rule model. Those failures can leave no matching object guard at the deepest prompt.

## Development results

| Release | Cases | Wins with movement recovery | Object proposals | Additional wins | Total wins |
|---|---:|---:|---:|---:|---:|
| Zork I | 393 | 224 | 18 | 12 | 236 |
| Planetfall | 334 | 140 | 11 | 2 | 142 |
| Suspended | 268 | 68 | 24 | 8 | 76 |
| **Total** | **995** | **432** | **53** | **22** | **454** |

All prior winning commands and trial counts were preserved. Of the new wins, 21 restored a parent assignment and one restored an attribute. Nine used a different command spelling or synonym from the deleted rule. Suspended's eight wins cover two pickups in different rooms across four seeds. Each release still lost cases against the intact model, so Stoneburner blocked both arms.

### Original single-player targets

The [consumer audit](operators.md#check-for-consumers-of-an-object-write) identified 184 deletions in which some other rule required an observed write. The following retrospective breakdown checks for the actual withheld effect at each step. The online inference function cannot use this test because it never sees the deleted rule.

| First stopping point or result | Zork I | Planetfall |
|---|---:|---:|
| No matching transition in the ordered field history | 17 | 0 |
| No matching failed guard at maximum search depth | 42 | 26 |
| No supported actor and room binding | 48 | 19 |
| No unique command | 3 | 0 |
| No schedule after insertion | 3 | 4 |
| Trial limit after insertion | 3 | 5 |
| Verified win | 12 | 2 |

A field match alone can reflect an autonomous actor. The location step also excludes transfers where neither endpoint is a modeled actor. A useful follow-up is to record failed guards earlier in search and distinguish prerequisites from changes that happen during ordinary travel. Compare that extension on the same deletions with work protected.

### Verify the proposed writes

Run after the paired report. For each new win this checks that a command with the generated spelling made the predicted masked change in a fresh trace, and that the change also appears in the withheld rule. This checks one effect. The complete set of side effects can differ.

```sh
python - <<'PY'
import json
from pathlib import Path
from tqdm import tqdm
from tools import panel

for game in ("zork1", "planetfall", "suspended"):
    study = Path("target/fields", game)
    cases = json.loads((study / "plan.json").read_bytes())["cases"]
    rules = json.loads(Path("target/panel", game, "recover.rules").read_bytes())["rules"]
    rows = json.loads((study / "recover/evidence.json").read_bytes())["native"]["after"]
    wins = {k: r for k, r in rows.items() if r["solved"] and r["diagnostics"]["stage"] == "object"}
    for key, row in tqdm(wins.items(), desc=game, unit="win"):
        seed, index = cases[key]
        producer = row["diagnostics"]["repair"]["producer"]
        effect, = producer["changes"]
        assert effect in rules[index]["changes"], key
        turns = panel.replay_trace("target/release/invisisolver", Path(f"target/{game}.z3"), seed, row["commands"])
        assert any(t["command"] == producer["cmd"] and effect in panel.changes(t) for t in turns), key
PY
```
