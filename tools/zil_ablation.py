"""Static vocabulary and grammar coverage of local solution commands."""

from collections import Counter, defaultdict
import hashlib
import json


def _word(token):
    return token.lower()[:6]


def _names(objects, units):
    names = defaultdict(list)
    for label in objects.values():
        words = list(map(_word, label.split()))
        if words:
            names[words[-1]].append(set(words[:-1]))
    for forms in units.values():
        for form in forms:
            if form.head not in {"OBJECT", "ROOM"}:
                continue
            props = defaultdict(set)
            for field in form.items[2:]:
                if getattr(field, "head", "") in {"SYNONYM", "ADJECTIVE"}:
                    props[field.head].update(
                        _word(x)
                        for x in field.items[1:]
                        if isinstance(x, str) and not x.startswith('"')
                    )
            for noun in props["SYNONYM"]:
                names[noun].append(props["ADJECTIVE"])
    return names


def _grammar(grammar, aliases):
    def spellings(group, key):
        words = grammar[group][str(key)]
        return tuple(map(_word, words if aliases else words[:1]))

    patterns = defaultdict(list)
    for key in grammar["directions"]:
        for direction in spellings("directions", key):
            patterns[direction].append(())
    for form in grammar["forms"]:
        for row in form["templates"]:
            if row["template"] is None:
                continue
            arity, *preps = row["syntax"][:3]
            pattern = []
            for index, prep in enumerate(preps):
                if prep:
                    pattern.append(spellings("prepositions", prep))
                if index < arity:
                    pattern.append(None)
            for verb in spellings("verbs", row["verb"]):
                patterns[verb].append(tuple(pattern))
    return patterns


def _phrase(words, names):
    if words and words[0] in {"a", "an", "the"}:
        words = words[1:]
    return bool(words) and any(
        modifiers.issuperset(words[:-1]) for modifiers in names.get(words[-1], ())
    )


def _match(words, pattern, names):
    if not pattern:
        return not words
    slot, *rest = pattern
    if slot is not None:
        return bool(words) and words[0] in slot and _match(words[1:], rest, names)
    return any(
        _phrase(words[:end], names) and _match(words[end:], rest, names)
        for end in range(1, len(words) - len(rest) + 1)
    )


def _covered(command, grammar, names):
    if "${" in command or "and" in command.replace(",", " ").split():
        return False
    actor, addressed, body = command.rpartition(",")
    if addressed and not _phrase(list(map(_word, actor.split())), names):
        return False
    words = list(map(_word, body.split()))
    return bool(words) and any(
        _match(words[1:], pattern, names) for pattern in grammar.get(words[0], ())
    )


def _scores(lines, commands, checkpoints, misses):
    prefix = next(
        (i for i, line in enumerate(lines) if line.lower() in misses), len(lines)
    )
    return {
        "matched": commands.total() - sum(misses.values()),
        "distinct": len(commands) - len(misses),
        "misses": misses,
        "covered_prefixes": [
            name for name, turn in checkpoints.items() if turn <= prefix
        ],
    }


def _lexical(grammar, names, commands):
    words = set(grammar) | set(names) | {"a", "an", "the"}
    for patterns in grammar.values():
        for pattern in patterns:
            for prep in pattern:
                if prep:
                    words.update(prep)
    for choices in names.values():
        for modifiers in choices:
            words.update(modifiers)
    return {
        cmd: n
        for cmd, n in commands.items()
        if "${" in cmd
        or not words.issuperset(map(_word, cmd.replace(",", " ").split()))
    }


def ablate(units, ir, solution):
    """Cross decoded grammar aliases with source object vocabulary."""
    lines = [
        line
        for raw in solution.read_text(encoding="utf-8").splitlines()
        if (line := raw.strip()) and not line.startswith(("#", "@"))
    ]
    checkpoints = milestones(solution.with_suffix(".json"), ir, lines)
    commands = Counter(line.lower() for line in lines)
    arms = {}
    for aliases, labels in enumerate(
        (("canonical", "vocabulary"), ("aliases", "both"))
    ):
        grammar = _grammar(ir["grammar"], aliases)
        for label, source in zip(labels, ({}, units), strict=True):
            names = _names(ir["objects"], source)
            misses = {
                c: n for c, n in commands.items() if not _covered(c, grammar, names)
            }
            arms[label] = _scores(lines, commands, checkpoints, misses)
            arms[label]["without_parser"] = _scores(
                lines, commands, checkpoints, _lexical(grammar, names, commands)
            )
    return {
        "milestones": checkpoints,
        "commands": commands.total(),
        "distinct": len(commands),
        "arms": arms,
    }


def milestones(path, ir, lines):
    """Verify literal solution prefixes against paired solver checkpoints."""
    if not path.exists():
        return {}
    oracle = json.loads(path.read_text(encoding="utf-8"))
    if oracle["story_sha256"] != ir["story_sha256"]:
        raise ValueError("solution oracle story mismatch")
    turns = {}
    for goal in oracle["goals"]:
        if "prefix_sha256" in goal:
            turn = goal["turn"]
            digest = hashlib.sha256("\n".join(lines[:turn]).encode()).hexdigest()
            if not 0 <= turn <= len(lines) or digest != goal["prefix_sha256"]:
                raise ValueError(f"solution prefix mismatch at turn {turn}")
            turns[goal["id"]] = turn
    return turns
