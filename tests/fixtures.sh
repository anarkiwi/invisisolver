#!/bin/sh
set -eu
mkdir -p target
inform6 -v3 tests/puzzle.inf target/puzzle.z3
inform6 -v3 tests/timed.inf target/timed.z3
inform6 -v3 tests/counter.inf target/counter.z3
inform6 -v4 tests/windows.inf target/windows.z4
inform6 -v5 tests/windows.inf target/windows.z5
if [ ! -f target/zork1.z3 ]; then
    curl -fsSL https://raw.githubusercontent.com/historicalsource/zork1/97b7b3d68c075dd9af7da499c3e9690ada3471fd/zork1.zip -o target/zork1.z3
fi
echo '37084966477dff679282de42974b2077156b1bd68fad92a65d4ea94d8eb64d79  target/zork1.z3' | sha256sum -c -
if [ ! -f target/suspended.z3 ]; then
    curl -fsSL https://raw.githubusercontent.com/historicalsource/suspended/ce4b8edf322227593bb8bb96b9f693ee7fb169ac/suspended.zip -o target/suspended.z3
fi
echo 'e499cef6be2af274937591bf05ba275f4b383fb35ee8f0e1e9f47b940275d655  target/suspended.z3' | sha256sum -c -
if [ ! -f target/planetfall.z3 ]; then
    curl -fsSL https://raw.githubusercontent.com/historicalsource/planetfall/7e7af123451789d7d1e59a057e299d6ceed43df8/planetfall.zip -o target/planetfall.z3
fi
echo '94add8ed336846aad0130cd3db08a83f6e38f0a2180412b25432b6cfb8ccf80e  target/planetfall.z3' | sha256sum -c -
if [ ! -f target/zork3.z3 ]; then
    curl -fsSL https://raw.githubusercontent.com/historicalsource/zork3/3ec9ed412b5f3cafe65d83c727d07db1fe4a86a8/zork3.zip -o target/zork3.z3
fi
echo 'b637a242865d059890184164ce8dec28554cc80901dcbf26c740b2d1ed0d4eb8  target/zork3.z3' | sha256sum -c -
if [ ! -f target/zork2.z3 ]; then
    curl -fsSL https://raw.githubusercontent.com/historicalsource/zork2/3da9661098809788a99cef00f00c865c6c204f96/zork2.zip -o target/zork2.z3
fi
echo '3ae7d5558943e9721f3e4b273c8a7faec1a03a604e1ae4ee1cde472c21cb24ac  target/zork2.z3' | sha256sum -c -
