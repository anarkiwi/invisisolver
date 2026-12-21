.[0].rules as $rules | .[1] as $result |
"digraph regression {",
"graph [bgcolor=\"#fafbfc\",pad=0.3,nodesep=0.2,ranksep=0.4,fontname=\"DejaVu Sans\",labelloc=t,label=\"Suspended   /   Learned prerequisites   /   Seed \($result.seed)\\nBlue = travel     •     Gold = goal     •     Numbers identify operators, not turns\\n\"]",
"node [shape=box,style=\"rounded,filled\",fontname=\"DejaVu Sans\",fontsize=11,color=\"#8199ac\",fontcolor=\"#133447\"]",
"edge [color=\"#567488\",arrowsize=0.65]",
($rules[] | select(.id as $id | $result.relevant | index($id)) |
    (if .id as $id | $result.roots | index($id) then "#ffe3ae"
     elif .arrival or (.cmd|test(",(go |[nesw]$)")) then "#d3e9ff"
     else "#d3f1e6" end) as $color |
    "n\(.id) [fillcolor=\"\($color)\",label=\(("#\(.id)  "+.cmd)|@json)]",
    (.id as $to | .requires[] | "n\(.) -> n\($to)")),
"}"
