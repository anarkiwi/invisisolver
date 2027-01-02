# Game model

The [Z-machine](z-machine.md) fixes memory, objects and input tokenising. Everything a player
thinks of as the game (parsing a command, taking a turn, timers) is story code built on
conventions. Two sets of conventions cover nearly every story: Infocom's ZIL and the Inform
library.

The Infocom names below come from the published sources ([historicalsource][hs], indexed by the
[Infocom Catalog][catalog]) and [Learning ZIL][lzil]. A compiled story has none of these names.
They are found again by their use.

## State

There is no separate game-state structure. State is what is writable in dynamic memory:

| State | Held in | Changed by |
| --- | --- | --- |
| Where things are, including the player and other actors | object tree | `insert_obj`, `remove_obj` |
| Open, lit, visited, takeable and similar | object attributes | `set_attr`, `clear_attr` |
| Per-object values | object properties | `put_prop`, `storew`, `storeb` |
| Score, move count, puzzle flags, current action | globals | `store` |
| Timers, parser buffers, game tables | tables in dynamic memory | `storew`, `storeb` |

The same word can be an object number, a count, a flag or an address. ZIL source distinguishes
them only by name and use.

## ZIL data

| Source form | Compiles to |
| --- | --- |
| `OBJECT`, `ROOM` | an object. A room is an object whose parent is the `ROOMS` object |
| `GLOBAL`, `CONSTANT` | a global variable, a number |
| `TABLE`, `LTABLE`, `ITABLE`, `PTABLE` | a table: plain, length-prefixed, filled to a size, or read-only |
| `SYNTAX`, `SYNONYM`, `BUZZ` | dictionary entries and the syntax tables |
| `(FLAGS ...)` | attributes |
| `(SYNONYM ...)`, `(ADJECTIVE ...)` | properties listing the dictionary words that name the object |
| `(ACTION routine)` | a property holding the object's handler routine |
| `(NORTH TO room)` and other exits | one property per direction |

An exit property's length selects its kind: go to a room, go if a global is set, go if a door
is open, call a routine, or print a refusal.

## The Infocom turn

The main loop repeats:

1. `PARSER` reads a line and sets the action `PRSA`, direct object `PRSO` and indirect object
   `PRSI`. A command that fails to parse ends the turn without time passing.
2. `PERFORM` runs once per direct object (several for "take all").
3. The room's handler is called with `M-END`.
4. `CLOCKER` runs the timers, unless the command was a meta-command such as SAVE or SCORE.

### Parser

The classic parser is one design, copied and extended from game to game:

1. `READ` fills the lexical buffer `P-LEXV` with dictionary addresses.
2. Each word is classified by the part-of-speech bits in its dictionary entry's data bytes:
   verb, preposition, adjective, object, direction, buzzword.
3. The sentence is reduced to a frame `P-ITBL`: a verb, up to two prepositions and the extents
   of up to two noun clauses.
4. `SYNTAX-CHECK` matches the frame against the verb's lines in the syntax table. A line gives
   the number of objects, the prepositions, attribute hints for a missing object, where to
   look for each object, and the action number.
5. `SNARF-OBJECTS` and `GET-OBJECT` resolve each noun clause by searching the room, the
   player's inventory and the global objects for objects whose noun and adjective properties
   match. `GWIM` supplies a missing object from the attribute hint.
6. An incomplete command is "orphaned": the parser asks a question and merges the next line
   into the saved frame.

Later Infocom games vary this. Some fork it heavily under other names. The version 6 games
use a different, table-driven shift-reduce parser. Journey takes its commands from menus.

### Handlers

`PERFORM` offers the action to handlers in a fixed order and stops at the first that returns
true:

1. the actor (`WINNER`)
2. the room, called with `M-BEG`
3. the verb's pre-action
4. the indirect object
5. the container of the direct object
6. the direct object
7. the verb's default routine

Handlers are routine addresses held in the `ACTION` property of objects and in the
`PREACTIONS` and `ACTIONS` tables indexed by action number. Room handlers are also called with
other reasons: on entry, to describe the room, and at the end of the turn. A handler that
returns `M-FATAL` cancels the rest of the turn.

### Timers

The clock is a table of entries: an enabled flag, a tick count and a routine.

- `QUEUE routine ticks` sets an entry's count. `ENABLE` and `DISABLE` set its flag.
- `CLOCKER` visits each enabled entry once a turn. It skips a count of zero, otherwise
  decrements it and calls the routine when the count was one or less.
- A positive count is a one-shot timer. A count of -1 stays negative, so the routine runs every
  turn: a daemon.
- `CLOCKER` then increments the move counter.

Later games replace enable and disable with `DEQUEUE`. Timer routines are ordinary code: they
test and change the same objects and globals, and often queue themselves again.

## The Inform turn

Stories compiled by [Inform 6][dm4] carry its library, which follows the same plan under other
names:

- **Grammar.** Each verb has grammar lines of tokens (`noun`, `held`, `multi`, a preposition, a
  routine) ending in an action. The compiler stores them in a grammar table in static memory,
  in one of two formats described in the [Inform Technical Manual][tm].
- **Objects.** An object's `name` property lists its dictionary words. A `parse_name` routine
  can replace that matching.
- **Actions.** The action goes to the `react_before` rules of objects in scope, the room's
  `before`, the object's `before`, then the action's `...Sub` routine, then `after` rules.
- **Time.** After each action the library runs active daemons and timers (`StartDaemon`,
  `StartTimer`, counting down a `time_left` property), each object's `each_turn`, and
  increments `turns`.

A story names its compiler: Inform writes its version as four characters at header offset
`$3c`.

## What a solver can rely on

- **Snapshots are cheap.** A state is a copy of dynamic memory, and most of it does not change
  between moves.
- **Vocabulary is data.** The dictionary and each object's name words bound the useful
  commands.
- **Grammar is data.** The syntax or grammar table lists every command shape and its action.
- **Dispatch is data.** Which routine handles a given action and object follows from property
  and table lookups.
- **Pending events are data.** The clock table says which routine runs in how many turns.
- **Identical-looking states differ.** Stories count moves and keep the last input in memory,
  so state comparison needs a mask over those addresses.
- **Two inputs are hidden.** The random generator and, in stories with timed input, the wall
  clock.

## References

- [Learning ZIL][lzil], Steven Eric Meretzky, 1995
- [Infocom source code][hs] and the [Obsessively Complete Infocom Catalog][catalog]
- [ZILF](https://foss.heptapod.net/zilf/zilf), a current ZIL compiler and assembler
- [The Inform Designer's Manual, fourth edition][dm4], Graham Nelson
- [The Inform Technical Manual][tm], Graham Nelson

[hs]: https://github.com/historicalsource
[catalog]: https://eblong.com/infocom/
[lzil]: https://eblong.com/infocom/other/Learning_ZIL_Meretzky_1995.pdf
[dm4]: https://inform-fiction.org/manual/html/contents.html
[tm]: https://inform-fiction.org/source/tm/TechMan.txt
