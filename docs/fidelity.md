# Transition fidelity at a prompt

Measure how well the [action model](actions.md) predicts the next VM state and whether an observed change identifies a command binding. Use the [release build](../README.md#build-and-run), [study environment](stoneburner.md) and verified [panel](ir-panel.md). Keep reports private. They include command text, decoded effects and execution addresses.

```sh
set -e
umask 077
for game in planetfall zork1 suspended; do
    python -m tools.fidelity target/$game.z3 \
        target/quality-panel/$game/recover/evidence.json >target/fidelity-$game.json
    jq '.seeds[].counts' target/fidelity-$game.json
done
jq '.seeds["1"].turns[248]' target/fidelity-planetfall.json
```

## Protocol

Compile schemas from the story before reading the demonstration. Initialize state from the story image and boot deltas. Score the next command with the actual pre-command state. The two single-player fixtures supply the player ID. Addressed commands use the actor named in the command and a location read from the pre-state. Suspended includes the assisted reset commands. The file hashes bind the input evidence, solver, story and tools to the report. Use matching evidence because the panel row lacks a separate story hash.

From the same prompt, [fork the VM](ir.md#replay-without-static-analysis) for one alternate command. Repeat the previous command unless identical, then use look. Use inventory for a duplicate look. The first alternate defaults to look. This deterministic control tests whether effects persist outside their demonstration context. An alternate can be perfectly valid. Only mainline changes advance the next state.

## Metrics

* **Object prediction.** Compare net parent and attribute changes as sets of object, field and value triples. Instantiate grammar handler writes and unconditional direct exits. Filter guards at the preceding prompt and remove idempotent writes. The baseline omits overrides, redirects and timed arrivals. The primary prediction is the union across lexical alternatives. `parse_exact_changed` separately credits any matching parse. Within a parse the union can include incompatible sites. Neither metric proves path feasibility.
* **Coverage.** `changed` counts turns with a nonempty object delta. `exact_changed` requires every such change and no extras. `empty_false_positive` counts turns without an object change for which the model predicted one. `full_exact_changed` also requires agreement on all reported globals, properties, child and sibling links. The baseline does not predict these fields. This includes parser scratch data and excludes unreported VM state.
* **Guards.** The candidate universe is the set of non-idempotent grounded effects before filtering. An effect passes if any candidate satisfies its extracted guards. The positive label is presence in the final object delta. This measures the predictive value of the filter, including unguarded sites. A later overwrite can hide a successful branch. Use `guard_tp / (guard_tp + guard_fp)` for precision and `guard_tp / (guard_tp + guard_fn)` for recall. The `object` counts additionally charge missed effects outside the candidate universe. Undefined ratios have zero denominator.
* **Inversion.** For a known actor, index unconditional exits and unify changed addresses and values with parameterized write sites. The inverse receives the pre-state and observed object delta. Require all parameters bound by one witness. Compare with the reference grammar routine, direct and indirect objects and direction only on unambiguous parses with a known actor and a changed object. `inverse_hit` credits inclusion, `inverse_exact` also requires the forward object projection under that binding to match the entire delta, and `inverse_exact_unique` requires a single surviving exact binding. This does not recover surface wording or prove the VM accepts the inferred command.
* **Events.** The forecast assumes one tick, tests the containment guard and wrapping counter, and excludes random effects. Compare distinct routine and object-write instruction pairs per turn against table dispatch into statically identified registered routines outside grammar roots. Repeated writes count once per site. Registration identifies possible callbacks. Some autonomous activity may escape this classification.
* **Omissions.** `last_writes` attributes each missed net change to its final observed object instruction. Table-loaded roots are grouped by grammar or registration. Overlap and unknown tables remain separate, as do other indirect calls and writes without recorded dispatch. A writer can affect several fields. These counts therefore differ from event site counts.

## Development results

The six mainlines contain 955 commands and the isolated branches add 955 alternatives. Suspended results below apply individually to seeds 1, 2, 3 and 42. The other releases use seed 1.

| Game | Exact object turns / changed | Correct / predicted facts | Correct / observed facts | Inverse hit / eligible | Exact inverse | Unique exact inverse |
|---|---:|---:|---:|---:|---:|---:|
| Planetfall | 65 / 260 | 168 / 281 | 168 / 487 | 141 / 210 | 61 | 11 |
| Zork I | 82 / 390 | 346 / 417 | 346 / 824 | 273 / 334 | 75 | 23 |
| Suspended | 2 / 56 | 28 / 39 | 28 / 163 | 13 / 39 | 2 | 0 |

No mainline turn had an exact full reported delta. The alternate commands produced exact object predictions on 11 of 72 changed Planetfall turns, 5 of 248 in Zork I and 0 of 43 in Suspended. On Planetfall's 262 alternate turns without an object change, 40 had a false prediction.

| Game | Missed object facts | Registered dispatch | Grammar dispatch | Other | Event sites predicted correctly / observed |
|---|---:|---:|---:|---:|---:|
| Planetfall | 319 | 119 | 140 | 60 | 2 / 118 |
| Zork I | 478 | 286 | 143 | 49 | 0 / 1,985 |
| Suspended | 135 | 104 | 14 | 17 | 0 / 51 |

Planetfall's extracted guard filter retained 168 of 170 correct grounded candidates, but also passed 113 incorrect ones. Its precision was 59.8% and recall 98.8% within that candidate set. Against all 487 observed object changes, recall was 34.5%. The guard filter cannot recover a missing candidate.

On turn 248 the inverse query for removing the fused part suggests a plain pickup. It misses the tool argument and the change to attribute 16. Planetfall turn 249 illustrates why one matching write is insufficient. Inversion recovers routine 50916 and objects 84 and 176. Forward prediction moves the component into the cube. The callback also sets attribute 16 of object 84 at PC 75412 and the prompt delta includes the course-control repair flag, global 55. Neither appears in the prediction. The [victory slice](victory-slice.md) already identifies the flag writer. Connecting that handler's guarded effects to the command is a concrete test for a correlated transition model.
