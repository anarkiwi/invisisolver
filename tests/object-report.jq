def protocol:
    {cases, inputs: (.protocol.inputs | {story, model, tasks, vm, evidence})};

def frequencies:
    group_by(.) | map({key: .[0], value: length}) | from_entries;

def outcome:
    .diagnostics.repair as $r |
    if $r == null then .diagnostics.stage
    elif $r.blocked == 0 then "no matching blocked guard"
    elif $r.located == 0 then "unresolved location"
    elif $r.grounded == 0 then "no command"
    elif $r.grounded > 1 then "ambiguous command"
    else (if $r.producer.changes[0].field == 4 then "parent" else "attribute" end)
        + "/" + .diagnostics.stop
    end;

.[0] as $ref | .[1] as $trial |
.[2].native as $a | .[3].native as $b |
if ($ref|protocol) != ($trial|protocol) or $ref.protocol.inputs.objects
    or ($trial.protocol.inputs.objects != true)
    or ($ref.cases | keys) != ($a.after | keys)
    or ($trial.cases | keys) != ($b.after | keys)
    or .[4].measurements != .[5].measurements
then error("expected matching movement and object studies and deletion controls")
else
    [$b.after | to_entries[] |
        .key as $case | .value as $new | $a.after[$case] as $old |
        if $old.solved == 1 and ($new.solved != 1 or $old.commands != $new.commands
            or $old.executed != $new.executed)
        then error("changed reference win " + $case)
        elif $old.solved == 0 then $new
        else empty end
    ] |
    {cases: ($ref.cases | length), previous_misses: length,
     new_wins: (map(select(.solved == 1)) | length),
     outcomes: (map(outcome) | frequencies),
     wins_by_withheld_class: (map(select(.solved == 1) | .diagnostics.withheld) | frequencies)}
end
