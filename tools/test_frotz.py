"""Compare the solver's interpreter with dfrotz on the V4 and V5 stories."""

from pathlib import Path

import pytest
from fixturecache import Cache, Manifest

from tools import frotz

REPLAYS = sorted(Path("tests/replays").glob("*.txt"))


def stop(kind="ReadLine", text="", transcript="", recording=True):
    """Describe one stop of the interpreter."""
    return {
        "stop": kind,
        "text": text,
        "transcript": transcript,
        "recording": recording,
        "upper": " Room  Score: 0",
        "cursor": None,
    }


def test_differences():
    """Accept other line breaks, and report missing text in each window."""
    stops = [
        stop(text="Hello there.\n>", recording=False),
        stop(text="On.\n>", transcript="Start.\n>"),
        stop("Timer(false)"),
        stop(text="A long line.\n>", transcript="A long line.\n>"),
    ]
    inputs = ["script", "look\\1", "quit"]
    assert list(frotz.keyboard(stops, inputs, 5)) == [
        *("\\s", "script", "transcript", "\\s", "look\\1", "\\s", "quit")
    ]
    screen = "Hello\nthere.\n> Room Score: 0"
    script = "Start.\n>look\nA long\nline.\n>quit"
    assert not list(frotz.differences(stops, inputs, (screen, script), True))
    script = script.replace("long", "short")
    found = list(frotz.differences(stops, inputs, ("Hello", script), True))
    assert [line.partition(":")[0] for line in found[:3]] == [
        *("transcript", "screen", "screen")
    ]
    assert found[-1].startswith("upper window")


def test_files():
    """Name a file for each request, and a transcript only once before V5."""
    stops = [stop(recording=on) for on in (True, False, True)] + [stop("Save")]
    assert list(frotz.keyboard(stops, "abc", 4)).count("transcript") == 1
    keys = list(frotz.keyboard(stops, "abc", 5))
    assert keys.count("transcript") == 2 and keys[-1] == "/nonexistent/file"


@pytest.mark.skipif(not Path(frotz.DFROTZ).exists(), reason="install frotz")
@pytest.mark.parametrize("inputs", REPLAYS, ids=lambda path: path.stem)
def test_replay(inputs):
    """Every transcript matches, whatever the story prints."""
    story = Cache().get(Manifest.load("tests/infocom.toml")[inputs.stem].sha256)
    if story is None:
        pytest.skip("run fixturecache fetch tests/infocom.toml")
    assert not frotz.compare(story, inputs, 1)
