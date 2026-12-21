#!/bin/sh
set -eu
mkdir -p target
inform6 -v3 tests/puzzle.inf target/puzzle.z3
if [ ! -f target/zork1.z3 ]; then
    curl -fsSL https://raw.githubusercontent.com/historicalsource/zork1/97b7b3d68c075dd9af7da499c3e9690ada3471fd/zork1.zip -o target/zork1.z3
fi
echo '37084966477dff679282de42974b2077156b1bd68fad92a65d4ea94d8eb64d79  target/zork1.z3' | sha256sum -c -
