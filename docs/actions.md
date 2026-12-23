# From lifted code to action rules

The compiler takes a story and a native solver. The audit supplies the panel's command text and actor locations as grounding context. Only the evaluator reads the reference effects, order, durations and winning schedules. The experiment measures how much of an assisted model can be regenerated together.

## Inspect an action

Build the release solver and activate the [study environment](stoneburner.md). Keep all outputs in private ignored storage.

```sh
umask 077
mkdir -p target/actions
python -m tools.action_model target/zork1.z3 >target/actions/schemas.json
python -m tools.action_model target/zork1.z3 --command 'take leaflet' \
  --location 44 64 --goal '[76,"parent",44]' | jq
python -m tools.action_model target/planetfall.z3 --command w --location 52 82 | jq
```

A goal is an object ID, a field (`"parent"` or a zero-based attribute number), and the required value. The query returns matching writes and the equalities needed along each path. The leaflet example gives a transfer into the actor, a test on attribute 17 and an unresolved branch. A caller must still check the branch. The Planetfall example gives the nominal exit and two possible transfers from a destination callback.

* The compiler expands indirect dispatch roots, then inspects grammar handlers and one level of direct helper calls. It infers parser variable roles from transfers shared by GET, DROP and PUT. It retains constants, call sites, write addresses, known dominating tests and skipped branch addresses.
* The parser uses V3 vocabulary, verb aliases, prepositions, adjectives and direction properties. It retains ambiguous nouns. Addressed commands use possible actors initially located in rooms with exits. Visibility, lists, compound orders and changes of parser context remain incomplete.
* A candidate describes one possible write. Different paths can conflict. A guard refers to the point of its read, which can follow an earlier write in the same turn. The output also retains lifted event rules. The only duration estimate for addressed travel uses the shortest path over known endpoints, ignoring door state and conditional availability.

## Compare with the assisted panel

Run the [IR panel](ir-panel.md) first. Use a new output directory when inputs change.

```sh
set -e
umask 077
out=target/action-study
mkdir -p "$out"
for game in zork1 planetfall suspended; do
    panel=target/panel/$game
    python -m tools.zil "$game" >"$out/$game.zil.json"
    python -m tools.action_study "$out/$game" "target/$game.z3" \
        "$panel/recover.rules" "$panel/recover/evidence.json" \
        "$out/$game.zil.json" >"$out/$game.json"
    jq '.decisions, .audit' "$out/$game.json"
done
tests/operator-losses.sh "$out"/{zork1,planetfall,suspended}
```

The private `GAME/seed-N.json` indexes predictions and missing facts by original rule ID. Its source section joins [ZIL](zil.md) diagnostics by bound routine address after prediction. An unmapped owner gives no evidence of source agreement.

* **Coverage** counts distinct parent and individual attribute facts per rule. Any lexical candidate can cover a fact. Compare `covered` to `expected` for recall. Compare `vm_changed` to `vm_predicted` for observed prompt changes on aligned commands. Idempotent and overwritten writes can leave no visible change.
* **Guards** filter predictions against the state immediately before each aligned command. Compare `vm_enabled_changed` with `vm_enabled`. Unresolved branches are left open. Coincidence with a prompt change cannot prove causality.
* **Links** connect a guard to its sole other candidate writer. The `ordered` count checks whether the panel already places the writer before the reader. Initial facts and unmodeled writers can make a link unnecessary. The scheduler only regenerates location edges using the existing [ordering analysis](constraint-ablation.md).
* **Timing** compares the actor, destination and duration of a predicted route with a delayed arrival. Matching these fields leaves intermediate events unverified.

## Direct movement experiment

The reference must reproduce its trial count and independent dfrotz win. The drop arm clears the changes of every uniquely grounded direct exit without a condition, door or recognized redirect. It removes cover edges inferred from those moves. Recovery rebuilds the movement payloads and unique location dependencies together. A possible redirect is detected when a destination callback passes a room constant into a helper that moves an object to that argument. This conservative check can exclude unrelated transfers and miss deeper calls.

The Stoneburner target `learned` counts rules retaining supplied effect payloads. Both interventions retain the command slots, location context and remaining order. The scheduler has the original work budget. Suspended keeps its symbolic reset step. A nomination is development evidence only.

## Direct movement results

Count each rule inventory once. Suspended reuses one inventory across four seeds. The coverage columns include unused probes. The VM column uses aligned seed 1 turns only.

| Release | Parsed / rules | Unique bindings | Covered / supplied facts | Changed / guard-compatible predictions | Replaced moves | Verified wins |
|---|---:|---:|---:|---:|---:|---:|
| Zork I | 383 / 393 | 337 | 344 / 592 | 343 / 601 | 188 | 1 / 1 |
| Planetfall | 312 / 334 | 274 | 170 / 366 | 168 / 299 | 116 | 1 / 1 |
| Suspended | 62 / 67 | 55 | 45 / 86 | 28 / 68 | 18 | 4 / 4 |

The drop arm lost every win. Recovery regenerated 322 movement payloads and restored 60 cover edges. All six schedules won within the reference budgets. Each ledger nominated recovery and blocked deletion.

The initial experiment treated every direct exit as a final arrival. Planetfall exhausted its budget at depth 312. Its Station 384 entry handler can move the actor again depending on game state. The binary exposes both helper calls and the ZIL routine confirms their purpose. Screening for this pattern across the panel excluded one Planetfall move and two Zork I moves. The direct movement experiment retains those three supplied effects. The same development cases informed the fix and its evaluation.

The broader predictions still miss 485 of 1,044 supplied facts. Only six of fourteen timed arrival rules matched the shortest-path estimate. Zork I and Suspended lack verified source object layout mappings.

## Guarded outcomes

Run the comparison above with a fresh output directory for each configuration. Append `--classes transfer toggle` to the action study command for the object experiment. Use `--classes movement redirect transfer toggle` to replace all four classes together. Omitting the option selects direct movement alone.

Selection uses a unique parse and a known actor location. The compiler reads the story and command context before the evaluator inspects the demonstrated result. Three additional classes use alternatives.

| Class | Selection | Candidate outcomes |
|---|---|---|
| Transfer | Handler moves the direct object | Parent changes from the handler or object callback, including removal |
| Toggle | No such move and a flag write guarded by the opposite value | That flag change or a flag change from the direct object's callback |
| Redirect | A direct exit with a possible onward transfer | Nominal destination or an actor destination passed to a movement helper |

The drop arm clears the selected payloads. The recovery arm replaces each with a list of `outcomes`. Each alternative has an object, field, mask, required final value (`after`) and an array of masked `guards`. Parent comparisons use field 4 and mask 255. The scheduler requires at least one alternative with true guards and an unsatisfied result at the initial prompt. It runs the command through the next prompt, including any callbacks and scheduled events. The **same alternative** must have been enabled and must now hold. Fixed changes still apply. Terminal commands without a following prompt cannot witness an alternative.

This lets the scheduler test the final state while the interpreter resolves branches. For example, Planetfall moves actor 52 from room 82 to 146 and then to 237 in the same turn. The Station 384 entry callback invokes the same movement helper as the original move. The surviving parent is 237. The solver can now accept this transition without a hand-supplied destination.

### Inspect the evidence

```sh
jq '.rules[] | select(.outcome.class == "redirect") | {outcome,chains}' \
    "$out/planetfall/seed-1.json"
jq '.rules[] | select(.counters | length > 0) | {counters,chains}' \
    "$out/planetfall/seed-1.json"
```

Each chain groups ordered writes to one field. The audit checks continuity and compares the first and last values with a separate prompt memory diff. `other` counts changes outside those chains. The counters section links tested updates to later object instruction sites in the same callback. A shared PC and callback establish execution evidence only. The audit does not infer a timer's firing conditions from that coincidence.

`CLASS_matched` counts aligned rules with at least one enabled outcome that changed as required. `CLASS_unique` counts aligned rules with exactly one distinct enabled result. Several compatible outcomes can remain until execution. A predicate can accept an incidental change, and reading a guard at the initial prompt can miss a condition established mid-turn. The model still depends on the VM to resolve these cases. The replay chains and counters are audit evidence only.

### Guarded replacement results

Each row counts distinct model slots once. The VM check column counts individual parent and attribute differences on aligned seed 1 commands, including autonomous changes. The four Suspended schedules share one inventory.

| Release | Transfers | Toggles | Redirects | Total with direct movement | VM check | Trials per winning schedule |
|---|---:|---:|---:|---:|---:|---:|
| Zork I | 70 | 11 | 2 | 271 / 393 | 824 / 824 | 726 |
| Planetfall | 15 | 9 | 1 | 141 / 334 | 487 / 487 | 4,316 |
| Suspended | 13 | 0 | 0 | 31 / 67 | 149 / 149 | 2,556 |

Removing just the 118 object payloads exhausted the trial budgets on Zork I and Planetfall. Suspended lost a required parent producer on every seed. Replacing those payloads restored all six verified wins. The combined experiment also lost every win on deletion and restored all six with 443 generated payloads. Each recovery was nominated on the development panel.

Across 777 aligned seed 1 turns, 4,972 ordered writes composed to 1,460 net field changes. All agreed with the prompt diff. Eight turns contained a tested counter followed by an object write in the same callback. Of 121 selected transfers, toggles and redirects, 106 had one distinct enabled result before execution. All 121 had a matching result at the next prompt.

These results measure the scheduler's ability to use partial outcomes. For example, taking a board can remove the direct object and put another object in inventory. A predicted removal can suffice for the scheduler even when the new inventory item was missing from its prediction. The interpreter carries that additional effect forward. Complete action discovery still requires command selection, richer branch conditions, timing and ordering.
