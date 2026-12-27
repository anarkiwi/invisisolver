// Seastalker
//
// The voyage in the middle parts the laboratory from the Aquadome. Neither can be reached from the
// other.

story("502e5c8e4cb82726ab61683f4d92afbb31f90fcb98b9b3dc3dbd4f97841c5582");
player("#194");
win("pc=ad5a");
win("global:1=100");
lose(|| holds("prompt=1a447") && !won());
let question = "prompt=16bc4";

/// Have a weapon mounted, and do not say yet that the submarine is ready to take off.
fn mount(weapon, prompt) {
    off("answer");
    cmd(`put ${weapon} on claw`);
    if carry(weapon) { cmd("yes"); }
    if holds(prompt) { cmd("no"); }
    answer_yes(prompt);
}

/// Go after Doc Horvak, who hurries about, until he has something with him.
fn doc_with(thing) {
    wait_until(|| here("#101") && (thing == "" || within(thing, "#101")), || {
        if !here("#101") { try { walk("#101"); return; } catch { } }
        cmd("wait 1 turn");
    });
}

/// Get into the submarine in the test tank and do something there.
fn aboard(commands) {
    walk("north walkway");
    cmds(`s; ${commands}; exit`);
}

task("name", [], || cmds("alex; smith; yes"));

task("videophone", ["name"], || {
    walk("lab center");
    cmds("turn on videophone; adjust videophone; get microphone; turn on microphone");
    cmds("ask bly about problem; ask bly about monster; z; no; drop microphone");
});

// The videophone fails during the call.
task("circuit breaker", ["videophone"], || {
    walk("corridor");
    cmd("close circuit breaker");
});

task("capsule", ["name"], || {
    walk("west walkway");
    cmd("take capsule");
    aboard("insert capsule into reactor; close reactor");
});

// The engine overheats at full speed without the regulator. The narrow space can gash an arm.
task("voltage regulator", ["name"], || {
    let board = || { walk("north walkway"); cmd("s"); };
    board.call();
    cmds("ask tip for tool; open access panel");
    when_lucky("enter access panel; fix voltage regulator; exit", || !flag("voltage regulator", 13),
        || { cmd("exit"); walk("lab center"); cmd("examine diagram"); }, board);
    cmds("close access panel; exit");
});

task("voyage", ["circuit breaker", "capsule", "voltage regulator"], || {
    walk("north walkway");
    cmds("s; close hatch; turn reactor on; fill tank; open gate");
    cmds("start engines; open throttle; push joystick east; d");
    wait_until(|| peek(226) >= 12, "e");
    wait_until(|| peek(226) >= 20, "ne");
    wait_until(|| peek(225) >= 21, "n");
    wait_until(|| peek(226) >= 24, "ne");
    cmd("set depth to 15 meters");
    wait_until(|| peek(226) >= 28, "ne");
    wait_until(|| peek(226) <= 26, "nw");
    wait_until(|| peek(225) >= 38, "n");
    wait_until(|| peek(219) != 10877, "e");
    cmds("turn on autopilot; set throttle to fast");
    wait_until(|| !flag("#215", 19), "wait 1 turn", question);
    cmd("dock");
    wait_until(|| flag("entry hatch", 18), "open hatch");
    cmds("ask tip for magazine; exit scimitar");
});

// The air has to be saved first. From then on somebody always has a question. Commander Bly takes
// the player to her office wherever he is, and closes the door.
task("air", ["voyage"], || {
    walk("dome center");
    cmds("open air supply system with tool; get relay; screw relay into space");
    answer_yes(question);
    on("black box", || in_room("Aquadome office") && here("#105"), || {
        off("black box");
        cmds("ask bly about evidence; w; get wrench; open office door; w");
    });
});

// Doc Horvak brews a tranquilizer from what the magazine tells.
task("dart gun", ["air"], || {
    doc_with("");
    cmd("give magazine to doc");
    doc_with("dart gun");
    wait_until(|| !within("dart gun", "#101"), || mount("dart gun", question));
});

task("bazooka", ["voyage"], || {
    fetch("bazooka");
    walk("docking tank entrance");
    mount("bazooka", question);
});

// Mick Antrim offers the unit while the submarine is not ready for the hunt.
task("survival unit", ["air"], || {
    wait_until(|| within("Emergency Survival Unit", "#254"), "wait 1 turn");
});

task("fine grid", ["survival unit"], || {
    walk("docking tank entrance");
    cmd("ask tip about fine grid");
    wait_until(|| here("Tip"), "wait 1 turn");
});

// Somebody has put a syringe into the unit.
task("syringe", ["survival unit"], || {
    walk("docking tank");
    cmds("d; take syringe; open hatch; exit");
    doc_with("");
    cmd("ask doc to analyze syringe");
    doc_with("hypodermic syringe");
});

task("traitor", ["syringe"], || {
    walk("reception area");
    cmds("arrest bill");
    at("Aquadome office", ["turn off electricity", "turn on electricity"]);
});

task("sea cat", ["traitor", "dart gun", "bazooka", "fine grid"], || {
    walk("docking tank entrance");
    cmds("s; d; fill tank");
    wait_until(|| flag("docking tank gate", 18), "open gate");
    cmds("turn on engine; s; set throttle to medium; se");
    wait_until(|| peek(171) != 0, "wait 1 turn");
    cmds("e; e; close throttle");
    wait_until(|| peek(173) == 1, "wait 1 turn");
    cmd("aim bazooka at sea cat");
    off("answer");
    cmd("shoot sea cat with bazooka");
    wait_until(|| won(), "yes");
});

solve();
