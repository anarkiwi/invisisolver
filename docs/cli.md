# Command reference

```text
invisisolver STORY GOAL DEPTH [SEED [--world|--world-globals|--discovery|--guided] [--states=N] [--from=FILE] COMMAND ...]
invisisolver STORY --parser [--ir=FILE] [--seed=N] [--from=FILE] [--aliases] [--pairs=none|profiles|active|all]
invisisolver STORY --parser --bind=ACTOR:ACTION:DIRECT:INDIRECT [--ir=FILE] [--seed=N] [--from=FILE]
invisisolver STORY --plan MODEL GOAL DEPTH SEED BUDGET
invisisolver STORY --audit IR COMMANDS SEED [PROBES] [--watch=HEX,...]
invisisolver STORY --derive IR
invisisolver STORY --compare ORACLE GRAPH
invisisolver STORY --causal MODEL ORACLE DEPTH SEED BUDGET
invisisolver STORY --destination MODEL ORACLE DEPTH SEED BUDGET
invisisolver STORY --navigate MODEL ATOM DEPTH SEED BUDGET
invisisolver STORY --explain-run MODEL ORACLE RUN
invisisolver STORY --execute MODEL ORACLE DEPTH SEED BUDGET
invisisolver STORY --scaffold MODEL ORACLE DEPTH SEED BUDGET
invisisolver STORY --solve IR ORACLE DOMAIN DEPTH SEED BUDGET
invisisolver STORY --oracle MODEL RUN
invisisolver STORY --play SCRIPT [--seeds=A-B] [--trace] [--shuffle] [--order]
invisisolver STORY --check GOALS COMMANDS
invisisolver --evaluate SUITE POLICY
```

`STORY` is a Z-machine story of version 3, 4 or 5. Use trusted files.

## Search

`invisisolver STORY GOAL DEPTH [SEED ...]` looks for a route of at most `DEPTH` commands and prints it as `goal reached: A / B / ...`. Progress goes to standard error. The process fails when there is no route. See [search](search.md).

| Argument | Meaning |
| --- | --- |
| `GOAL` | text that the story prints, `@HEX` for an instruction address that runs, `room=NAME` for the status-line room of a V3 story, or `goals=FILE` for [declared goals](goals.md) |
| `DEPTH` | the most commands in a route |
| `SEED` | the seed of the random numbers, 1 by default. Seed 0 is seed 1 |
| `--world`, `--world-globals` | the [state key](search.md#state-keys). Without either the key is exact |
| `--discovery` | [Experimental pruning](discovery.md) by observed dependencies and player deaths |
| `--guided` | [Experimental grouped search](guided.md) with callback protection and exact fallback |
| `--states=N` | the most states to keep, 50,000 by default |
| `--from=FILE` | commands to type before the search starts, one a line |
| `COMMAND ...` | the commands to search with. Quote those with spaces |

Options come after `SEED` and before the commands.

```sh
target/release/invisisolver target/zork1.z3 Kitchen 4 1 north east 'open window' west
target/release/invisisolver target/timed.z3 VICTORY 6 1 --world-globals red blue wait open left right
target/release/invisisolver target/zork1.z3 goals=tests/goals/mailbox.json 4 1 'open mailbox' 'get leaflet' 'close mailbox'
```

## Enumerate parser commands

Use [parser search](parser.md) to enumerate inputs and their observed dispatch arguments at one story prompt. Use [a binding request](parser.md#request-a-binding) to try spellings for one actor, action and pair of arguments. The command writes JSON to standard output and progress to standard error.

## Plan from rules

`--plan MODEL GOAL DEPTH SEED BUDGET` runs the [experimental planner](zil.md#experimental-planner). Give a dezorkify ZIL IR sidecar or a handwritten JSON model, a state atom or `goals=FILE`, a route length limit, the seed and a total search command limit. A fresh replay checks the route.

## Solve a full game

`--solve IR ORACLE DOMAIN DEPTH SEED BUDGET` generates a route with the [experimental full-game planner](solve.md). Provide recovered IR, a victory oracle and a domain for the same release. Standard output includes the generated inputs, probe count and a fresh replay verdict. Failure to find a verified plan returns a nonzero exit code.

## Play a script

`--play SCRIPT` runs a [Rhai script](scripts.md) once for each seed and prints one JSON row a seed.

| Option | Meaning |
| --- | --- |
| `--seeds=A-B`, `--seeds=N` | the seeds to play, 1 by default |
| `--trace` | include every turn in the row |
| `--shuffle` | run the declared tasks in another allowed order, picked by the seed |
| `--order` | test each declared constraint and upkeep instead of playing as declared |

## Check commands

`--check GOALS COMMANDS` replays the commands of a file, one a line, and prints a JSON [verdict](goals.md#verdict). `GOALS` is a goal file, optionally with `#ID`, or a single atom. The process fails when a required goal does.

## Evaluate a policy

`--evaluate SUITE POLICY` runs one of `exact`, `world`, `world-globals`, `discovery` or `guided` on every case of a suite and prints its measurements as JSON. [Stoneburner](stoneburner.md) compares two such runs.

## Environment

`RAYON_NUM_THREADS` sets the number of worker threads.

## Differential audit

See [V3 model audit](audit.md) for input formats and coverage reports.

## Destination routing

`--navigate MODEL ATOM DEPTH SEED BUDGET` plans for a single [state condition](goals.md#atoms). `--destination MODEL ORACLE DEPTH SEED BUDGET` uses the same experimental [navigator](navigation.md) inside causal milestone search. Both report replay and navigation counters in JSON. An unmet goal returns exit status 1.

## Planning with a milestone graph

`--causal MODEL ORACLE DEPTH SEED BUDGET` schedules [competing goals](zil.md#causal-scheduling) against live prerequisites. It accepts the same limits and returns the same verdict format as `--execute`.

`--explain-run MODEL ORACLE RUN` [checks command coverage](zil.md#checking-command-coverage) on a recorded route. It returns JSON even for an incomplete route. Inspect `passed` for the verdict.

`--execute MODEL ORACLE DEPTH SEED BUDGET` adds [execution guidance](oracle.md#execution-within-a-milestone) to milestone search.

`--scaffold MODEL ORACLE DEPTH SEED BUDGET` runs the [experimental milestone planner](zil.md#milestone-search). It accepts the same model and limits as `--plan`. The oracle supplies the objectives. A partial route has a JSON verdict and exit status 1.

## Hand solution oracle

`--oracle MODEL RUN` checks a candidate against a [partial-order hand solution](oracle.md). Use `-` for a run on standard input.

## Compare inferred dependencies

Use `--derive IR` to emit a graph and `--compare ORACLE GRAPH` for the [comparison report](dependencies.md).
