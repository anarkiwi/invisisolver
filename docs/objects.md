# Object goals and random movement

Run these after building the release binary and fetching fixtures.

```sh
solver=target/release/invisisolver
$solver target/zork2.z3 'state=carry(lamp);on(lamp);at(Menhir Room)' 16 2 --graph --causal --explore --frotz
$solver target/zork2.z3 --analyze --from=tests/carousel.txt --frotz --seeds=1,2,3 s wait > target/carousel.json
```

## Goals

Each clause must hold at the same prompt. Object names must resolve uniquely. Use a semicolon between clauses.

| Clause | Test |
|---|---|
| `carry(item)` | The player's object is the direct parent of the item. |
| `at(place)` | The place is the direct parent of the player. |
| `on(item)` | The item has the activation attribute inferred from the grammar's single-object “turn off” form. |
| `open(item)` | The object has the open bit inferred from unary open and close handlers. |
| `closed(item)` | The same bit is clear. This does not prove the object can be opened. |
| `item:container` | The container is the direct parent of the item. |

The activation test assumes the story follows this ZIL grammar convention. It does not measure room illumination. The causal planner proposes lighting an inactive held item before moving its carrier. The VM executes the command and the planner checks the resulting object state. A failed action or an unexpected exit can leave conditions outstanding.

## Carousel experiment

The search starts at the opening prompt. Only the separate analysis command uses the nine-command prefix. Each seed replays that prefix independently and forks each probe from the resulting prompt. Prefixes containing random events can themselves lead to different starting states.

| dfrotz seed | Player parent change on south | Remaining commands after south | Total moves |
|---|---|---|---:|
| 1 | 144 → 159 | none | 10 |
| 2 | 144 → 172 | southeast, south | 12 |
| 3 | 144 → 159 | none | 10 |

Object 144 is the Carousel Room and 159 is the Menhir Room. Waiting produced no object changes on these seeds. The release test replays the solver's commands in dfrotz for seeds 1 and 2 and checks the room and inventory. Each search has a known seed. These trials establish no probability or worst-case turn bound.

## Reading the report

`observed` contains the first seed's detailed probes. `object_outcomes` groups samples by command and identical object changes. Each sample retains its seed and the RANDOM instruction addresses, ranges and results. Object IDs refer to the story's object table. Each change lists set and cleared attribute numbers, changed links as old/new IDs and changed property values as byte arrays. The decoder assumes a stable V3 table and property layout.

A group describes effects over a whole turn, including autonomous actions. Compare a control such as `wait` to investigate possible background activity. Timers, globals and future random draws may differ even when object effects match. The graph never uses these groups as a state equivalence test.
