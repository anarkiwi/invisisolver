"""Bind Suspended maintenance requirements to literal handler guards."""

from tools import exchange, story_ops, victory_slice


def number(field):
    """Object number in an indexed field."""
    return int(field.split(":")[1])


def placements(row):
    """Positive containment guards on one successful write."""
    return {
        number(read["field"]): read["in"][0]
        for guard in row["guards"]
        for read in guard["reads"]
        if read["field"].startswith("parent:") and len(read.get("in", ())) == 1
    }


class Parts:
    """Resolve power and vision writers, parts and parser vocabulary."""

    def __init__(self, data, ir, roots, fields):
        self.data = data
        self.adjectives = exchange.adjectives(data)
        self.index = victory_slice.Slice(ir, roots, fields)
        self.names = ir["objects"]

    def code(self, obj, prefix):
        """Unique inventory identifier in the object's adjective property."""
        prop = self.index.fields[f"property:{obj}:10"]
        start = prop["address"]
        (code,) = (
            stem
            for byte in self.data[start : start + prop["width"]]
            if (stem := exchange.spelling(self.data, self.adjectives[byte])).startswith(
                prefix
            )
        )
        return code

    def opening(self, obj):
        """Identify the handler setting the container's open bit."""
        field = f"attribute:{obj}:8"
        key, _ = story_ops.writer(self.index, field, 1)
        return field, self.index.describe(key)

    def power(self, device, fuse):
        """The button needs the seated fuse and a set of chip placements."""
        field, row = self.opening(device)
        sockets = placements(row)
        if sockets.pop(fuse, None) != device:
            raise ValueError("power handler missing fuse guard")
        (button,) = (number(k) for k in row["roots"] if k.startswith("property:"))
        (action,) = (
            r["in"][0]
            for g in row["guards"]
            for r in g["reads"]
            if r.get("role") == "action" and "in" in r
        )
        (template,) = (
            t["template"]
            for t in self.index.actions[action]
            if t["syntax"][:3] == [1, 0, 0]
        )
        return (
            field,
            template.replace("<direct>", self.names[str(button)].lower()),
            sockets,
        )

    def optics(self, panel):
        """Join the technician's tool check to the handler restoring vision."""
        field, row = self.opening(panel)
        reads = [r for g in row["guards"] for r in g["reads"]]
        (actor,) = (r["in"][0] for r in reads if r["field"] == "global:114")
        (tool,) = (
            r["field"]
            for r in reads
            if r["field"].startswith("attribute:") and r.get("in") == [1]
        )
        (vision,) = (r["field"] for r in reads if r.get("not_in") == [0])
        (restore,) = (
            k
            for k, v in self.index.writers[vision]
            if v == {"word": 1} and self.index.sites[k][0] == row["routine"]
        )
        required = placements(self.index.describe(restore))
        return (
            field,
            actor,
            tool,
            vision,
            {obj for obj, dest in required.items() if dest == panel},
        )
