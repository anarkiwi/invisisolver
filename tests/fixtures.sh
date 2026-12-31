#!/bin/sh
set -eu
mkdir -p target
inform6 -v3 tests/puzzle.inf target/puzzle.z3
inform6 -v3 tests/timed.inf target/timed.z3
inform6 -v3 tests/scheduled.inf target/scheduled.z3
inform6 -v3 tests/world.inf target/world.z3
inform6 -v3 tests/hazard.inf target/hazard.z3
inform6 -v3 tests/discovery.inf target/discovery.z3
inform6 -v3 tests/deadline.inf target/deadline.z3
inform6 -v3 tests/history.inf target/history.z3
inform6 -v3 tests/counter.inf target/counter.z3
inform6 -v3 tests/aggregate.inf target/aggregate.z3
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
