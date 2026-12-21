def color:
    if .turn != .assigned then "#bceadd"
    elif .effects == [] then "#ffe3ae"
    else "#e0ebfa" end;
"digraph order {",
"graph [bgcolor=\"#f9fafc\", pad=0.3, nodesep=0.24, ranksep=0.4, fontname=\"DejaVu Sans\", labelloc=t, label=\"Suspended   /   Seed \(.seed)   /   Action dependencies\\nOriginal turn → planned turn     •     Green = moved     •     Amber = unchanged with no measured object effect\\n\"]",
"node [shape=box, style=\"rounded,filled\", fontname=\"DejaVu Sans\", fontsize=11, color=\"#8199ac\", fontcolor=\"#133447\"]",
"edge [color=\"#567488\", arrowsize=0.65]",
(.actions[] | "n\(.turn) [fillcolor=\"\(color)\", label=\(("\(.turn) → \(.assigned)   " + .command)|@json)]"),
(.actions[] | .turn as $to | .requires[] | "n\(.) -> n\($to)"),
"}"
