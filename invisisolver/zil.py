"""Read compact ZIL text as Python objects and as a program model."""

import argparse
from dataclasses import dataclass, field
from functools import cache
import json
from pathlib import Path

from lark import Lark, Transformer


class Form(tuple):
    """An application in angle brackets."""

    @property
    def head(self):
        """The first item when it is an atom."""
        return self[0] if self and isinstance(self[0], Atom) else None


class Group(tuple):
    """A parenthesized list."""


class Atom(str):
    """A bare word."""


class Text(str):
    """The body of a string literal."""


@dataclass(frozen=True)
class GVal:
    """A global or object reference, written with a comma."""

    name: str


@dataclass(frozen=True)
class LVal:
    """A local reference, written with a period."""

    name: str


class _Build(Transformer):
    start = list
    form = Form
    group = Group

    def gval(self, items):
        """Wrap the atom after a comma."""
        return GVal(str(items[0]))

    def lval(self, items):
        """Wrap the atom after a period."""
        return LVal(str(items[0]))

    def INT(self, token):  # pylint: disable=invalid-name
        """Read a decimal integer."""
        return int(token)

    def ATOM(self, token):  # pylint: disable=invalid-name
        """Keep a bare word."""
        return Atom(token)

    def STRING(self, token):  # pylint: disable=invalid-name
        """Drop the quotes of a string."""
        return Text(token[1:-1])


@cache
def _parser():
    grammar = Path(__file__).with_name("zil.lark").read_text(encoding="utf8")
    return Lark(grammar, parser="lalr", transformer=_Build())


def read(text):
    """Return the top-level forms of ZIL text."""
    return _parser().parse(text)


def numbered(atom, letter):
    """The number of an atom such as L3, G12, A5, P11 or R1234, or None."""
    if isinstance(atom, str) and atom[:1] == letter and atom[1:].isdecimal():
        return int(atom[1:])
    return None


@dataclass
class Thing:
    """A declared object."""

    name: str
    number: int
    properties: dict = field(default_factory=dict)
    parent: str = ""
    flags: frozenset = frozenset()


@dataclass
class Routine:
    """A routine with the initial values of its locals."""

    name: str
    defaults: list
    body: tuple


class Program:  # pylint: disable=too-many-instance-attributes
    """Objects, routines and initial memory of one story."""

    def __init__(self, forms):
        self.version = 3
        self.objects = {}
        self.routines = {}
        self.memory = {}
        for form in forms:
            head = form.head
            if head == "VERSION":
                self.version = form[1]
            elif head == "OBJECT":
                self._object(form)
            elif head == "ROUTINE":
                self._routine(form)
            elif head == "CONSTANT" and isinstance(form[2], Form):
                start = int(form[1].partition("-")[2])
                for offset, byte in enumerate(form[2][2:]):
                    self.memory[start + offset] = byte
        self.things = {thing.number: thing for thing in self.objects.values()}
        self.globals = self.word(12)
        self.static = self.word(14)
        self.defaults = self.word(10)
        self.packed = {}
        for name in self.routines:
            packed = self.pack(name)
            if packed is not None:
                self.packed[packed] = name

    def pack(self, name):
        """The packed address of a routine named by its byte address, or None."""
        scale = {6: None, 7: None, 8: 8}.get(self.version, 2 if self.version < 4 else 4)
        address = numbered(name, "R")
        if scale is None or address is None or address % scale:
            return None
        return address // scale

    def _object(self, form):
        thing = Thing(str(form[1]), len(self.objects) + 1)
        for group in form[2:]:
            number = numbered(group[0], "P")
            if group[0] == "IN":
                thing.parent = str(group[1])
            elif group[0] == "FLAGS":
                thing.flags = frozenset(numbered(flag, "A") for flag in group[1:])
            elif number is not None:
                data = bytearray()
                for item in group[1:]:
                    data += (
                        bytes((item,))
                        if isinstance(item, int)
                        else self.pack(item).to_bytes(2, "big")
                    )
                thing.properties[number] = bytes(data)
        self.objects[thing.name] = thing

    def _routine(self, form):
        defaults = [item[1] if isinstance(item, Group) else 0 for item in form[2]]
        self.routines[str(form[1])] = Routine(str(form[1]), defaults, form[3:])

    def byte(self, address):
        """The initial byte at an address, or None when no table declares it."""
        return self.memory.get(address)

    def word(self, address):
        """The initial big-endian word at an address, or None."""
        high, low = self.memory.get(address), self.memory.get(address + 1)
        return None if high is None or low is None else high * 256 + low

    def default(self, number):
        """The default value of a property, or None."""
        return None if self.defaults is None else self.word(self.defaults + 2 * (number - 1))


def command(description, summarise, flags=()):
    """Run a command that reads a ZIL file and writes a summary of it as JSON."""
    parser = argparse.ArgumentParser(description=description)
    parser.add_argument("zil", type=Path)
    parser.add_argument("output", type=Path)
    for flag, text in flags:
        parser.add_argument(flag, action="store_true", help=text)
    args = parser.parse_args()
    summary = summarise(Program(read(args.zil.read_text(encoding="utf8"))), args)
    args.output.write_text(json.dumps(summary, indent=1) + "\n", encoding="utf8")
    return summary
