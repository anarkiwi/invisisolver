// Starcross

story("50e595b07f563318a312b5dd05e7491e4d8bb5fe77786d0f09e909b7eaf846c3");
player("#239");
win("pc=104bd");
lose(|| holds("pc=61e3"));
watch("pc=61e3");

/// Whether the mouse can reach the laboratory before the disks are picked up again.
fn mouse_near() {
    [80, 91, 184, 183, 50, 117, 118, 32, 68].some(|hall| within("#212", "#" + hall))
        || within("#212", "Garage") && peek(63) in [80, 91, 184, 183]
}

/// The yellow halls are dark, and a grue lurks there, until the repair.
fn walk(place) {
    walk(place, if holder("red rod") == "" { [] } else { ["#117", "#184", "#91", "#183", "#50", "#185", "#52"] });
}

/// The basket has a hole for each rod.
fn store() {
    if !carry("metal basket") { return; }
    for colour in ["silver", "pink", "blue", "gold", "green", "brown", "violet", "clear"] {
        if carry(colour + " rod") { cmd(`put ${colour} rod into basket`); }
    }
}

cmds("get up; take library; e; press red button; read screen");
// Global 64 is the mass on the screen, and the map gives its position.
let position = [
    [150, 210, 17], [100, 345, 107], [100, 285, 87], [250, 45, 178],
    [150, 105, 67], [175, 165, 35], [100, 135, 101], [50, 15, 121],
][peek(64) - 1];
cmd(`computer, range is ${position[0]}`);
cmd(`computer, theta is ${position[1]}`);
cmd(`computer, phi is ${position[2]}`);
cmds("computer, confirm; lie down; fasten belt; wait; wait; wait; wait; wait; wait; wait");
cmds("wait; wait; wait; unfasten belt; get up; e; take all; w; open door; s");
cmds("close inner door; wear suit; open outer door; u; press fourth column");
cmds("press tiny column; take black rod; drop black rod; u; close outer door; remove suit; open inner door; u");

task("red rod", [], || {
    fetch("space suit", "suit");
    walk("Nesting Cage");
    cmds("throw suit at nest; take suit and rod");
});

task("yellow rod", [], || {
    walk("#105");
    cmds("open door; d; close inner door; open outer door; d; s; s; give library to spider; take yellow rod");
    cmds("n; n; u; close outer door; open inner door; u");
});

task("repair", ["red rod", "yellow rod"], || {
    walk("#43");
    cmds("open hatch; d; put yellow rod into yellow slot; put red rod into second red slot; take square; u");
});

// The debris floats beyond the reach of magnetic boots.
task("pink rod", ["repair"], || {
    fetch("space suit", "suit");
    walk("#117");
    cmds("open door; d; take basket");
    store();
    cmds("close inner door; wear suit; open outer door; open outer door; d");
    cmds("tie line to suit; tie line to hook; w; put pink rod into basket; e; untie line from hook; u");
    cmds("close outer door; remove suit; untie line; drop line; open inner door; u");
    store();
});

// The rod shows in the shrunken globe once a disk has carried the suit out of it.
task("blue rod", ["repair"], || {
    fetch("space suit", "suit");
    walk("Laboratory");
    cmds("take red disk and blue disk; put suit on globe");
    while mouse_near() { cmd("wait"); }
    cmds("put red disk under globe; drop blue disk; turn dial to 4; turn dial to 2; take all; w; drop red disk");
    store();
});

// The silver rod is in the barrel.
task("gun", [], || {
    fetch("ray gun", "gun");
    cmds("look into barrel; take silver rod");
    store();
});

task("gold rod", ["repair"], || {
    walk("Computer Room");
    cmds("open panel; put square into slot; close panel; turn on computer; take gold rod");
    store();
});

// The chief takes the space suit for the brown rod and leads through the warren. Only the disks lead
// out again: the mice carry the red one from the halls to their garage, where the green rod lies in the trash.
task("warren", ["pink rod", "blue rod"], || {
    fetch("space suit", "suit");
    wait_until(|| within("red disk", "Garage"));
    walk("Village Center");
    wait_until(|| here("#18") || here("#169"));
    cmds("give suit to chief; point at brown rod");
    store();
    wait_until(|| in_room("Center of the Warren"), "follow chief");
    cmds("d; close inner door; open outer door; d; w; w; take visor; n; move skeleton; take violet rod");
    store();
    cmds("drop blue disk; stand on blue disk");
    wait_until(|| within("green rod", "trash bin"), "search trash");
    cmds("take green rod; n");
    store();
});

task("clear rod", ["warren"], || {
    walk("Observatory");
    cmds("look in projector through visor; take clear rod");
    store();
});

task("drive", ["gun"], || {
    // Nobody climbs with the suit.
    walk("Base of Tree");
    if carry("space suit") { cmd("drop suit"); }
    walk("Top of Tree");
    cmds("jump; put silver rod into slot; enter");
    cmds("take white rod; put white rod into white slot; leave");
});

// There is no weight along the axis, and the recoil of the gun drives the player.
task("control", ["drive", "gold rod", "clear rod"], || {
    walk("Top of Tree");
    cmds("jump; u; jump");
    wait_until(|| in_room("On Control Bubble"), "fire gun at drive bubble");
    cmds("d; put gold rod into slot; enter; put clear rod into slot");
    cmds("put brown rod into brown slot; put green rod into green slot");
    cmds("put blue rod into blue slot; put violet rod into violet slot");
    cmds("put pink rod into pink slot; touch large square; touch brown spot; touch brown spot");
    cmds("touch brown spot; touch brown spot; touch violet spot; touch violet spot");
    cmds("touch violet spot; touch green spot; touch blue spot");
});

solve();
