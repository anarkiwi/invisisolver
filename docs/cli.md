# Command reference

See the [solver tools](tools.md) for `--debug`, `--disasm`, `--probe`, `--compare`, `--slice`, `--index` and `--bench`.

```text
invisisolver --evaluate SUITE POLICY
invisisolver --evaluate-planner SUITE POLICY
invisisolver STORY --navigate GOAL COMMAND_FILE [SEED]
invisisolver STORY --order GOAL COMMAND_FILE [SEED]
invisisolver STORY --discover [SEED]
invisisolver STORY --relocate LAYOUT_SEED NEW_STORY
invisisolver STORY --learn-actions GOAL COMMAND_FILE [SEED]
invisisolver STORY --regress GOAL MODEL_JSON [SEED]
invisisolver STORY --select=POOL GOAL COMMAND_FILE [SEED]
invisisolver STORY --execute GOAL PLAN_JSON [SEED]
invisisolver STORY --fuzz GOAL COMMAND_FILE [SEED]
invisisolver STORY --goal-oracles SOLUTION [SEED [COMMANDS_OUT]]
invisisolver STORY --audit-transition SOLUTION FROM_ID TO_ID GENERATOR SEED STATES
invisisolver STORY --check-goals FIXTURE_JSON COMMAND_FILE
invisisolver STORY --oracle GOAL COMMAND_FILE [SEED]
invisisolver STORY --refine=PROBE GOAL COMMAND_FILE [SEED]
invisisolver STORY --puzzles TASK_JSON flat|milestones|subsets|inferred|access PROBES DEPTH SEED
invisisolver STORY --budget-search MODEL_JSON forward|bidirectional SECONDS SEED
invisisolver STORY --planetfall WALKTHROUGH [SEED] [--plan=FILE] [--show-plan]
invisisolver STORY --suspended WALKTHROUGH [SEED] [--plan=FILE] [--show-plan]
invisisolver STORY --zork1 JERICHO_FILE [SEED] [--plan=FILE] [--show-plan]
invisisolver STORY --zork2 JERICHO_FILE [SEED] [--plan=FILE] [--show-plan]
invisisolver STORY --zork3 JERICHO_FILE [SEED] [--plan=FILE] [--show-plan]
invisisolver STORY --victory ENDING [STATE_BUDGET]
invisisolver STORY --ir [--handlers] [--routine=HEX ...] [--trace=FILE] [--seed=N] [--trace-only [--accesses] [--forks=FILE] [--prompt-bytes]|--paths|--equations|--stats|--explain=HEX|--dot]
invisisolver STORY --analyze [--from=FILE] [--seeds=1,2,...] [--frotz] [COMMAND ...]
invisisolver STORY GOAL DEPTH [SEED [--world[=FILE]|--world-globals|--iw|--iw1|--iw2|--graph|--strong] [--compact|--symbolic|--causal|--subgoals|--semantic|--temporal] [--states=N] [--from=FILE] [--facts=FILE] [--zil|--explore|--actors] [--prompt-words=ENDING] [--deps] [--frotz] [COMMAND ...]]
```

## Demonstrations and fixtures

- [Inspect and run a guided plan](plan-ir.md) with `--show-plan` and `--plan=FILE`.

- [Reconstruct Suspended navigation](navigation.md) with `--navigate` and verify a compressed schedule.
- [Plan a new action order](ordering.md) with `--order` from measured object transitions.
- [Discover Suspended actions and fuzz code layouts](discovery.md) with `--discover` and `--relocate`.
- [Learn action rules and solve from a fresh game](regression.md) with `--learn-actions` and `--regress`.
- [Select actions and adapt a plan across seeds](selection.md) with `--select` and `--execute`.
- [Fuzz a winning schedule](fuzz.md) with `--fuzz` to recover state transitions and test outcome explanations.
- [Compile and check human solution fixtures](goal-oracles.md) with `--goal-oracles` and `--check-goals`.
- [Probe walkthrough graphs](inference.md) with `--oracle`.

## Goals and commands

- [Extract a static room graph](room-map.md) with `python -m tools.room_map STORY`. Use `--dot` or `--route FROM TO`.
- [Search for unordered puzzle goals](puzzles.md) from a fresh story with `--puzzles`.
- Run [time-bounded native search](budget.md) with story-derived commands and offline replay scoring.
- Trace [Zork I victory conditions](victory.md) and search from a fresh game with `--victory "Inside the Barrow" 50000`. Check `search.won` for completion.
- Use an output substring, an exact status room such as `room=Kitchen`, or a hexadecimal instruction address such as `@5ae0`.
- Use `deposit=N` to collect and place N treasures in the Zork I trophy case. See [treasure search](search.md#treasure-search) for assumptions.
- Combine ownership, activation and location in `state=carry(lamp);on(lamp);at(Menhir Room)`. See [Zork II and object effects](objects.md).
- Use `in=object:parent` for a direct containment goal. Join simultaneous goals with `;` and quote the whole argument. For single-player goals a unique exact spelling resolves a case-insensitive name collision.
- Without a generator or commands the solver tries individual ASCII dictionary entries. Quote commands and templates such as `'open *'`.
- Use `--zil` for a compatible Infocom grammar, `--explore` for focused Zork I exploration or `--actors` for Suspended robot orders.
- Add `--prompt-words='Inside the Barrow'` to `--explore` for [special input prompts](victory.md#special-input-prompts) in Zork I release 119.
- Use `--frotz` to plan and replay with the supplied dfrotz seed.
- Learn [room-specific memory keys](refinement.md) with `--refine=look` and load them into search with `--world=FILE`.

## Search and evaluation

- Use [Stoneburner](stoneburner.md) to compare measurements from `--evaluate`. The worker runs one policy and emits replay evidence. See [planner evaluation](planning.md) for `--evaluate-planner` and oracle scoring.
- Use `--world-globals` to retain VM execution state and globals alongside the object table. See [search limitations](search.md).
- Use `--iw` for two passes of novelty search or `--world` to merge states by room and object table. Both can miss solutions.
- Use `--analyze` for a JSON grammar and dispatch report. Add `--compact` to graph searches to merge states and commands by their effects. See [state machine extraction](extraction.md).
- See [lifting V3 routines](ir.md) for `--ir` and the experimental `--semantic` and [`--temporal`](ir.md#temporal-search) planners.
- Use experimental `--subgoals` with `--graph` or `--strong` for [interdependent goals](causal.md#interdependent-goals). Use `--zil` when a solution needs a verb such as `close` outside `--explore`.
- Use `--causal` with `--graph` or `--strong` to [plan backward from room, containment and deposit goals](causal.md). It includes `--symbolic`.
- Use `--symbolic` with either graph mode to share turns across prompts under [checked input conditions](symbolic.md). It includes `--compact`.
- Use `--graph` for seeded graph search or `--strong` for a strategy covering every modeled random outcome. See [execution facts and policies](graph.md).
- Use `--deps` to report data dependencies between replay turns.
- Use `--from=FILE` to replay a command prefix before search. See [Planetfall and the Royal Puzzle](forks.md) for timed gates, parallel search and `--states=N`.
- Set `RAYON_NUM_THREADS` to choose the CPU worker count.

See [search and replay](search.md) for examples, instrumentation and limits.
