"""Stories that tests take from the fixture cache."""

import pytest
from fixturecache import Cache, Manifest


def pinned(name):
    """Return the cached story of a name in the manifest, or skip the test."""
    story = Cache().get(Manifest.load("tests/infocom.toml")[name].sha256)
    if story is None:
        pytest.skip("run fixturecache fetch tests/infocom.toml")
    return story
