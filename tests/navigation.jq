def column($p):
    reduce range(0; $p.retained|length) as $i ({}; .[$p.retained[$i]|tostring]=$p.compact[$i]);

def motion($p):
    reduce $p.slots[] as $leg ({};
        reduce range(1; $leg.replay_path|length) as $j (.;
            .[$leg.turn+$j-1|tostring][$leg.actor]=$p.rooms[$leg.replay_path[$j]|tostring]));

def cell($s; $class):
    "<td class=\"\($class)\">\(($s // "—")|@html)</td>";

def row($i; $p; $win; $best; $actors; $moves; $legs; $support):
    ($i|tostring) as $k |
    "<tr><th>\($i)</th>" +
    cell($p.commands[$i-1]; if $legs[$k] then "go" elif $support[$k] then "support" else "" end) +
    ([$actors[] as $a | cell($moves[$k][$a]; if $moves[$k][$a] then "move" else "empty" end)]|join("")) +
    ([$win,$best] | map(cell(.[$k]; if $win[$k]!=$best[$k] then "changed" else "" end)) | join("")) +
    "</tr>";

.[0] as $p | column($p) as $win | column(.[1]) as $best |
motion($p) as $moves |
([$p.slots[].actor]|unique) as $actors |
(INDEX($p.slots[]; .turn)) as $legs |
(INDEX($p.slots[].support[]; .)) as $support |
"<!doctype html><meta charset=utf-8><title>Suspended · Travel and timing</title>
<style>
body{font:14px system-ui;color:#163348;margin:2rem}table{border-spacing:2px;font-size:13px;width:100%}
td,th{padding:.45rem;background:#f2f5f8}thead th{position:sticky;top:0;background:#163348;color:white}
.go{background:#c6dcff}.support{background:#ffdfaa}.move{background:#c6f1e3}.empty{color:#bfccda;background:white}
.changed{background:#f7cddd}span{padding:.2rem}
</style>
<h1>Suspended · Seed \($p.seed)</h1>
<p>Each row aligns one reconstructed input with both compressed plans. A dash marks an omitted input or no recorded travel step.</p>
<p><span class=go>Travel order</span> <span class=move>Robot location after a travel step</span>
<span class=support>Other order retained in a travel probe</span> <span class=changed>Plans differ</span></p>
<table><thead><tr><th>Turn</th><th>Reconstructed</th>\([$actors[]|"<th>\(.|@html)</th>"]|join(""))<th>Win · \($win|length)</th><th>Rank 1 · \($best|length)</th></tr></thead><tbody>",
(range(1; ($p.commands|length)+1) as $i | row($i; $p; $win; $best; $actors; $moves; $legs; $support)),
"</tbody></table>"
