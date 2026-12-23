#!/bin/bash
set -euo pipefail
umask 077
mkdir -p target/ablation
cd target/ablation

rev=aa11f7724523e53a5f10adfd31089d8de8ff67d9
if [[ ! -s zork1.jericho ]]; then
    curl -fSL --retry 2 --max-time 60 \
        "https://raw.githubusercontent.com/microsoft/jericho/$rev/jericho/game_info.py" \
        -o zork1.jericho.part
    mv zork1.jericho.part zork1.jericho
fi
sha256sum -c - <<'HASHES'
101418bedf6f493c21b7da6cc74d9e9b4889699b84dedd1211e23e3416a35acf  zork1.jericho
37084966477dff679282de42974b2077156b1bd68fad92a65d4ea94d8eb64d79  ../zork1.z3
HASHES

# V-HELLO advances the seed-1 combat draw. The third knife blow kills the thief.
LC_ALL=C awk -F'"' '
    /^zork1 = / { game=1 }
    game && $2=="walkthrough" {
        n=split(tolower($4),cmd,"/")
        for (i=1; i<=n; i++) {
            if (cmd[i]!="attack thief with nasty knife") print cmd[i]
            if (cmd[i]=="get nasty knife") print "hello"
        }
        exit
    }
' zork1.jericho >zork1.win
echo '3f86ce1fa35a9b5f4df19207735a50888f18263a331a7c1d558f6d0a23e91d6e  zork1.win' | sha256sum -c -

/usr/games/dfrotz -m -p -s 1 ../zork1.z3 <zork1.win >zork1.out
grep -F 'Inside the Barrow' zork1.out
grep -F 'Your score is 350 (total of 350 points)' zork1.out
grep -F 'rank of Master Adventurer' zork1.out
