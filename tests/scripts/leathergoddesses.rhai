// leathergoddesses
story("0528b5117c26b59e258542bbb7cf10910d9b3b260db9dc59dcde2e9028fbf901");
win("pc=1c8f8");
lose(|| holds("prompt=8d39") && !holds("pc=1c8f8"));
watch("pc=1c8f8");

// The orange button starts the barge and, next to a dock, stops it there.
fn ride(dock) {
    cmd("press orange");
    wait_until(|| peek(138) == dock);
    cmd("press orange");
}

// The first line only leaves the warning screen.
cmds("look; tame; nw; get stool; urinate; se");
wait_until(|| in_room("Cell"));
cmds("get all; open door; s; open narrow door; s; get paper; n; u; n; light flashlight; drop stool; stand on stool; get basket");
cmds("get off stool; get stool; put all in basket; stand on circle; hiss; w; get jar");

// The monster carries the woman off if the assassin keeps his sword too long, so the raid starts when it will end in time.
let raid = || {
    cmds("stand on circle; get sword; s; mount horse; w; dismount horse; get suit; wear suit; open hatch; n");
    while !here("#11") && peek(76) < 12 { cmd("hit thorbast with sword"); }
    cmds("get his sword; throw his sword to thorbast; hit monster with sword; untie woman; follow woman");
};
// She hands over the photo.
while !would(raid, || carry("#53")) { cmds("e; w"); }
raid.call();
cmds("s; s; mount horse; e; dismount horse");
cmds("w; w; w; stand on circle; w; w; nw; show painting to mouse; get mouse; give mouse to trent; s; stand on circle; u; u; n");
cmds("stand on circle; e; e; get can; nw; offer flashlight to salesman; get odd machine; knock on door; d");
cmds("put all in cage; wait; wait");
cmds("kiss gorilla; get all; get food; eat food; bend bars; exit cage; untie me; untie trent; drop all; turn switch");
cmds("get off slab; get all; stand on circle; push knob; open box; get coin; se; stand on circle; s; open machine");
cmds("put jar in machine; close machine; turn machine on; open machine; get jar; put unangling cream on angle; put all in basket");
cmds("get angle; n; enter barge; press purple");
ride(6);
cmds("exit barge; n; get all; read message; s; enter barge");
ride(10);
cmds("exit barge; e; s; get clothes pin; n; e; look into well; se; u; stand on circle; wait; s; u; u; stand on circle; e");
cmds("put pin on nose; put lip balm on lips; drop all; close eyes; put hands on ears; kiss frog; get all; w; w; stand on circle");
cmds("u; n; stand on circle; drop coded message, sword, matchbook, stool, blender, photo, hose, machine, jar, tray, painting, paper; w; enter barge");
ride(15);
// The empty barge drifts on through the beam at the end of the canal.
cmds("exit barge; press orange; w; get rabbit; put black stain on circle; stand on circle; s; get all; n; ne; u; get sheet");
cmds("tear sheet; tie strips together; tie rope to bed; throw rope out of window; wait; wait; get headlight; go down the stairs");
cmds("e; get trellis; move sod; stand on circle; n; stand on circle; e; enter well; exit barge; s; se; give coin to penguin; se");
cmds("n; wrap baby in blanket; get baby; put baby in basket; s; s; put baby on stoop; wait; wait; open door; enter igloo");
cmds("get cotton balls");
cmds("s; n; nw; w; stand on circle; w; stand on circle; ne; e; stand on circle; n; stand on circle; give cotton balls to trent");
cmds("give headlight to trent; give angle to trent; remove pin; get hose; give hose to trent; get blender; give blender to trent");
cmds("get photo; give photo to trent; drop all; get coin; ne; yes; say \"riddle\"; w");
// The coded message gives the wife's number backwards.
cmd("" + peek(213));
cmds("w; wait; wife, kiss my kneecaps; get all; d");
// The creatures of the catacombs stay away while each noise is made in time.
cmds("nw; se; ne; clap; e; ne; ne; hop; clap; kweepa; se; d; nw; clap; ne; n; hop; s; clap; ne; kweepa; u; nw; clap");
cmds("get phone book; hop; nw; s; clap; se; kweepa; se; d; clap; hop; e; n; w; clap; e; w; kweepa; hop; clap; sw; sw; get raft");
cmds("clap; n; ne; hop; kweepa; clap; e; nw; n; u");
cmds("n; e; se; u; stand on circle");
cmds("d; s; u; u; stand on circle; n; n; n; put raft in canal; enter raft; wait; wait; wait; wait; wait; wait; grab dock; s; e");
cmds("s; buy exit; give coin to proprietor; search dust; n; open tube; get circle; drop circle; stand on circle; wait; wait");
for part in ["blender", "hose", "cotton balls", "angle", "headlight", "mouse", "photo", "phone book"] { cmd("give " + part + " to trent"); }
// A key press ends the scratch and sniff pause.
cmd("wait");
