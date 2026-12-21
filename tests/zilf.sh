#!/bin/sh
set -eu
mkdir -p target
archive=target/zilf-0.8.zip
if [ ! -f "$archive" ]; then
    curl -fsSL https://www.ifarchive.org/if-archive/infocom/compilers/zilf/zilf-0.8.zip -o "$archive.tmp"
    mv "$archive.tmp" "$archive"
fi
echo "60b38260e868910095a6351e5c635ebf58e12dbd66de9677665664ccbd603286  $archive" | sha256sum -c -
unzip -qo "$archive" 'zilf-0.8/bin/*' 'zilf-0.8/library/*' 'zilf-0.8/sample/cloak.zil' -d target
