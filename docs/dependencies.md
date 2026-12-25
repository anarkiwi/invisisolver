# Dependencies between fields, rooms and commands

These views explain what can change a field and what that change requires.
Use trusted stories and keep the reports private.

```sh
z=target/release/invisisolver
python3 -m tools.why target/zork1.z3 room=Cellar
python3 -m tools.why target/zork1.z3 attribute:240:11=1 --deep
"$z" target/zork1.z3 --ir --why=global:126!=0 >target/why.json
"$z" target/zork1.z3 --ir --handlers --world >target/world.json
"$z" target/zork1.z3 --ir --handlers --dispatch --trace=target/commands >target/events.json
```

## Goals

A goal is `FIELD=VALUE` or `FIELD!=VALUE`. Fields are `global:SLOT`,
`attribute:OBJECT:BIT`, `property:OBJECT:NUMBER` and `parent:OBJECT`.
`room=NAME` stands for global zero, which holds the current room in Infocom
stories. An object can be given by number or by a name that only one object has.

`why.graph` maps each requirement to its alternatives. Any entry of `any`
suffices, and an alternative needs everything in its `needs`.

* A field goal lists every instruction that can store the value. `initial`
  marks a value held at the start. `restores` marks a store of a saved copy.
* `ROUTINE/ATOM=VALUE` asks for a value inside a routine. It follows
  arguments to callers, results to returns, and exits to their rooms.
* `routine:BASE` lists what runs a routine: a command, a room exit, an object
  handler, a queued timer, the start of the story or another routine.
* `unknown` names an instruction the analysis cannot see through. An empty
  `any` means that no source supplies the value.

`condition` refers to a [formula](ir.md#complete-conditions) in `nodes`.
`tests` lists the field goals that each formula mentions. They are not all
required, since a formula can contain alternatives. By default these goals are
listed without being expanded. `--deep` expands them in turn until none is new.
The order of events is not modeled, and an alternative can be infeasible.

## Call targets

`--dispatch` follows indirect calls as well as direct ones. Each row of `calls`
gives a call site, its `targets` and the data binding each target: an object
property, an exit, an action table entry, a table word, an argument or a value
queued in a table. The search runs backward from the call operand through
arguments, globals, joins, results and table stores. Cyclic questions repeat
until their answers stop growing. `open` marks a site with a source outside
the analysis, such as player input. An unresolved exit lookup is assumed to use
one of the grammar's directions.

The disassembler accepts the same option. It decodes the recovered targets,
adds them to `routine:` references and lists them under `targets`. Attribute
references appear as `attribute:BIT` and `attribute:OBJECT:BIT`.

## World

* `roles` names the globals for the action, direct object, indirect object and
  actor. They come from the routine that indexes the action table.
* `timers` lists each clock call, the `condition` for calling an entry and the
  `callbacks`. Every operation on a callback has the site, table column and
  stored values. In three-word entries column 0 enables the entry, column 1
  counts down and column 2 holds the routine. Two-word entries hold the routine
  and the countdown, and clearing the routine stops the timer. 65535 is minus
  one, which never expires. A callback without operations is queued initially.
* `map.rooms` decodes each exit as open, blocked, conditional on a global,
  conditional on a door or computed by a routine, with the rooms it can return.
  `map.moves` lists all stores to the current room, including those outside
  the walking routine.
* `actors` lists each store to the actor global with its condition. `flags` are
  attributes the new actor must have.
* `flags` indexes attributes and numeric properties by the actions that test,
  set, clear, read or write them on their objects. An attribute set by opening
  and cleared by closing marks open containers, and a property compared while
  inserting holds a size or capacity.
* `vocabulary.objects` gives nouns and adjectives. Each adjective entry lists
  interchangeable words. `vocabulary.compared` locates words that the code
  treats specially, such as pronouns.

The [grammar](extraction.md#grammar-and-dispatch) maps actions to command
templates, attribute hints and search flags.

## Replay events

Each turn of a trace has `events` in execution order. `write` gives the field
with its old and new contents. `action` gives an action number, its handler and
the objects passed to it. `call` is any other indirect call and `random` is a
draw.

With `--dispatch`, replay checks the static results. An observed call absent
from `calls`, a store at an unknown site, or a stored value outside a complete
value set is added to `trace.checks.mismatches`. `calls` counts the distinct
calls that passed. `writes` counts distinct stored values under `closed` when a
complete set contains them, and under `open` when the set was incomplete and the
value could not be tested.
