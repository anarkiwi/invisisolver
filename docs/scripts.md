# Play a game from a script

A script automates a game. It reads typed state from the Z-machine, asks the machine what a command would do, and decides. The plan is the script's own: nothing searches for one. A script is finished when every seed wins.

```sh
solver=target/release/invisisolver
"$solver" target/zork1.z3 --play tests/scripts/zork1.rhai --seeds=1-20
"$solver" target/zork1.z3 --play tests/scripts/zork1.rhai --seeds=7 --trace
```

Scripts are written in [Rhai](https://rhai.rs/book/), with functions, loops, closures, arrays and maps. They see typed game state through the functions below. They cannot read files, import modules or use `eval`.

```rust
story("SHA-256 of the story");
player("cretin");
win("pc=1327e");
lose(|| peek(102) > 0);

on("light", || carry("brass lantern") && !flag("brass lantern", 19), || cmd("light lamp"));

fn fight(foe) {
    while here(foe) {
        if carry("sword") { cmd(`kill ${foe} with sword`); } else { fetch("sword"); }
    }
}

cmds("open window; west");
walk("The Troll Room");
fight("troll");
```

## Rules

| Function | Effect |
| --- | --- |
| `story(sha)` | stops unless the story matches |
| `player(object)` | declares the player's object, again if the game changes it |
| `win(goal)` | declares a [goal](goals.md#atoms). All of them must hold when the script ends |
| `lose(condition)` | abandons the run when the condition holds after a command |
| `on(name, condition, body)` | from now on, runs the body after any command that leaves the condition true. Handlers do not interrupt each other |
| `off(name)` | removes a handler |
| `watch(goal)` | records a `pc=` goal from the start, so that `holds` can ask for it |

## Commands

| Function | Effect |
| --- | --- |
| `cmd(text)`, `cmd([text, ...])` | types commands |
| `cmds("a; b; c")` | types commands separated by semicolons |
| `walk(place)`, `walk(place, [avoid, ...])` | walks the [shortest way](#walks) to a room, keeping out of the rooms to avoid. An object stands for the room that holds it |
| `at(room, [step, ...])` | runs commands or closures, walking back to the room before each one |
| `fetch(object)`, `fetch(object, word)` | goes to an object and takes it until the player carries it |
| `fetch_all([[object, word], ...])` | fetches each object |
| `bring(object, word, room)` | fetches an object and drops it in a room |
| `hand_over([[object, word], ...], room, phrase)` | goes to a room and types a command for each object the player carries. The closure `phrase` makes the command from the word |
| `wait_until(condition)`, `wait_until(condition, step)` | waits, or takes the step again, until the condition holds |
| `wait_until(condition, step, prompt)` | the same in a story that asks whether to go on. At the goal `prompt`, such as `prompt=6ba2`, it says yes until the condition holds and then no |
| `answer_yes(prompt)` | from now on, says yes wherever the story waits at the goal `prompt`. `off("answer")` ends it |
| `must(step, condition)` | takes a step and fails unless the condition then holds, which catches a refused command where it happens |

A step is a list of commands separated by semicolons, or a closure. `act(step)` takes one. The functions that take steps are written in Rhai, in [`src/prelude.rhai`](../src/prelude.rhai). A script that defines a function with the same name and number of parameters replaces them.

## Walks

`walk` finds its way on copies of the game. From the current room it tries every direction word of the dictionary, then again from each new room that this reaches, until one is the place. The handlers of `on`, `lose` and `avoid` react on the copies as they do in play, so the walk it finds accounts for them and for doors, darkness and whatever else the story decides. The search does not enter the rooms to avoid, which is how a script picks between routes with different side effects.

The walk is then typed. `walk` searches again when a handler types something on the way or a direction leaves the player where it was. It fails when no way is open, naming both rooms.

## Tasks

Most of a game can be done in more than one order. A script says which order matters by declaring tasks, each with the tasks it has to wait for:

```rust
task("dam", ["thief"], || trip(|| at("Dam", ["turn bolt with wrench"])));
task("trunk", ["dam"], || trip(|| fetch("trunk of jewels", "trunk")));
task("painting", ["thief"], || trip(|| fetch("painting")));
solve();
```

| Function | Effect |
| --- | --- |
| `task(name, [after, ...], closure)` | declares a task and the tasks that have to come first |
| `upkeep(name, due, step)` | declares a need such as food or sleep. `due` tells when it is too late to put it off, with time left to do something about it. The step meets the need |
| `solve()` | runs the declared tasks. It can be called again for tasks declared since, which then wait for none of the earlier ones |

Two tasks without a constraint between them, directly or through others, are claimed to work in either order. A task therefore starts from a state that every task leaves behind, such as a home room with a light, and fetches what it needs. A need limits how long a task may take, wherever the task stands in the order. Before each task the player tries it out on a copy of the game. If a need would become due on the way, the step runs first, while the player is still between tasks. Where a step fails after the task, as on a one-way trip to a place without a bed, the player tries out the following tasks too. So every need is met at the last place that allows it. A step that cannot work where the player is should `throw`. If a task takes too long even right after the step, the script fails and names both.

Use `on` for what can be done at once and anywhere, such as eating something the player carries, and switch it off for scenes that leave no time for it. Trying tasks out keeps changes to script variables, so read the state from the game. [Planetfall](../tests/scripts/planetfall.rhai) uses both.

Two options test the claims:

- `--shuffle` runs the tasks of each seed in another allowed order. A loss means a constraint is missing.
- `--order` plays the script as declared, then turns each constraint round and leaves out each upkeep in turn, keeping the others, and plays seeds until one loses. It prints a row with how many won before that and the error. A constraint that only some seeds declare is tested on those. A need is left out of many shuffled orders, because one order may never come near its limit. The verdict is `needed` if the first seed loses and `safer` if a later one does. It is `unneeded` if all win, and `implied` if other constraints already force the order. The last two make the process fail.

Without either option tasks run as declared, except that a task waits for those it names.

## Predictions

A prediction runs on a copy of the game, with its random numbers, so it tells exactly what will happen.

| Function | Effect |
| --- | --- |
| `predict(closure)` | runs the closure, returns its value and puts the game back, with the handlers, `lose`, `avoid` and `player`. Returns `()` if the game cannot go on. Script variables keep changes the closure makes |
| `would(step, condition)` | whether the condition would hold after a command list or closure |
| `choose([step, ...], condition)` | takes the first step after which the condition holds. Returns false if there is none |
| `when_lucky(step, condition, pass)` | takes the step once the condition would hold after it. Until then takes the step `pass`, which has to draw a random number or change the state |
| `when_lucky(step, condition, pass, prepare)` | the same, with a step that prepares each try |
| `avoid(condition, [command, ...])` | from now on, checks each command before typing it. While it would lead to the condition, types the first of the listed commands that does not |

A turn can be lost whatever the player types, because every command draws the same random number. Then predict further ahead, from where there is still a choice:

```rust
let visit = || { cmd("press button"); wait_until(|| peek(50) == 0); };
when_lucky(visit, || !ended(), "look");
```

## Rooms and versions

Scripts play stories of versions 3, 4 and 5. The current room of a V3 story is its first global, which the status line shows. In V4 and V5 it is the room of the declared player: the outermost holder of that object below the one that has all rooms. `carry` needs `player(object)` in every version, and `room`, `in_room`, `here` and `walk` need it in V4 and V5.

The goals that read the status line (`room=`, `score`, `turns`, `time`) and `clock()` need V3. Elsewhere use `flag`, `peek`, `in=` and `global:`.

| Function | Effect |
| --- | --- |
| `asks_key()` | whether the story waits for a single key |
| `key(name)`, `keys("a b enter")` | presses keys: a character, `enter`, `escape`, `delete`, `space`, `up`, `down`, `left`, `right`, or `f1` to `f12` |
| `tick()`, `idle(n)` | lets the timer of the prompt run once or `n` times. No time passes otherwise |

## State

| Function | Value |
| --- | --- |
| `room()`, `in_room(name)` | the current room |
| `carry(object)`, `here(object)` | whether the player holds the object, and whether it lies directly in the current room, not in a container |
| `within(object, holder)`, `holder(object)` | direct containment |
| `peek(n)` | global variable `n` |
| `word(address)`, `byte(address)` | unsigned numbers in memory, such as an entry of the table a global points to: `word(peek(82) + 2 * i)` |
| `flag(object, n)` | attribute `n` of an object, such as the one a story sets on a lamp that is on or a door that is open |
| `prop(object, n)` | numeric property `n` of an object |
| `clock()` | minutes since midnight, in games that show the time |
| `ended()`, `won()` | whether the story has stopped, and whether every goal holds |
| `holds(goal)` | any [goal atom](goals.md#atoms) |

Name objects and rooms by their text. Numbers change between releases. Use `#ID` only where several objects share a name, as in a maze.

## Output

The [solution oracle](oracle.md) replays the `input` field of each trace turn after the opening. It preserves lines, named keys and timeouts.

Each seed prints one JSON row with `passed`, `commands` and `error`, which gives the script line and calls. `task` is the task that was running at the end. A failed row has the `last` turn, and `--trace` lists every turn. A turn gives the task, command, room, output, waiting input instruction (`prompt`), the objects that `moved` with their old and new parents, the changed `flags` as object, attribute and new value, the changed `globals` with their old and new values, and whether the game drew a `random` number. The process fails unless every seed passes. A turn also has the text of the upper window as `status`.

Every seed follows the random generator of Frotz, as [dezorkify](https://github.com/anarkiwi/dezorkify) implements it. Seed 0 is the same as seed 1.

A script that types 3000 commands, runs 400,000 commands counting those on copies of the game, or computes for too long without typing one, fails.

## Solutions

[tests/scripts](../tests/scripts) has a script for Zork I and for each V3, V4 and V5 story in the [catalog](infocom.md). CI plays each one on a range of seeds, as declared and in shuffled orders, and fails if any seed does not win or a constraint is not needed. Run the check with the release solver and the [Python dependencies](stoneburner.md):

```sh
tests/fixtures.sh
fixturecache fetch tests/infocom.toml
RAYON_NUM_THREADS=1 pytest -n auto --dist=worksteal tools/test_scripts.py
```

Some goals need explaining:

- Hypochondriac is unfinished and has no winning ending. Its script collects every point that can be scored and plays to the last scripted event.
- Mini-Zork II release 2 cannot be won. A bug keeps the balloon's receptacle shut, which puts three of the ten treasures the ending needs out of reach. Its script pays the other seven and plays to that refusal.
- The sampler holds four excerpts. Its script completes all of them with full scores.
- Moonmist has four variations. CI plays all of them from one script.
