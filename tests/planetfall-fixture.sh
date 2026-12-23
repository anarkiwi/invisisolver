#!/bin/bash
umask 077
mkdir -p target/oracle
source_file=target/oracle/planetfall.step1
story=target/planetfall.z3
if [[ ! -s $source_file ]]; then
    curl -fsSL https://www.ifarchive.org/if-archive/infocom/hints/solutions/planetfall.step1 -o "$source_file"
fi
sha256sum -c - <<HASHES
d5ba45dda8f167875abfdc86955efdbcf1d14df46088582962d1d8b66b01a23d  $source_file
94add8ed336846aad0130cd3db08a83f6e38f0a2180412b25432b6cfb8ccf80e  $story
HASHES

verify_planetfall() {
    local seed=$1 commands=$2 log=$3
    /usr/games/dfrotz -m -p -s "$seed" "$story" <"$commands" >"$log"
    grep -Fq 'your promotion to Lieutenant First Class.' "$log"
    grep -Fq 'Your score would be 80 (out of 80 points)' "$log"
}
