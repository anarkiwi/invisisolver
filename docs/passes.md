# Bidirectional passes over V3 predicates

This experiment asks whether the story and one [terminal instruction](victory-slice.md) can connect the opening prompt to the goal. Inference uses the binary, seed and first VM prompt. An optional probe replays waits and exits. Only the separate audit sees a winning sequence.

## Reproduce

Use the [study environment](stoneburner.md), release solver and [assisted panel](ir-panel.md) under `target/quality-panel`. Keep reports private. The three addresses identify the promotion output, the barrow output and the terminal call after both reset checks. The preceding Suspended output lacks the two reset guards.

```sh
umask 077
set -e
for pair in planetfall:78302 zork1:43093 suspended:54670; do
    game=${pair%:*}
    seeds=1
    if [ "$game" = suspended ]; then seeds="1 2 3 42"; fi
    for seed in $seeds; do
        out=target/passes-$game-$seed
        python -m tools.passes target/$game.z3 ${pair#*:} --seed "$seed" --wait-limit 10 >"$out.json"
        python -m tools.pass_audit target/$game.z3 "$out.json" target/quality-panel/$game/recover/evidence.json --seed "$seed" >"$out-audit.json"
        jq -c '[.seed,.baseline[-1].joined,.passes[-1]]' "$out.json"
    done
done
```

## Read the graph

Each `predicates` index names one condition. A physical condition tests field membership in `values`, inverted when `exclude` is true. A scope condition asks for access to any listed object. An option is a potential producer with conjunctive `needs` indices. The alternatives for a predicate are disjunctive. The entry at `goal` represents execution of the selected site.

1. Collect the producer closure of the goal from the lifted handlers. Include constant returns from direction routines, exits, door tests, initial containment, parser object arguments and dispatch owners. Infer the open bit from the grammar's opening handler. Use global zero as the room on this panel.
2. Start forward propagation with boot facts and backward propagation with the goal. Each layer visits new demands in reverse and decrements the outstanding prerequisite counts of producers in the forward direction. An unsupported cycle cannot seed itself. An option with an unresolved condition or conflicting field requirements cannot fire.
3. Assign each supported predicate the minimum over producers of one plus the maximum prerequisite level. Boot facts have level zero. Follow `earliest` options to see the tied minimum-depth derivations. The levels measure dependency depth. They omit travel duration, resource consumption and interference across branches.
4. With `--wait-limit`, observe door openings during the requested wait prefix and replay candidate starting exits from boot. Verify the room transition on the exit turn. Add observations to the graph and repeat propagation. Compare `baseline` and `passes`. The bound of ten waits was chosen with knowledge of the development case. Neither the trigger turn nor the direction is an inference input.
5. Audit against VM prompt deltas from the supplied panel commands. A match means a predicate became true on that turn. Several predicates can match one turn. A match cannot establish which producer ran or whether its effect was necessary. The audit checks the report digest and seed. The panel evidence lacks an independent story digest.

Per layer, `joined` counts predicates reached from both ends, including scope, returns and boot facts. `missing_producers` counts noninitial demands with no options. `alternatives` counts demands with multiple options. `unresolved` and `incompatible` count options with gaps and conflicting tests respectively. The two sets may overlap. Reverse propagation includes blocked options to expose their requirements. All counts are restricted to the backward closure.

## Development results

| Story | Seed | Demands | Joined before probe | Joined after probe | Joined physical facts true at boot | Additional joined physical facts seen on replay |
|---|---|---:|---:|---:|---:|---:|
| Planetfall | 1 | 289 | 85 | 87 | 70 | 9 of 10 |
| Zork I | 1 | 244 | 62 | 62 | 41 | 2 of 3 |
| Suspended | 1, 2, 3, 42 individually | 99 | 10 | 10 | 10 | 0 of 0 |

Planetfall's bulkhead opened on the eighth wait. Both `p` and `in` reached the escape pod on turn nine. This adds the open door and room access. It leaves the webbing and landing sequence unresolved. The nine additional physical predicates seen on replay matched five distinct first turns (8, 57, 97, 212 and 272). The replay established communications, course control and defense on turns 165, 249 and 265 respectively. All three repairs remain backward-only. The course-control branch still lacks access to the cube and replacement, opening the lid and removing the fused part. The communications branch also has an unresolved comparison between two globals.

No terminal predicate became reachable. No complete plan or [erased operator schedule](erasure.md) was reconstructed. The graph is independent of the five components in the deletion study. Shared replay turns alone cannot certify a bridge between them. The incumbent scheduler and search policy are unchanged.

Scope through containment ignores closed containers and later transfers. A handler owner or argument in scope does not prove the command parses. Dominating tests can read different memory versions, so simultaneous conflicts are diagnostic. Computed writes, unbound inputs and complex predicates can block valid paths. The present VM feedback step covers opening doors at the starting room. It does not refine arbitrary failed plans or infer general callback timing.

## Check overlap with the deletion study

Use the frozen joint cases from [operator erasure](erasure.md), substituting their directory for `target/erase1`. Align only after inference. A turn match would warrant inspecting the underlying field and producer before claiming any reconstruction.

```sh
python - <<'PY'
import json
from pathlib import Path
from tools.constraints import positions

for game in ("planetfall","zork1","suspended"):
    base = Path("target/quality-panel") / game
    rules = json.loads((base / "recover.rules").read_bytes())["rules"]
    rows = json.loads((base / "recover/evidence.json").read_bytes())["native"]["after"]
    plan = json.loads(Path(f"target/erase1/{game}/plan.json").read_bytes())
    for case, (seed, removed) in plan["cases"].items():
        if not case.startswith("joint-"):
            continue
        audit = json.loads(Path(f"target/passes-{game}-{seed}-audit.json").read_bytes())
        hits = {t for r in audit["matches"] if r["group"] == "joined" and not r["boot"] for t in r["turns"]}
        turns = positions(rules, rows[f"seed-{seed}"]["commands"])
        erased = {turns[i]+1 for i in removed if i in turns}
        print(game, seed, len(removed), len(erased), sorted(hits & erased))
PY
```

All withheld actions aligned in these replays. None of the physical demands that were false at boot and attained a forward level became true on a withheld turn (Planetfall 0/25, Zork I 0/83, Suspended 0/13 per seed). This check excludes already true facts, changes invisible across a prompt boundary and synthetic scope predicates.
