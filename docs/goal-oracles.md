# Human solution oracles

Compile a solution against a trusted V3 story. Keep the solution, generated commands and game data private. The evaluation fixture contains a story SHA-256, seed (default 1), version and solver goals. Only give the planner the task goal for a blind evaluation. Keep the fixture with the evaluator.

```sh
umask 077
solver=target/release/invisisolver
"$solver" target/zork1.z3 --goal-oracles tests/oracles/mailbox.solution 1 target/reference.txt >target/goals.json
"$solver" target/zork1.z3 --check-goals target/goals.json target/reference.txt
```

Replace the last argument with any candidate command file. The checker starts fresh, reports the first matching command number for each goal (null for missing), and exits unsuccessfully on any missing required goal. Ordering and reference turn numbers impose no constraints. Each required goal must occur after some command. A single `@goal state=closed(small mailbox);carry(leaflet)` requires both facts at one prompt. Two separate directives allow different prompts.

## Solution format

Use one game input per line. Blank lines and lines starting with `#` are ignored. Normalize numbered lists and prose before replay, as in [walkthroughs.sh](../tests/walkthroughs.sh). Place `@goal` immediately after a command to assert an exact status room (`room=`), object relations (`in=`, `state=`) or a case-sensitive output substring from that command. Terminal output is eligible. Compilation fails if the assertion fails.

```text
@capture reset 6 It says {}.
iris,press ${reset:0:3} circle
iris,press ${reset:3:6} circle
@goal You successfully completed your task
```

This suffix reads one six-character ASCII alphanumeric value from accumulated game output. The literal prefix and suffix delimit the capture. Missing or ambiguous matches fail. Use `${reset}` for the lowercase value or zero-based half-open slices in commands. Recompile for each seed. The optional commands output is overwritten and can feed `--oracle` or dfrotz.

The compiler also records the first occurrence of each changed status room and uniquely resolvable direct placement. These observations can include autonomous movement. Treat them as candidate probes. Only explicit assertions are required. Without assertions compilation can discover probes, but checking refuses to award a pass. A single demonstration cannot establish necessity or identify victory in an unfamiliar game.

See [planner evaluation](planning.md) for named milestones, dependency probes and version 2 fixtures.
