#!/bin/sh
set -eu
rev=97f5813086a9adabb70114b12aa5a2073458bc91
mkdir -p .deps
git init -q .deps/folly
if ! git -C .deps/folly cat-file -e "$rev"; then
    git -C .deps/folly fetch --depth=1 https://github.com/bkirwi/folly.git "$rev"
fi
git -C .deps/folly archive "$rev" encrusted-heart > .deps/vm.tar
tar -xf .deps/vm.tar -C .deps
git apply --directory=.deps vm.patch
