// Seastalker

story("502e5c8e4cb82726ab61683f4d92afbb31f90fcb98b9b3dc3dbd4f97841c5582");
win("pc=ad5a");
lose(|| holds("prompt=1a447") && !won());
let question = "prompt=16bc4";

/// Give each reply that the story still asks for.
fn reply(prompt, replies) {
    for text in replies { if holds(prompt) { cmd(text); } }
}

fn meet_doc() {
    while !here("#101") {
        walk("reception area");
        if !here("#101") { cmd("wait 1 turn"); }
    }
}

cmds("alex; smith; yes; turn on videophone; adjust videophone; get microphone");
cmds("turn on microphone; ask bly about problem; ask bly about monster; z; no");
cmds("drop microphone; n; turn on computestor; ask computestor about videophone; e");
cmds("open door; e; examine electric panel; close circuit breaker; e");
cmds("ask kemp about circuit breaker; w; w; s; s; w; take capsule; n; s; push test button");
cmds("read sign; ask tip for tool; open access panel; enter access panel");
cmds("fix voltage regulator; exit; close access panel; close hatch");
cmds("insert capsule into reactor; close reactor; turn reactor on; fill tank; open gate");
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
cmd("turn on autopilot");
if !flag("voltage regulator", 13) { cmd("set throttle to fast"); }
wait_until(|| !flag("#215", 19), "wait 1 turn", question);
cmd("dock");
wait_until(|| flag("entry hatch", 18), "open hatch");
cmds("ask tip for magazine; exit scimitar; n; n; n; open air supply system with tool");
cmds("get relay; screw relay into space");
answer_yes(question);
cmds("se; s; get bazooka; n; e");
wait_until(|| within("#105", "Aquadome office"), "wait 1 turn", question);
cmds("ask bly about evidence; open box with tool; look in box; w; get wrench");
cmds("open office door; w");
meet_doc();
cmd("give magazine to doc");
wait_until(|| within("dart gun", "#101") && here("#101"), "wait 1 turn");
wait_until(|| within("Emergency Survival Unit", "#254"), "wait 1 turn");
off("answer");
cmds("put dart gun on claw; s; put bazooka on claw; yes");
reply(question, ["no"]);
cmd("ask tip about fine grid");
reply(question, ["yes", "yes", "no"]);
cmds("s; d; take syringe; exit");
meet_doc();
cmd("ask doc to analyze syringe");
wait_until(|| within("hypodermic syringe", "#101") && here("#101"), "wait 1 turn");
cmd("arrest bill");
walk("Aquadome office");
cmds("turn off electricity; turn on electricity");
walk("docking tank entrance");
cmds("s; d; fill tank");
wait_until(|| flag("docking tank gate", 18), "open gate");
cmds("turn on engine; s; set throttle to medium; se");
answer_yes(question);
wait_until(|| peek(171) != 0, "wait 1 turn");
cmds("e; e; close throttle");
wait_until(|| peek(173) == 1, "wait 1 turn");
cmd("aim bazooka at sea cat");
off("answer");
cmd("shoot sea cat with bazooka");
wait_until(|| won(), "yes");
