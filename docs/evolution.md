# Genetic reconstruction of Planetfall plans

The [native search](../src/evolve.rs) accepts a story and a private task.
The [compiler and study runner](../tools/evolution.py) use the pinned
[Planetfall guide](planetfall.md), seed 1, the static map and a labelled
terminal instruction. This is an assisted ordering experiment. The default
solver is unchanged.

## Reproduce

Use the [study environment](stoneburner.md) and dfrotz. Keep the entire
output directory private. Use a fresh directory if inputs change.

```sh
umask 077
out=target/evolution-study
python -m tools.evolution "$out" --compile
python -m tools.evolution "$out" --budget 50000
python -m tools.evolution "$out" --study --seeds 1 2 3 --budget 50000 >"$out/report.json"
target/release/invisisolver target/planetfall.z3 --evolve "$out/B.json" genetic 50000 1 >"$out/witness.json"
```

The compiler keeps each interaction's room, command, selected object
changes and event targets. It removes direction commands and wait counts.
The [assisted lift model](room-map.md) supplies the last five commands.
Each task is a separate file. The search reads only the specified one.

| Task | Assistance |
|---|---|
| A | Fourteen hand-grouped blocks in winning order seed the population |
| B | Same blocks shuffled with internal order intact |
| C | All 131 interactions shuffled independently of block boundaries |
| reads | Same shuffle as C with additional observed object read predicates |

The reads variant uses changing object fields at bytes read before a
write on the demonstrated path. For an event it uses the first wait.
These observations can encode incidental order. A command with no
recorded effects can still receive credit after an unsuccessful action.
Counts of completed operations are diagnostics.

## Decoder and selection

Each genome specifies priority. Try the first remaining executable block,
then reconsider deferred blocks from the resulting prompt. Resolve travel
by shortest path and reject incorrect predictions for that leg. Event
genes wait up to 16 commands for the requested value. Cache successful
and failed block transitions and room arrivals under the exact prefix
node. A failed attempt does not advance the committed history.

The fixed arm decodes input order once. The random arm shuffles priorities.
The genetic arm keeps up to 16 distinct endpoints and an archive keyed by
joint repair flags. Crossover preserves a decoded prefix and appends unused
genes from an archive donor. Mutation relocates a gene and can delete one.
Every fourth trial injects a shuffled permutation. Selection prefers
victory, then simultaneous repairs, then completed operations on unfinished
plans, then fewer commands. Search stops at the probe or candidate limit,
both set by the supplied budget. Cache hits cost no VM probes. Seeds
control search randomness. The story seed stays fixed. Independent runs
can execute in parallel with `--jobs`.

## Development results

The paired study used three search seeds, a single shuffle per task and
50,000 probes and candidate evaluations per run. Every winning history
replayed in a fresh native VM and earned the promotion and 80/80 in dfrotz.

| Task | Random wins | Genetic wins | Best winning length |
|---|---:|---:|---:|
| A | 3/3 | 3/3 | 325 |
| B | 3/3 | 3/3 | 325 |
| C | 0/3 | 0/3 | — |
| reads | 0/3 | 0/3 | — |

Fixed priority produced a 328-command win on A and missed B. In B the
first genetic wins took 1,370, 1,909 and 1,149 probes. Random search took
1,959, 2,052 and 1,149. Continuing optimization used 2,469 genetic probes
against 2,407 random probes in each A and B case. Stoneburner blocked
the genetic arm on all six work comparisons. Neither individual-interaction
arm reached a repair flag. Keep the policy experimental.
