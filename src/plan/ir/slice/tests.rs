use super::*;
use crate::{begin, goal, objects};
use anyhow::Result;
use serde_json::{Value, json};
use std::collections::BTreeSet;

fn fixture(ada: u16, coin: u16, hub: u16) -> Value {
    json!({
        "version":3,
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
                {"pc":70,"sources":[{"phase":"indirect","property":9,"receiver":{"variable":3}}]},
                {"pc":80,"sources":[{"phase":"direct","property":9,"receiver":{"variable":2}}]}
            ]}]},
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
            {"id":300,"entry":303,"instructions":[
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
    let rules = |data: &Value| {
        let code = Code {
            ir: data,
            dispatcher: &data["dispatch"]["candidates"][0],
            bodies: data["routines"]
                .as_array()
                .unwrap()
                .iter()
                .map(|r| {
                    (
                        r["id"].as_u64().unwrap(),
                        r["instructions"].as_array().unwrap().as_slice(),
                    )
                })
                .collect(),
        };
        let mut out = vec![];
        regress(
            &code,
            &vm,
            &BTreeSet::from([Leaf::Flag(coin, 1, true)]),
            &mut out,
        );
        out
    };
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
    ir["routines"][2]["instructions"][1]["guards"][0]["when"] = json!(false);
    assert!(!trigger(&ir));
    ir["routines"][2]["instructions"][1]["guards"][0]["when"] = json!(true);
    ir["routines"][1]["instructions"][1]["origins"][0] = json!([{"result":201},{"variable":23}]);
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
    let rules = |ir: &Value| {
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
            &vm,
            &BTreeSet::from([Leaf::Flag(ada, 1, true)]),
            &mut out,
        );
        out
    };
    let result = rules(&ir);
    assert_eq!(result.len(), 1);
    assert_eq!(result[0].command, "inspect ada");
    assert!(result[0].requires.contains(&format!("clear=#{ada},0")));
    ir["routines"][1]["instructions"][1]["origins"][1] = json!([{"constant":coin}]);
    assert!(rules(&ir).is_empty());
    Ok(())
}
