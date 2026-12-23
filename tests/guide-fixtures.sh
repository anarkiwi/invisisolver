#!/bin/bash
set -euo pipefail
umask 077
mkdir -p target/ablation target/oracle
fetch_guide() {
    local dest=$1 sha=$2 url=$3
    if [[ ! -s $dest ]]; then
        curl -fsSL --max-time 60 --retry 2 "$url" -o "$dest.part"
        echo "$sha  $dest.part" | sha256sum -c -
        mv "$dest.part" "$dest"
    fi
    echo "$sha  $dest" | sha256sum -c -
}
rev=aa11f7724523e53a5f10adfd31089d8de8ff67d9
fetch_guide target/ablation/zork1.jericho \
    101418bedf6f493c21b7da6cc74d9e9b4889699b84dedd1211e23e3416a35acf \
    "https://raw.githubusercontent.com/microsoft/jericho/$rev/jericho/game_info.py"
fetch_guide target/oracle/suspended.txt \
    e85ece91b430bba07c0a8af8689983f0c9e6d96a73beec9a303854e711947ccb \
    https://www.ifarchive.org/if-archive/infocom/hints/solutions/suspended.txt
