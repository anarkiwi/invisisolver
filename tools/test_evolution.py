"""Check assistance separation, native accounting and independent replay."""

import json

from tools import evolution


def test_evolution(tmp_path, capsys):
    """Block order is withheld while the interaction multiset stays fixed."""
    root = str(tmp_path)
    evolution.main([root, "--compile"])

    def blocks(stage):
        return json.loads((tmp_path / f"{stage}.json").read_bytes())["blocks"]

    ordered = blocks("A")
    shuffled = blocks("B")
    assert ordered != shuffled and sorted(map(str, ordered)) == sorted(
        map(str, shuffled)
    )
    assert sorted(str(x) for group in ordered for x in group) == sorted(
        str(x) for (x,) in blocks("C")
    )
    assert all(
        len(a["before"]) <= len(b["before"])
        for (a,), (b,) in zip(blocks("C"), blocks("reads"), strict=True)
    )
    evolution.main([root, "--budget", "3000"])
    row = json.loads((tmp_path / "B-genetic.json").read_bytes())
    assert row["win"] and row["joint"] == 3 and row["hits"]
    assert row["first_win"] <= row["probes"] <= 3000
    capsys.readouterr()
    evolution.main([root, "--study", "--budget", "3000", "--seeds", "1"])
    result = json.loads(capsys.readouterr().out)
    assert result["genetic"]["B-1"]["commands"] == row["commands"]
