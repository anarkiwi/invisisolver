# Declare goals and judge commands

A goal file says what counts as success. The checker replays commands from a fresh start and decides. Search reads the same file, and its route passes through the same checker.

```sh
solver=target/release/invisisolver
"$solver" target/zork1.z3 --check tests/goals/mailbox.json commands.txt
"$solver" target/zork1.z3 goals=tests/goals/mailbox.json 4 1 'open mailbox' 'get leaflet' 'close mailbox'
```

`--check` prints a JSON verdict and fails when a required goal does. It also accepts a single atom in place of the file. `FILE#ID` requires one reach or final goal, the goals it comes after and the required `never` goals.

## File

```json
{
  "story_sha256": "optional digest of the story",
  "seed": 1,
  "goals": [
    {"id": "leaflet", "reach": "in=leaflet:cretin", "while": "room=West of House", "by": 5},
    {"id": "shut", "reach": "clear=small mailbox,11", "after": ["leaflet"]},
    {"id": "tidy", "final": {"all": ["clear=small mailbox,11", "in=leaflet:cretin"]}},
    {"id": "alive", "never": {"any": ["ended", "death"]}},
    {"id": "points", "reach": "score>=350", "required": false}
  ]
}
```

| Kind | Passes when the condition |
| --- | --- |
| `reach` | holds after some command, or at the opening prompt |
| `final` | holds after the last command |
| `never` | holds at no step |

A `reach` goal can be limited. `after` lists earlier reach goals that must be met first, possibly by the same command. `while` must hold at every step from then until the goal is met. `by` is the last command number that counts. Goals are required unless `required` is false. A file needs a required `reach` or `final` goal. The seed is 1 unless the file gives one, and a seed on the command line must agree with it.

A condition is an atom or `{"all": [...]}`, `{"any": [...]}` or `{"not": ...}`.

## Atoms

| Atom | Holds when |
| --- | --- |
| `in=OBJECT:PARENT` | the object is directly inside the parent |
| `out=OBJECT` | the object has no parent in the object tree |
| `here=OBJECT` | the object is directly in the current status room (V3) |
| `set=OBJECT,N`, `clear=OBJECT,N` | attribute N is set or clear |
| `global:N=V` | global N compares as a signed word. Also `!=`, `<`, `<=`, `>`, `>=` |
| `property:OBJECT:N=V` | a one- or two-byte property compares as a signed word, with the same operators |
| `score>=V`, `turns<=V` | the status line value compares, in V3 stories that show a score |
| `time>=H:MM` | the status line clock compares, in V3 stories that show the time |
| `room=NAME` | the status-line room of a V3 story has this exact name |
| `text=WORDS` | the command's output contains the words, case-sensitive |
| `pc=HEX` | the command ran the instruction at this address |
| `prompt=HEX` | the story waits at the input instruction at this address, which tells a restart question from the usual prompt |
| `death` | a standalone line reads `*** You have died ***`, ignoring case, spacing and the number of stars on each side |
| `ended` | the story has stopped or waits for a single key |

Objects are named by their short name, without regard to case. Where two names differ only in case, the exact spelling picks one. `#N` names an object by number. Unknown forms and names are errors, as are ambiguous names.

## Verdict

```json
{"passed": false, "seed": 1, "commands": 2, "ended": false, "goals": [
  {"id": "leaflet", "kind": "reach", "required": true, "passed": true, "met_at": 2},
  {"id": "tidy", "kind": "final", "required": true, "passed": false,
   "nearest": {"turn": 2, "unmet": ["clear=small mailbox,11"]}}]}
```

Each goal reports `passed` and, where they apply, `met_at`, `broken_at`, `waiting_for` and `initially`. Turn 0 is the opening prompt. `nearest` gives the latest step with the fewest unmet atoms for a missed `reach` goal, and the last step for a `final` goal, with the values found there. It is a diagnostic. Fewer unmet atoms need not mean that a solution is closer.

A command after the end of the story is an error.

## Search

[Search](search.md) meets the required reach goals in file order, each from where the last one stopped, then the final goals together. It abandons states that break a required `never` goal or the `while` of the goal it is after. A first route that makes a later goal impossible is not revisited. The depth covers the whole route after `--from`, and `by` limits a goal further. The whole route then has to pass the checker.

## Limits

The checker decides what the file says. It cannot tell whether an ending is a good one. A death that restarts the player shows only in text, score or state, so name it with `never`.
