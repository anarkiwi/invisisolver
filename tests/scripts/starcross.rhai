// Starcross

story("50e595b07f563318a312b5dd05e7491e4d8bb5fe77786d0f09e909b7eaf846c3");
win("pc=104bd");
lose(|| holds("pc=61e3"));
watch("pc=61e3");

/// Whether the mouse can reach the laboratory before the disks are picked up again.
fn mouse_near() {
    [80, 91, 184, 183, 50, 117, 118, 32, 68].some(|hall| within("#212", "#" + hall))
        || within("#212", "Garage") && peek(63) in [80, 91, 184, 183]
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
cmds("press tiny column; take black rod; u; close outer door; remove suit; open inner door");
cmds("u; n; w; n; e; throw suit at nest; take suit and rod; w; s; w; s; open door; d");
cmds("close inner door; open outer door; d; s; s; give library to spider; take yellow rod; n");
cmds("n; u; close outer door; open inner door; u; u; s; open hatch; d");
cmds("put yellow rod into yellow slot; put red rod into second red slot; take square; u; n");
cmds("d; w; open door; d; take basket; put black rod into basket; close inner door");
cmds("wear suit; open outer door; open outer door; d; tie line to suit; tie line to hook; w");
cmds("put pink rod into basket; e; untie line from hook; u; close outer door; remove suit");
cmds("open inner door; u; s; s; e; take red disk and blue disk; put suit on globe");
while mouse_near() { cmd("wait"); }
cmds("put red disk under globe; drop blue disk; turn dial to 4; turn dial to 2; take all");
cmds("put blue rod into basket; w; drop red disk; n; e; n; w; take gun; e; n; n; w; n; w; s");
cmds("open panel; put square into slot; close panel; turn on computer");
cmds("put gold rod into basket; n; w; w; s; s; e; e");
wait_until(|| here("#18") || here("#169"));
cmds("give suit to chief; point at brown rod");
wait_until(|| in_room("Center of the Warren"), "follow chief");
cmds("d; close inner door; open outer door; d; w; w; take visor; n; move skeleton");
cmds("put brown rod in basket; put violet rod into basket");
wait_until(|| within("red disk", "Garage"));
cmds("drop blue disk; stand on blue disk");
wait_until(|| within("green rod", "trash bin"), "search trash");
cmds("put green rod into basket; n; w; n; n; n; n; w; look in projector through visor");
cmd("take clear rod");
walk("Top of Tree");
cmds("jump; look into barrel; take silver rod; put silver rod into slot; enter");
cmds("take white rod; put white rod into white slot; leave; u; jump");
wait_until(|| in_room("On Control Bubble"), "fire gun at drive bubble");
cmds("d; put gold rod into slot; enter; put clear rod into slot");
cmds("put brown rod into brown slot; put green rod into green slot");
cmds("put blue rod into blue slot; put violet rod into violet slot");
cmds("put pink rod into pink slot; touch large square; touch brown spot; touch brown spot");
cmds("touch brown spot; touch brown spot; touch violet spot; touch violet spot");
cmds("touch violet spot; touch green spot; touch blue spot");
