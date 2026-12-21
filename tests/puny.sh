#!/bin/sh
set -eu
rev=7882f8efa98e3a6f7309a2dec1567257b5cff639
archive=target/puny-$rev.tar.gz
mkdir -p target/puny
if [ ! -f "$archive" ]; then
    curl -fSL "https://codeload.github.com/johanberntsson/PunyInform/tar.gz/$rev" -o "$archive.tmp"
    mv "$archive.tmp" "$archive"
fi
echo "abbc2ebaefe404f830528663ed3ed31e2938d2b14ef40e1a4e53b7dc483c7702  $archive" | sha256sum -c -
tar xzf "$archive" --strip-components=1 -C target/puny "PunyInform-$rev/lib" "PunyInform-$rev/LICENSE" "PunyInform-$rev/cloak.inf"
