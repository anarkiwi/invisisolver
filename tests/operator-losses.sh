#!/bin/bash
set -euo pipefail
umask 077
for dir in "${@:?provide one or more operator ledgers}"; do
    for arm in drop recover; do
        report="$dir/$arm/comparison.json"
        study=$(jq -er .study "$report")
        echo "$dir $arm" >&2
        stoneburner --db "$dir/study.sqlite" explain "$study" "$arm" --gate replay |
            jq -e --slurpfile bundle "$dir/$arm/evidence.json" '
                .witnesses["/measurements"] as $pairs |
                $bundle[0] as $b |
                if $pairs != $b.measurements then error("changed measurements") else
                [$pairs | to_entries[] |
                    select(.value.solved == [1,0]) | $b.native.after[.key].diagnostics |
                    [.withheld, .stage, .stop]]
                | group_by(.) | map({loss: .[0], cases: length}) end'
    done
done
