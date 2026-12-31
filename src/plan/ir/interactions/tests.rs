use super::*;

#[test]
#[ignore = "requires fixtures"]
fn receiver_action_and_live_parent_filter_binary_moves() -> Result<()> {
    let story = std::fs::read("target/world.z3")?;
    let mut vm = goal::boot(&story, 1)?;
    begin(&mut vm, &[])?;
    let ada = objects::resolve("Ada", &vm)?;
    let hall = objects::resolve("Hall", &vm)?;
    let hub = objects::resolve("Hub", &vm)?;
    let ir = json!({
        "schema":[1,5], "version":3, "story":{"sha256":vm.game.program.story().sha256()},
        "dispatch":{"perform":1,"candidates":[{"routine":1,"stages":[{"pc":2,"sources":[{"phase":"direct","read":3}]}]}]},
        "objects":[],"dictionary":[],
        "syntax":{"alternatives":[
            {"action":8,"arity":2,"slots":[{},{}]},
            {"action":9,"arity":2,"slots":[{},{}]}
        ]},
        "outcomes":{"alternatives":[{"syntax":0,"action":8},{"syntax":1,"action":9}],"receiver_roots":[0]},
        "effect_paths":{"roots":[{"stage":2,"read":3,"receiver":ada,"context":0}],
            "contexts":[{"routine":4,"sites":[{"pc":8,"guards":[{"pc":5,"when":true},{"pc":6,"when":true},{"pc":7,"when":true}]}]}]},
        "dependencies":{"bindings":{"88":["direct"],"89":["indirect"],"90":["action"]},
            "regions":[{"kind":"link","link":"parent","writers":[{"pc":8,"routine":4}]}],
            "contexts":[0],"summaries":[{"unknown":false,"may_write":[0]}]},
        "routines":[{"id":4,"instructions":[
            {"pc":5,"op":"je","operands":[{"variable":90},{"small":9}]},
            {"pc":6,"op":"jin","operands":[{"variable":88},{"small":hub}]},
            {"pc":7,"op":"jz","operands":[{"variable":18}]},
            {"pc":8,"op":"insert_obj","operands":[{"variable":88},{"variable":89}]}
        ]}]
    });
    let catalog = Catalog::compile(&ir, &vm)?;
    assert_eq!(catalog.patterns.len(), 1);
    let p = catalog.patterns.first().unwrap();
    let binding = Binding {
        actor: 0,
        room: hub,
        action: 9,
        direct: ada,
        indirect: hall,
    };
    assert_eq!(p.syntax, 1);
    assert_eq!(p.change.bind(binding), Some(Leaf::Parent(ada, hall)));
    assert!(!p.compatible(&ir["syntax"]["alternatives"][1], Some(hall)));
    let ready = |vm: &Vm| p.conditions.iter().all(|c| c.holds(vm.memory(), binding));
    assert!(ready(&vm));
    vm.line("ada, east")?;
    vm.run(&BTreeSet::new())?;
    assert!(!ready(&vm));
    Ok(())
}
