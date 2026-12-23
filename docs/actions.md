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

## Replacement experiment

The reference must reproduce its trial count and independent dfrotz win. The drop arm clears the changes of every uniquely grounded direct exit without a condition, door or recognized redirect. It removes cover edges inferred from those moves. Recovery rebuilds the movement payloads and unique location dependencies together. A possible redirect is detected when a destination callback passes a room constant into a helper that moves an object to that argument. This conservative check can exclude unrelated transfers and miss deeper calls.

The Stoneburner target `learned` counts rules retaining supplied effect payloads. Both interventions retain the command slots, location context and remaining order. The scheduler has the original work budget. Suspended keeps its symbolic reset step. A nomination is development evidence only.

## Development results

Count each rule inventory once. Suspended reuses one inventory across four seeds. The coverage columns include unused probes. The VM column uses aligned seed 1 turns only.

| Release | Parsed / rules | Unique bindings | Covered / supplied facts | Changed / guard-compatible predictions | Replaced moves | Verified wins |
|---|---:|---:|---:|---:|---:|---:|
| Zork I | 383 / 393 | 337 | 344 / 592 | 343 / 601 | 188 | 1 / 1 |
| Planetfall | 312 / 334 | 274 | 170 / 366 | 168 / 299 | 116 | 1 / 1 |
| Suspended | 62 / 67 | 55 | 45 / 86 | 28 / 68 | 18 | 4 / 4 |

The drop arm lost every win. Recovery regenerated 322 movement payloads and restored 60 cover edges. All six schedules won within the reference budgets. Each ledger nominated recovery and blocked deletion.

The initial experiment treated every direct exit as a final arrival. Planetfall exhausted its budget at depth 312. Its Station 384 entry handler can move the actor again depending on game state. The binary exposes both helper calls and the ZIL routine confirms their purpose. Screening for this pattern across the panel excluded one Planetfall move and two Zork I moves. Those three retain their supplied effects. The same development cases informed the fix and its evaluation.

The broader predictions still miss 485 of 1,044 supplied facts. Only six of fourteen timed arrival rules matched the shortest-path estimate. Zork I and Suspended lack verified source object layout mappings. Resolving the guards on callback paths and composing writes through the next prompt would address the observed redirect without relying on its supplied outcome.
