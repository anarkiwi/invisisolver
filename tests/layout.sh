#!/bin/bash
set -euo pipefail
if (($# == 0)); then set -- 42 43; fi
solver=$(realpath target/release/invisisolver)
root=target/discovery
tests/discover.sh
tests/regress.sh
goal='your ranking was 1'
compare_play() {
    diff -u <(sed "2{/^Loading /d;}" "$1") <(sed "2{/^Loading /d;}" "$2")
}
start=$SECONDS
done_count=0
for seed in "$@"; do
    [[ $seed =~ ^[0-9]+$ ]]
    dir=$root/layout-$seed
    mkdir -p "$dir"
    story=$dir/suspended.z3
    if [[ -f $story ]]; then rm -- "$story"; fi
    "$solver" target/suspended.z3 --relocate "$seed" "$story" >"$dir/map.json"
    tests/discover.sh "$story" "$dir"
    jq -en --slurpfile a "$root/model.json" --slurpfile b "$dir/model.json" '
        $a[0].story != $b[0].story and ($a[0]|del(.story)) == ($b[0]|del(.story))' >/dev/null
    for task in brains locations camera; do
        compare_play "$root/$task.log" "$dir/$task.log"
        cmp <(jq .commands "$root/$task.json") <(jq .commands "$dir/$task.json")
    done
    "$solver" "$story" --learn-actions "$goal" target/oracle/train 1 >"$dir/trained.json"
    "$solver" "$story" --regress "$goal" "$dir/trained.json" 1 >"$dir/win.json"
    jq -er '.commands[]' "$dir/win.json" | /usr/games/dfrotz -m -p -s 1 "$story" >"$dir/win.log"
    grep -Fq "$goal." "$dir/win.log"
    cmp <(jq .commands target/oracle/result.json) <(jq .commands "$dir/win.json")
    compare_play target/oracle/result.log "$dir/win.log"
    ((++done_count))
    awk -v i="$done_count" -v total="$#" -v elapsed="$((SECONDS-start))" 'BEGIN {
        printf "layouts %d/%d, %.2f layouts/s\n", i, total, i/(1+elapsed)
    }' >&2
done
