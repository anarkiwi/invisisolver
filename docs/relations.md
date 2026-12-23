# Relational queries on V3 routines

Build a private [object and transition model](model.md) from a trusted story.
Install the Python dependencies from requirements.txt. The Z3 tool consumes
the full model, including its SSA routines. It never needs a solution or ZIL.

```sh
umask 077
python -m tools.model target/zork1.z3 > target/zork1-model.json
python -m tools.relations target/zork1-model.json tests/relations/mail.json
python -m tools.model target/planetfall.z3 > target/planetfall-model.json
python -m tools.relations target/planetfall-model.json tests/relations/pod.json
python -m tools.relations target/planetfall-model.json tests/relations/timing.json
```

The mail query asks which object has to be the direct object for a particular
open instruction to change the mailbox flag. The pod query asks for a single
callback prefix placing two items in the same room. Change one destination to
a different room to check the correlation. The timing query starts with the
counter at zero and allows complete callback invocations before the final
prefix. Its length counts callback invocations. Scheduling those callbacks
from player commands remains a separate search problem.

## Query

| Key | Meaning |
|---|---|
| `story_sha256` | Optional identity check against the model. Include it for reusable fixtures. |
| `actions` | Nonempty list of permitted routine invocations. Decimal `routine` is a byte address in `functions`. |
| `args` within an action | Up to three unsigned words. Use JSON null for an argument to solve for. Trailing omitted arguments take header defaults. |
| `through` within an action | Stop just after the first execution of this transition PC in the routine. When present, only such prefixes can be the last step. Earlier steps must be complete routines. |
| `before` | Initial field equalities. Omitted values remain symbolic, even when an initial value appears in the inventory. |
| `goal` | Nonempty conjunction of final field equalities. |
| `watch` | Extra field names to report in the witness and check for necessity. |
| `limit` | Maximum positive number of steps, default 1. Repetition is allowed. |
| `depth` | Nested direct calls per invocation, default 1. |
| `unroll` | Back edges per invocation, default 0. |
| `timeout_ms` | Per Z3 check, default 0 for no solver timeout. |

Use scalar inventory keys such as `global:72`, `attribute:230:11`,
`property:230:10` and `parent:52`. Values are unsigned words or bytes,
with flags represented by 0 and 1. Model addresses and slots have the same
conventions as [the IR](ir.md). Keep results private.

## Results and scope

* `sat` supplies a witness for all goals simultaneously. Each step records
  the zero-based action index, supplied arguments and resulting watched values.
  `shortest` means no shorter positive sequence was possible in this model.
* `required_at_length` contains individual entry values that could not be
  changed while still achieving the goal at this length, including explicit
  assumptions. Each value is checked by attempting to solve for a different
  value. It is a partial description of the regressed relation. Other values
  in the witness are examples.
* `unsat` rules out the supplied choices within the requested horizon under
  the modeled semantics. `unknown` signals an inconclusive check or a feasible
  coverage gap without a witness. A successful witness can coexist with an
  incomplete alternative. In that case `incomplete` is true and the tool
  withholds necessity claims. `unsupported` lists encountered instruction
  sites, including sites later excluded by constraints.

The compiler uses 16-bit bitvectors, signed comparisons, signed remainder
and a shared big-endian byte array. It tracks loads at their source PCs,
merges all SSA values under the same branch choice, and substitutes actual
arguments and memory into cached direct-call summaries. Regression substitutes
each alternative's resulting memory into the remaining goal, with a shared
choice for the entire state. A separate formula tracks incomplete paths.

The model assumes valid addresses and a fixed object and property layout.
Initial parent numbers are bounded. Moves update the parent relation only.
Child and sibling operations, random draws, input, unresolved calls and opaque
effects create coverage gaps. Raw table operations assume valid memory and
must respect the layout and the parent-only abstraction. Output is assumed
to have no memory effects. No full tree invariant, parser, RNG, scheduler
or reachability from boot is imposed. A satisfiable routine sequence therefore
needs VM replay before it can serve as a walkthrough.
