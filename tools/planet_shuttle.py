"""Plan a stopped Alfie arrival from Planetfall's lifted shuttle callback."""

from math import gcd

from tools import model, room_history


def operand(callback, slot, operation):
    """Resolve the unique literal applied to a shuttle register."""
    (value,) = {
        arg["word"]
        for expr in callback["defs"].values()
        if expr.get("op") == operation
        and expr["args"][0].get("global", {}).get("slot") == slot
        for arg in expr["args"][1:]
    }
    return value


def schedule(
    distance, acceleration, braking, *, forward="push lever", reverse="tug lever"
):
    """Maximize peak velocity subject to a complete stop at the station."""
    # Departure changes speed before the first distance tick. Neutral takes one tick.
    unit = gcd(acceleration, braking)
    cycles, coast = divmod(distance, (acceleration + braking) // unit)
    if not cycles:
        raise ValueError("no stopped shuttle trajectory")
    up = cycles * braking // unit
    down = cycles * acceleration // unit
    return (
        [forward]
        + ["wait"] * (up - 1)
        + [reverse]
        + ["wait"] * coast
        + [reverse]
        + ["wait"] * (down - 1)
    )


def cross(args, prefix, ir=None):
    """Return the control suffix only after replay verifies a stopped crossing."""
    if ir is None:
        ir = room_history.lift(args)[1]
    callback = ir["functions"]["35422"]
    controls = schedule(
        operand(callback, 158, "eq_any"),
        operand(callback, 192, "add"),
        operand(callback, 192, "sub"),
    )
    commands = ["slide shuttle card through slot", *controls]
    turns = room_history.replay(args, prefix + commands)
    if room_history.current(turns[: len(prefix) + 1]) != 103:
        raise ValueError("expected Alfie Control East")
    arrival = {key: value for key, _, value in model.deltas(turns[-1])}
    if arrival.get("global:3") != 0 or arrival.get("global:192") != 0:
        raise ValueError("shuttle failed to stop at Lawanda")
    return commands
