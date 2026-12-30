use super::*;
use serde_json::json;
use std::fs;

#[test]
fn exit_uses_dispatch_property_argument_origin_and_action() {
    let mut ir = json!({
        "objects":[{"id":3,"name":"gate","fields":[{"property":4,"candidate_routine":17}],
            "properties":[{"data":[0,1,0,2]},{"data":[0,3]}]},{"id":7,"name":"Tower"}],
        "dictionary":[{"address":1,"text":"barrier"},{"address":2,"text":"gate"}],
        "exits":{"directions":[{"number":5,"words":["up"]}],"exits":[
            {"object":6,"direction":5,"kind":"attribute","to":7,"attribute":{"object":3,"number":8,"set":true}},
            {"object":7,"direction":5,"kind":"to","to":9}]},
        "syntax":{"alternatives":[
            {"arity":1,"action":2,"relocated_action":1,"slots":[{"preposition":null}],"aliases":[{"text":"lift"}]},
            {"arity":1,"action":1,"slots":[{"preposition":null}],"aliases":[{"text":"lower"}]}]},
        "handler":[{"pc":11,"op":"je","operands":[{"variable":50},{"small":1},{"small":2}]},
            {"guards":[{"pc":11,"when":true}],"call":{"targets":[30],"arguments":[{"large":3}]}}],
        "helper":[{"pc":31,"op":"je","operands":[{"variable":50},{"small":2}]},
            {"guards":[{"pc":31,"when":true}],"origins":[[{"variable":1}]],
             "effects":[{"kind":"attribute","object":{"variable":1},"attribute":{"small":8},"value":true}]}]
    });
    let dispatcher = json!({"direct":[42],"action":[50],"stages":[{"sources":[{"phase":"direct","property":4}]}]});
    let ground = |data: &Value| {
        let code = Code {
            ir: data,
            dispatcher: &dispatcher,
            bodies: HashMap::from([(17, rows(&data["handler"])), (30, rows(&data["helper"]))]),
        };
        let mut rules = vec![];
        code.exits(&mut rules);
        rules
    };
    let rules = ground(&ir);
    assert_eq!(rules.len(), 3);
    assert_eq!(rules[0].requires, ["global:0=6", "set=#3,8"]);
    assert_eq!(rules[0].effects, ["global:0=7", "room=Tower"]);
    assert_eq!(rules[2].command, "lift gate");
    assert_eq!(rules[2].effects, ["set=#3,8"]);
    ir["helper"][1]["origins"][0] = json!([{"result":32}]);
    assert_eq!(ground(&ir).len(), 2);
}

#[test]
#[ignore = "requires fixtures"]
fn inventory_uses_parent_test_and_replays() -> Result<()> {
    let story = fs::read("target/zork1.z3")?;
    let mut vm = goal::boot(&story, 1)?;
    begin(&mut vm, &[])?;
    let find = |name| objects::resolve(name, &vm);
    let item = find("leaflet")?;
    let holder = find("small mailbox")?;
    let player = find("cretin")?;
    let actor = (16..=255u8)
        .find(|v| goal::global(vm.memory(), v - 16) as u16 == player)
        .unwrap();
    let mut ir = json!({
        "schema":[1,2],"version":3,"story":{"sha256":vm.game.program.story().sha256()},
        "dispatch":{"perform":5,"candidates":[{"routine":5,"direct":[25],"actor":[actor]}]},
        "objects":[{"id":item,"properties":[{"data":[0,1]}]},{"id":holder,"properties":[{"data":[0,2]}]}],
        "dictionary":[{"address":1,"text":"leaflet"},{"address":2,"text":"mailbox"}],
        "syntax":{"alternatives":[
            {"arity":1,"slots":[{"preposition":null}],"aliases":[{"text":"get"}],"handler":{"address":6}},
            {"arity":1,"slots":[{"preposition":null}],"aliases":[{"text":"open"}],"handler":{"address":7}}]},
        "routines":[{"id":6,"instructions":[{"call":{"targets":[8]}}]},
            {"id":7,"instructions":[{"effects":[{"kind":"attribute","object":{"variable":25},"attribute":{"small":11},"value":true}]}]},
            {"id":8,"instructions":[
            {"pc":11,"op":"get_parent","operands":[{"variable":25}]},
            {"pc":12,"op":"test_attr","operands":[{},{"small":18}],"origins":[[{"result":11}]]},
            {"pc":13,"op":"test_attr","operands":[{},{"small":11}],"origins":[[{"result":11}]],
             "guards":[{"pc":12,"when":true}],"branch":{"to":"rfalse","when":false}},
            {"effects":[{"kind":"move","object":{"variable":25},"parent":{"variable":actor}}]}]}]
    });
    let solve =
        |ir: &Value| super::super::solve(&story, &ir.to_string(), "in=leaflet:cretin", 2, 1, 2);
    assert_eq!(solve(&ir)?, ["open mailbox", "get leaflet"]);
    ir["routines"][2]["instructions"][2]["branch"]["when"] = json!(true);
    assert!(solve(&ir).is_err());
    ir["story"]["sha256"] = json!("wrong");
    assert!(
        solve(&ir)
            .unwrap_err()
            .to_string()
            .contains("another story")
    );
    ir["schema"] = json!([2, 0]);
    assert!(solve(&ir).unwrap_err().to_string().contains("schema"));
    Ok(())
}
