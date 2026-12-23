"""Invert V3 ZIL grammar templates into candidate command bindings."""

from collections import defaultdict
from dataclasses import dataclass
from hashlib import sha256

from tools.exchange import spelling
from tools.producers import object_vocabulary
from tools.world import inventory
from tools.zil import word


@dataclass(frozen=True)
class Index:
    """Story-local dictionary and grammar, independent of live parser scope."""

    forms: dict
    directions: dict
    motion: set
    nouns: dict
    adjectives: dict
    actors: set
    ignored: set


def _stem(token):
    """V3 stores six Z-characters, including shifts for numbers and punctuation."""
    cost = 0
    for i, letter in enumerate(token):
        cost += 1 if "a" <= letter <= "z" else 2
        if cost > 6:
            return token[:i]
    return token


def _ignored(data):
    """Use the vocabulary's buzz words, preserving operators on noun lists."""
    base = word(data, 8)
    header = base + 1 + data[base]
    start = header + 3
    step = data[header]
    return {
        spelling(data, i)
        for i in range(start, start + step * word(data, header + 1), step)
        if data[i + 4] == 4
    } - {"all", "and", "both", "but", "except", "then", "one"}


def _forms(grammar):
    forms = defaultdict(list)
    for form in grammar["forms"]:
        for row in form["templates"]:
            if not row["template"]:
                continue
            count, *preps = row["syntax"][:3]
            pattern = []
            for position, prep in enumerate(preps):
                if prep:
                    pattern.append(grammar["prepositions"][str(prep)])
                if position < count:
                    pattern.append(None)
            for alias in grammar["verbs"][str(row["verb"])]:
                forms[alias].append((form["routine"], row["template"], pattern))
    return dict(forms)


def compile_index(story, ir):
    """Compile vocabulary, forms, and aliases from a matching static IR."""
    data = story.read_bytes()
    if sha256(data).hexdigest() != ir["story_sha256"]:
        raise ValueError("IR story mismatch")
    grammar = ir["grammar"]
    parents, names, adjectives = object_vocabulary(data, tuple(ir["objects"].items()))
    nouns = defaultdict(list)
    for obj, words in names.items():
        for noun in words:
            nouns[noun].append(obj)
    rooms = {
        int(k.split(":")[1])
        for k in inventory(data)
        if k.startswith("property:") and k.split(":")[2] in grammar["directions"]
    }
    return Index(
        _forms(grammar),
        {
            alias: int(key)
            for key, words in grammar["directions"].items()
            for alias in words
        },
        {
            alias
            for words in grammar["verbs"].values()
            if "go" in words
            for alias in words
        },
        dict(nouns),
        {obj: frozenset(words) for obj, words in adjectives.items()},
        {obj for obj, parent in parents.items() if parent in rooms},
        _ignored(data),
    )


def _objects(index, words):
    if words:
        for obj in index.nouns.get(words[-1], ()):
            if not words[:-1] or index.adjectives.get(obj, frozenset()).issuperset(
                words[:-1]
            ):
                yield obj


def _match(index, pattern, words):
    """Match every valid split, including adjacent noun phrases."""
    if not pattern:
        if not words:
            yield ()
        return
    first, *rest = pattern
    if first is not None:
        if words and words[0] in first:
            yield from _match(index, rest, words[1:])
        return
    for end in range(1, len(words) - len(rest) + 1):
        for obj in _objects(index, words[:end]):
            for tail in _match(index, rest, words[end:]):
                yield obj, *tail


def _body(index, words):
    if not words:
        return
    if len(words) == 1 or (len(words) == 2 and words[0] in index.motion):
        direction = index.directions.get(words[-1])
        if direction is not None:
            yield None, "<direction>", None, None, direction
            return
    for routine, template, pattern in index.forms.get(words[0], ()):
        for objects in _match(index, pattern, words[1:]):
            direct, indirect = (objects + (None, None))[:2]
            yield routine, template, direct, indirect, None


def parse(index, command):
    """Yield lexical candidates. Visibility and dynamic guards require a VM."""

    def words(text):
        return [w for w in map(_stem, text.split()) if w not in index.ignored]

    who, comma, body = command.lower().strip().removesuffix(".").rpartition(",")
    actors = [None]
    if comma:
        actors = sorted(index.actors.intersection(_objects(index, words(who))))
    for routine, template, direct, indirect, direction in dict.fromkeys(
        _body(index, words(body))
    ):
        for actor in actors:
            yield {
                "routine": routine,
                "template": template,
                "actor": actor,
                "direct": direct,
                "indirect": indirect,
                "direction": direction,
            }


def parse_number(index, command, token):
    """Bind one unsigned decimal argument through the parser's dictionary token."""
    if not token or token not in index.nouns:
        return
    words = command.strip().removesuffix(".").split()
    positions = [i for i, w in enumerate(words) if w.isascii() and w.isdecimal()]
    if len(positions) != 1:
        return
    pos = positions[0]
    digits = words[pos].lstrip("0") or "0"
    if len(digits) > 5 or int(digits) > 65535:
        return
    words[pos] = token
    for match in parse(index, " ".join(words)):
        if any(match[role] in index.nouns[token] for role in ("direct", "indirect")):
            yield {**match, "number": int(digits)}
