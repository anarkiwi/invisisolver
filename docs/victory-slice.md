# Trace a winning output back to its producers

The only assisted input beyond the release binary is the byte address of a known output instruction. The analysis uses the static IR, grammar and object dispatch tables. The comparison below uses the private source and winning replay after extraction.

## Run

Use the [study environment](stoneburner.md) and a release build. Keep the generated graph private.

```sh
umask 077
python -m tools.victory_slice target/planetfall.z3 78302 >target/solution.json
jq '.sites[.output].guards[].reads[]' target/solution.json
jq '.sites["75280:75409"].guards[].reads[] | del(.templates,.indirect_candidates)' target/solution.json
pytest tools/test_victory_slice.py
```

Follow each read's `writers` into `sites`. Guards on a single site hold together. The writers of a field are alternatives. The graph preserves cycles and includes data dependencies of computed writes. A literal store or return incompatible with a direct predicate is excluded. A computed value remains a candidate. The initial value is the story image before boot. A matching initial value can change before the read.

The graph retains the branch direction, instruction address and routine-local expression definitions. Resolve `ref` in `definitions` under the site's routine. A direct call links to its argument site and possible returns. The dispatcher that copies its second and third arguments into the inferred direct and indirect object slots identifies the action slot through its first argument when unique. Grammar templates are candidates with the original syntax bytes. Dictionary aliases and object scope still affect parsing.

## Planetfall release 39

The promotion output requires callback argument 6 and three nonzero globals. Each has one compatible literal writer. The names below come from the source comparison.

| System | Global | Writer PC | Selected conditions recovered from the binary |
|---|---:|---:|---|
| Course control | 55 | 75409 | PUT good bedistor into open, undamaged cube with fused bedistor absent |
| Defense | 59 | 74650 | PUT good board into open access panel with its full flag clear |
| Communications | 117 | 72022 | Funnel as indirect object, chemical matches required value, remaining count zero after decrement |

The cube starts closed with object 71 inside. The opening writer is at 75295. The exclusion of parent 176 rules out the write that puts object 71 back. The remaining concrete move at 75524 transfers it to the player and requires action 76 with indirect object 129, the pliers. Installation binds direct object 84 and indirect object 176. Closing the cube is absent from the repair guard.

In the [assisted replay](ir-panel.md), commands 101 and 199 acquire the replacement and tools. Commands 247–250 open the lid, remove the fused part, install the replacement and close the cube. Both opening and removal must have taken effect by installation. The two guards alone give no relative order between opening and removal. The graph identifies the pliers argument but leaves the grammar's possession requirement and acquisition plan unresolved.

## Limits

Only dominating outcomes are extracted. Reconverging alternatives, intervening writes and caller-specific bindings can affect feasibility. Unresolved selectors stop expansion. Possible indirect writes are listed separately and excluded from the fixed point. Property and callback labels identify dispatch candidates. Scheduling events, establishing parser scope and reaching a room require additional reasoning. The graph does not supply a plan to the scheduler or restore an [erased win](erasure.md).

For example, running the same command on `target/zork1.z3 43093` exposes the room callback argument alone. Tracing the path into the room requires connecting the dispatch site to movement and its enabling conditions.
