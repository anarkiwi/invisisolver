use super::*;
use crate::{begin, goal, objects};
use anyhow::Result;
use serde_json::{Value, json};
use std::collections::BTreeSet;

fn fixture(ada: u16, coin: u16, hub: u16) -> Value {
    json!({
        "schema":[1,3],"version":3,
        "dictionary":[{"address":700,"text":"ada"},{"address":702,"text":"coin"}],
        "objects":[
            {"id":ada,"name":"Ada","parent":hub,"properties":[{"id":8,"data":[2,188]}],
             "fields":[{"property":9,"candidate_routine":300}]},
            {"id":coin,"name":"coin","properties":[{"id":8,"data":[2,190]}]},
            {"id":hub,"name":"Hub"}
        ],
        "exits":{"exits":[{"object":hub,"kind":"to","direction":5,"to":hub}]},
        "dispatch":{"candidates":[{"actor":[19],"action":[20],"direct":[21],"indirect":[22],
            "stages":[
                {"pc":70,"sources":[{"read":66,"phase":"indirect","property":9,"receiver":{"variable":3}}]},
                {"pc":80,"sources":[{"read":76,"phase":"direct","property":9,"receiver":{"variable":2}}]},
                {"pc":90,"sources":[{"read":86,"phase":"default"}]}
            ]}]},
        "effect_paths":{
            "roots":[
                {"stage":90,"read":86,"action":5,"receiver":null,"context":0},
                {"stage":70,"read":66,"action":null,"receiver":ada,"context":4}
            ],
            "contexts":[
                {"routine":100,"arguments":[],"sites":[{"pc":101,"operands":[100],"callees":[1]}]},
                {"routine":200,"arguments":[],"sites":[{"pc":205,"operands":[null,2],"unresolved":true,
                    "property_call":{"read":201,"property":9,"candidates":[{"receiver":ada,"context":2}]}}]},
                {"routine":300,"arguments":[2],"sites":[{"pc":307,"operands":[200],"callees":[3],"guards":[{"pc":303,"when":true}]}]},
                {"routine":400,"arguments":[],"sites":[{"pc":422,"operands":[coin,1],"guards":[{"pc":411,"when":false},{"pc":418,"when":true}]}]},
                {"routine":300,"arguments":[],"sites":[{"pc":323,"operands":[null,ada],"guards":[{"pc":315,"when":true},{"pc":319,"when":true}]}]}
            ]
        },
        "syntax":{"alternatives":[
            {"action":5,"handler":{"address":100},"arity":1,"aliases":[{"text":"inspect"}],
             "slots":[{"preposition":null,"search_flags":["ON-GROUND"]}]},
            {"action":6,"handler":{"address":500},"arity":2,"aliases":[{"text":"give"}],
             "slots":[{"preposition":null,"search_flags":["HELD"]},
                      {"preposition":7,"aliases":[{"text":"to"}],"search_flags":["ON-GROUND"]}]}
        ]},
        "routines":[
            {"id":100,"entry":101,"instructions":[
                {"pc":101,"op":"call","operands":[{"large":100}],"origins":[[{"constant":100}]],
                 "call":{"target":{"large":100},"arguments":[],"targets":[200],"callback":false}}
            ]},
            {"id":200,"entry":201,"instructions":[
                {"pc":201,"op":"get_prop","operands":[{"variable":21},{"small":9}],"store":0,
                 "origins":[[{"variable":21}],[{"constant":9}]],
                 "effects":[{"kind":"property","object":{"variable":21},"property":{"small":9},"value":null},{"kind":"result","variable":0}]},
                {"pc":205,"op":"call","operands":[{"variable":0},{"small":2}],"origins":[[{"result":201}],[{"constant":2}]],
                 "call":{"target":{"variable":0},"arguments":[{"small":2}],"targets":null,"callback":false}}
            ]},
            {"id":300,"locals":[0],"entry":303,"instructions":[
                {"pc":303,"op":"je","operands":[{"variable":1},{"small":2}],"origins":[[{"variable":1}],[{"constant":2}]]},
                {"pc":307,"op":"call","operands":[{"large":200}],"origins":[[{"constant":200}]],"guards":[{"pc":303,"when":true}],
                 "call":{"target":{"large":200},"arguments":[],"targets":[400],"callback":false}},
                {"pc":315,"op":"je","operands":[{"variable":20},{"small":6}],"origins":[[{"variable":20}],[{"constant":6}]]},
                {"pc":319,"op":"je","operands":[{"variable":22},{"small":ada}],"origins":[[{"variable":22}],[{"constant":ada}]]},
                {"pc":323,"op":"insert_obj","operands":[{"variable":21},{"small":ada}],
                 "origins":[[{"variable":21}],[{"constant":ada}]],"guards":[{"pc":315,"when":true},{"pc":319,"when":true}],
                 "effects":[{"kind":"move","object":{"variable":21},"parent":{"small":ada}}]}
            ]},
            {"id":400,"entry":407,"instructions":[
                {"pc":407,"op":"get_child","operands":[{"small":ada}],"store":2,"origins":[[{"constant":ada}]]},
                {"pc":411,"op":"jz","operands":[{"variable":2}],"origins":[[{"result":407},{"result":414}]]},
                {"pc":414,"op":"get_sibling","operands":[{"variable":2}],"store":3,"origins":[[{"result":407},{"result":414}]]},
                {"pc":418,"op":"je","operands":[{"variable":2},{"small":coin}],
                 "origins":[[{"result":407},{"result":414}],[{"constant":coin}]]},
                {"pc":422,"op":"set_attr","operands":[{"small":coin},{"small":1}],
                 "origins":[[{"constant":coin}],[{"constant":1}]],"guards":[{"pc":411,"when":false},{"pc":418,"when":true}],
                 "effects":[{"kind":"attribute","object":{"small":coin},"attribute":{"small":1},"value":true}]}
            ]},
            {"id":500,"entry":501,"instructions":[{"pc":501,"op":"rfalse","operands":[]}]}
        ]
    })
}

fn rules(ir: &Value, vm: &Vm, goal: Leaf) -> Vec<Rule> {
    scoped(ir, vm, goal, false)
}

fn scoped(ir: &Value, vm: &Vm, goal: Leaf, inventory: bool) -> Vec<Rule> {
    let code = Code {
        ir,
        dispatcher: &ir["dispatch"]["candidates"][0],
        bodies: rows(&ir["routines"])
            .iter()
            .map(|r| (r["id"].as_u64().unwrap(), rows(&r["instructions"])))
            .collect(),
    };
    let mut out = vec![];
    regress(
        &code,
        vm,
        &BTreeSet::from([goal]),
        &BTreeSet::new(),
        inventory,
        &mut out,
    );
    out
}

#[test]
#[ignore = "requires fixtures"]
fn regress_through_property_callback_and_child_loop() -> Result<()> {
    let story = std::fs::read("target/world.z3")?;
    let mut vm = goal::boot(&story, 1)?;
    begin(&mut vm, &[])?;
    let ada = objects::resolve("Ada", &vm)?;
    let coin = objects::resolve("coin", &vm)?;
    let player = objects::resolve("player", &vm)?;
    let mut ir = fixture(ada, coin, objects::resolve("Hub", &vm)?);
    let rules = |data: &Value| rules(data, &vm, Leaf::Flag(coin, 1, true));
    let result = rules(&ir);
    let member = format!("in=#{coin}:#{ada}");
    let writes = format!("set=#{coin},1");
    assert!(result.iter().any(|r| r.command == "inspect ada"
        && r.requires.contains(&member)
        && r.effects.contains(&writes)));
    assert!(result.iter().any(|r| r.command == "give coin to ada"
        && r.effects.contains(&member)
        && r.requires.contains(&format!("in=#{coin}:#{player}"))));
    let trigger = |v: &Value| {
        rules(v)
            .iter()
            .any(|r| r.command == "inspect ada" && r.effects.contains(&writes))
    };
    let mut wrong_phase = ir.clone();
    wrong_phase["effect_paths"]["contexts"][2]["sites"][0]["guards"][0]["when"] = json!(false);
    assert!(!trigger(&wrong_phase));
    for path in [
        "/effect_paths/contexts/1/sites/0/property_call/read",
        "/effect_paths/contexts/1/sites/0/property_call/property",
        "/effect_paths/contexts/1/sites/0/property_call/candidates/0/receiver",
        "/effect_paths/roots/0/read",
        "/effect_paths/roots/0/action",
        "/objects/0/fields/0/candidate_routine",
    ] {
        let mut invalid = ir.clone();
        *invalid.pointer_mut(path).unwrap() = json!(999);
        assert!(!trigger(&invalid), "{path}");
    }
    ir["routines"][1]["instructions"][1]["call"]["callback"] = json!(true);
    assert!(!trigger(&ir));
    Ok(())
}

#[test]
#[ignore = "requires fixtures"]
fn local_write_and_attribute_guard_follow_the_same_argument() -> Result<()> {
    let story = std::fs::read("target/world.z3")?;
    let mut vm = goal::boot(&story, 1)?;
    begin(&mut vm, &[])?;
    let ada = objects::resolve("Ada", &vm)?;
    let coin = objects::resolve("coin", &vm)?;
    let mut ir = fixture(ada, coin, objects::resolve("Hub", &vm)?);
    ir["routines"][0]["instructions"][0] = json!({"pc":101,"op":"call","operands":[{"large":100},{"variable":21}],"origins":[[{"constant":100}],[{"variable":21}]],"call":{"targets":[200]}});
    ir["routines"][1]["instructions"] = json!([
        {"pc":201,"op":"test_attr","operands":[{"variable":1},{"small":0}],"origins":[[{"variable":1}],[{"constant":0}]]},
        {"pc":204,"op":"call","operands":[{"large":200},{"variable":1}],"origins":[[{"constant":200}],[{"variable":1}]],"guards":[{"pc":201,"when":false}],"call":{"targets":[400]}}
    ]);
    ir["routines"][3]["instructions"] = json!([
        {"pc":407,"op":"set_attr","operands":[{"variable":1},{"small":1}],"origins":[[{"variable":1}],[{"constant":1}]]},
        {"pc":410,"op":"call","origins":[[{"constant":200}],[{"variable":1}]],"call":{"targets":[400]}}
    ]);
    ir["effect_paths"]["roots"]
        .as_array_mut()
        .unwrap()
        .truncate(1);
    ir["effect_paths"]["contexts"] = json!([
        {"routine":100,"arguments":[],"sites":[{"pc":101,"operands":[100,null],"callees":[1]}]},
        {"routine":200,"arguments":[null],"sites":[{"pc":204,"operands":[200,null],"guards":[{"pc":201,"when":false}],"callees":[2]}]},
        {"routine":400,"arguments":[null],"sites":[{"pc":407,"operands":[null,1]},{"pc":410,"operands":[200,null],"callees":[2]}]}
    ]);
    let rules = |data: &Value| rules(data, &vm, Leaf::Flag(ada, 1, true));
    let result = rules(&ir);
    assert_eq!(result.len(), 1);
    assert_eq!(result[0].command, "inspect ada");
    assert!(result[0].requires.contains(&format!("clear=#{ada},0")));
    ir["routines"][1]["instructions"][1]["origins"][1] = json!([{"constant":coin}]);
    assert!(rules(&ir).is_empty());
    Ok(())
}

#[test]
#[ignore = "requires fixtures"]
fn shared_routines_do_not_join_commands_to_unrelated_sites() -> Result<()> {
    let story = std::fs::read("target/world.z3")?;
    let mut vm = goal::boot(&story, 1)?;
    begin(&mut vm, &[])?;
    let mut ir = json!({
        "schema":[1,3],"version":3,
        "dispatch":{"candidates":[{"actor":[19],"action":[20],"direct":[21],"indirect":[22],
            "stages":[{"pc":90,"sources":[{"read":86,"phase":"preaction"}]}]}]},
        "syntax":{"alternatives":[
            {"action":1,"preaction":{"address":100},"arity":0,"aliases":[{"text":"start"}],"slots":[]},
            {"action":2,"preaction":{"address":100},"arity":0,"aliases":[{"text":"stop"}],"slots":[]}
        ]},
        "routines":[
            {"id":100,"instructions":[
                {"pc":101,"op":"call","operands":[{"large":100},{"variable":25}],
                 "origins":[[{"constant":100}],[{"variable":25}]],"call":{"targets":[200]}}]},
            {"id":200,"locals":[9],"instructions":[
                {"pc":203,"op":"store","operands":[{"small":24},{"variable":1}],
                 "effects":[{"kind":"variable","variable":{"small":24},"value":{"variable":1}}]}]}
        ],
        "effect_paths":{
            "roots":[{"stage":90,"read":86,"action":1,"context":0}],
            "callbacks":[{"routine":300,"pc":307,"context":2}],
            "contexts":[
                {"routine":100,"arguments":[],"sites":[{"pc":101,"operands":[100,null],"callees":[1]}]},
                {"routine":200,"arguments":[null],"sites":[]},
                {"routine":200,"arguments":[],"sites":[{"pc":203,"operands":[24,9]}]}
            ]
        }
    });
    let ground = |ir: &Value| rules(ir, &vm, Leaf::Global(8, goal::Compare::Eq, 9));
    assert!(ground(&ir).is_empty());
    ir["effect_paths"]["contexts"][0]["sites"][0] =
        json!({"pc":101,"operands":[100,9],"callees":[1]});
    ir["effect_paths"]["contexts"][1] =
        json!({"routine":200,"arguments":[9],"sites":[{"pc":203,"operands":[24,9]}]});
    let result = ground(&ir);
    assert_eq!(result.len(), 1);
    assert_eq!(result[0].command, "start");
    ir["effect_paths"]["contexts"][0]["sites"][0]["operands"][1] = json!(4);
    assert!(ground(&ir).is_empty());
    ir.as_object_mut().unwrap().remove("effect_paths");
    assert!(ground(&ir).is_empty());
    Ok(())
}

#[test]
#[ignore = "requires fixtures"]
fn carried_arguments_keep_their_own_slot_constraints() -> Result<()> {
    let story = std::fs::read("target/world.z3")?;
    let mut vm = goal::boot(&story, 1)?;
    begin(&mut vm, &[])?;
    let ada = objects::resolve("Ada", &vm)?;
    let player = objects::resolve("player", &vm)?;
    let mut ir = fixture(
        ada,
        objects::resolve("coin", &vm)?,
        objects::resolve("Hub", &vm)?,
    );
    let goal = Leaf::Flag(objects::resolve("coin", &vm)?, 1, true);
    let has_carried = |ir: &Value, allow| {
        scoped(ir, &vm, goal.clone(), allow).iter().any(|r| {
            r.command == "inspect ada" && r.requires.contains(&format!("in=#{ada}:#{player}"))
        })
    };
    assert!(!has_carried(&ir, true));
    ir["syntax"]["alternatives"][0]["slots"][0] = json!({"search_mask":0,"search_flags":[]});
    assert!(has_carried(&ir, true));
    assert!(!has_carried(&ir, false));
    Ok(())
}
