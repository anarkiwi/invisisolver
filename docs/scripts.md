# Play a game from a script

A script is a solution that reacts to what happens. Playback runs forward only. It never searches, rewinds or looks ahead, so a script that wins on many seeds handles the game's random events.

```sh
solver=target/release/invisisolver
"$solver" target/zork1.z3 --play tests/scripts/zork1.json --seeds=1-20
"$solver" target/zork1.z3 --play tests/scripts/zork1.json --seeds=7 --trace
```

Each seed prints one JSON row with `passed`, `commands` and `error`. A failed row has the `last` turn, and `--trace` lists every turn. A turn gives the command, room, output, waiting input instruction (`prompt`), the objects that `moved` with their old and new parents, the changed `flags` as object, attribute and new value, the changed `globals` with their old and new values, and whether the game drew a `random` number. The process fails unless every seed passes. Seeds follow dfrotz.

## File

```json
{
  "story_sha256": "digest of the story",
  "names": {"dead": "prompt=98e0", "armed": "state=carry(sword)"},
  "goal": "pc=1327e",
  "never": "@dead",
  "steps": [
    "open window",
    {"goto": "Kitchen"},
    {"until": {"not": "state=here(troll)"}, "max": 40, "do": [
      {"if": "@armed", "then": ["kill troll with sword"], "else": ["get sword"]}
    ]}
  ]
}
```

Conditions use the [goal atoms](goals.md#atoms) with `all`, `any` and `not`. `@NAME` stands for an entry of `names`. The run passes when `goal` holds after the last step, and stops when `never` holds.

| Step | Effect |
| --- | --- |
| `"COMMAND"` | types a command. `{NAME}` inserts a value |
| `{"until": C, "max": N, "do": [...]}` | repeats the steps until C holds, 50 times by default |
| `{"if": C, "then": [...], "else": [...]}` | chooses once |
| `{"expect": C}` | fails unless C holds |
| `{"on": ID, "when": C, "do": [...]}` | from now on, runs the steps after any command that leaves C true. Handlers do not interrupt each other |
| `{"off": ID}` | removes a handler |
| `{"goto": ROOM, "avoid": [...]}` | walks the shortest way over the exits in the [map](dependencies.md#world) that doors and flags allow now. It replans if something moves the player and skips an exit that did not lead anywhere. An object stands for the room that holds it now |
| `{"at": ROOM, "do": [...]}` | runs the steps in ROOM, walking back before each one if something moved the player |
| `{"let": NAME, "global": N, "map": {...}}` | reads a global, optionally through a table |

Name objects and rooms by their text. Numbers change between releases. Use `#ID` only where several objects share a name, as in a maze.
