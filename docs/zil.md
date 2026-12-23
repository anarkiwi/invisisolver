# Auditing source abstractions

Run from the repository root with the Python dependencies, release solver and trusted V3 stories prepared. The first run resolves a SHA-256 pinned source ZIP from [the archive manifest](../tests/zil.toml) through fixturecache. Use private storage for the cache and reports. Archives are read in memory. The solver never reads source or oracle data during search.

```sh
umask 077
python -m tools.zil planetfall --only I-POD-TRIP --strict >target/trip.json
python -m tools.zil zork1 --solution tests/oracles/planning/mail.solution >target/mail.json
jq '.summary,.events,.partial_files' target/trip.json
```

Names default to `target/NAME.z3`. The suspended_mac fixture resolves the Mac story via tests/infocom.toml. Override with `--story PATH` or `--solver PATH`. Set FIXTURECACHE_OFFLINE=1 for cached runs. The [solution ablation](zil-ablation.md) compares word coverage and structural coverage.

## Evidence and limits

* Compare the recorded story hash, release and serial with the archive name and source hash. Archive labels cannot establish exact correspondence. Witness targets a different release by default. Suspended has separate later and Mac sources.
* The reader collects top-level forms across all ZIL units, including alternate files. It consumes semicolon comments as expressions. For malformed units it records the first error line in `partial_files` and retains complete preceding forms. It does not run the compiler, expand macros or select conditional builds.
* Compiler object order and global slots are candidates only when the first property pointer, object links and literal global initializers agree. Without this evidence the comparison withholds compiler symbols. Unique six-character verb and arity pairs link SYNTAX handlers to decoded grammar actions. Compiler bindings take precedence, following aligned call sequences from the entry routine when the argument counts agree. A second lift includes discovered callbacks. These checks reduce ambiguity but cannot prove routine identity.
* The denominator is explicit SETG, MOVE, REMOVE, FSET, FCLEAR, PUT, PUTB and PUTP sites in top-level ROUTINE bodies. A match needs a distinct effect PC, equal operands after SSA expansion and all modeled COND, AND and OR guard expressions with their polarity. Extra IR guards are allowed. Locals, unsupported expressions and unknown names can yield `unresolved`. Missing function mappings yield `unbound`. Inspect `missing` and `guard_mismatch` for lowering differences, source drift or lost semantics. The audit does not prove execution order, reachability or full equivalence.
* `events` exposes derived IR rules whose update and effect both matched. The rule itself is additional evidence for inspection. `--strict` requires at least one supported site and all selected sites matched. Whole-archive strict checks also fail on partial files. A scoped check covers only parsed sites in the named routine.

The audit shares the [object inventory and transition representation](model.md)
with the model tool. It uses the same binary layout, expanded dispatch roots
and normalized guards. Matched sites record their target and SSA value.
Source matching remains structural so inferred bounds cannot turn a mismatched
operation into a source match.
