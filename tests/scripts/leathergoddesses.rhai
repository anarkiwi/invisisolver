// Leather Goddesses of Phobos
//
// Every task starts and ends at the End of Hallway on Phobos, where the player keeps what other tasks
// need. Trent carries the eight parts of the machine. Black circles lead from there to all places.

story("0528b5117c26b59e258542bbb7cf10910d9b3b260db9dc59dcde2e9028fbf901");
player("#200");
win("pc=1c8f8");
lose(|| holds("prompt=8d39") && !won());

fn circle() { cmd("stand on circle"); }

fn to_venus() { cmds("u; n"); circle(); }
fn to_desert() { cmds("u; u"); circle(); }
fn to_palace() { cmd("n"); circle(); }

fn from_desert() { cmd("w"); circle(); cmd("u"); }
fn from_docks() { cmds("s; s; s"); from_desert(); }
fn from_venus() { walk("Rocky Clifftop"); circle(); from_docks(); }
// The way back from the palace ends in a cramped space above the cell.
fn from_palace() {
    cmds("e; se; u");
    circle();
    wait_until(|| in_room("Cell"), "d");
    cmd("s");
}
fn from_cleveland() { cmds("ne; e; move sod"); circle(); }

/// Take things along from the hallway, do an errand and leave there what is left of them.
fn trip(things, step) {
    for thing in things { cmd("get " + thing); }
    act(step);
    must("drop all", || in_room("End of Hallway"));
}

// The orange button starts the barge and, next to a dock, stops it there. It cannot go back.
fn ride(dock) {
    cmd("press orange");
    wait_until(|| peek(138) == dock);
    cmd("press orange");
}

// The first line only leaves the warning screen.
task("trent", [], || {
    cmds("look; tame; nw; get stool; urinate; se");
    wait_until(|| in_room("Cell"));
    cmds("get all; open door; s; open narrow door; s; get paper; n; light flashlight; drop all");
});
task("basket", ["trent"], || trip(["stool", "flashlight"], || {
    cmds("u; n; drop stool; stand on stool; get basket; get off stool; s; d");
}));
task("jar", ["trent"], || trip([], || {
    to_venus();
    cmds("hiss; w; get jar; e");
    from_venus();
}));
// The young woman hands over the photo. The monster carries her off if the assassin keeps his sword
// too long, so the raid starts when it will end in time. The circle on
// the ship drops them over a random place on Mars that they know.
task("photo", ["trent"], || trip([], || {
    to_venus();
    cmds("hiss; w");
    let raid = || {
        circle();
        cmds("get sword; s; mount horse; w; dismount horse; get suit; wear suit; open hatch; n");
        while !here("#11") && peek(76) < 12 { cmd("hit thorbast with sword"); }
        cmds("get his sword; throw his sword to thorbast; hit monster with sword; untie woman; follow woman");
    };
    when_lucky(raid, || carry("#53"), "e; w");
    cmds("s; s; mount horse; e; dismount horse; w; w; w; give photo to trent");
    circle();
    if in_room("My Kinda Dock!") {
        cmd("e");
        from_palace();
    } else if in_room("Oasis") {
        circle();
        from_cleveland();
    } else {
        cmd("w");
        from_desert();
    }
}));
task("mouse", ["trent"], || trip(["painting"], || {
    to_desert();
    cmds("w; nw; show painting to mouse; get mouse; give mouse to trent; s");
    circle();
    cmd("u");
}));
task("stain", ["trent"], || trip([], || {
    to_venus();
    cmds("hiss; e; e; get can");
    from_venus();
}));
task("coin", ["trent"], || trip([], || {
    to_venus();
    cmds("hiss");
    walk("Vizicomm Booth");
    cmds("push knob; open box; get coin");
    from_venus();
}));
// The salesman wants the flashlight, without which nobody finds the basket in the closet.
task("odd machine", ["basket"], || trip(["flashlight", "tray"], || {
    to_venus();
    cmds("hiss; e; e; nw; offer flashlight to salesman; get odd machine; knock on door; d");
    cmds("put all in cage; wait; wait; kiss gorilla; get all; get food; eat food; bend bars; exit cage");
    cmds("untie me; untie trent; drop all; turn switch; get off slab; get all; give hose to trent");
    circle();
    from_venus();
}));
task("angle", ["jar", "odd machine"], || trip(["jar", "machine"], || {
    to_desert();
    cmds("n; n; open machine; put jar in machine; close machine; turn machine on; open machine; get jar");
    cmds("put unangling cream on angle; get angle; give angle to trent; s; s");
    from_desert();
}));
task("lip balm", ["trent"], || trip([], || {
    to_desert();
    cmds("n; n; n; enter barge; press purple");
    ride(6);
    cmds("exit barge; n; get all; read message; s; enter barge");
    ride(10);
    cmds("exit barge; e");
    from_palace();
}));
// The way back from the palace brings down the ceiling of the cell and the circle that leads there.
task("clothes pin", ["lip balm"], || trip([], || {
    to_palace();
    cmds("s; get clothes pin; n");
    from_palace();
}));
task("frog", ["clothes pin"], || trip(["pin", "balm"], || {
    to_desert();
    cmds("e; put pin on nose; put lip balm on lips; close eyes; put hands on ears; kiss frog");
    cmds("get blender; give blender to trent; remove pin; w");
    from_desert();
}));
// The empty barge drifts on through the beam at the end of the canal.
task("headlight", ["stain", "lip balm"], || trip(["can"], || {
    to_palace();
    cmds("w; enter barge");
    ride(15);
    cmds("exit barge; press orange; w; put black stain on circle");
    circle();
    cmds("ne; u; get sheet; tear sheet; tie strips together; tie rope to bed; throw rope out of window");
    wait_until(|| here("headlight"));
    cmds("get headlight; go down the stairs; give headlight to trent; w");
    from_cleveland();
}));
task("cotton balls", ["headlight", "coin", "basket"], || trip(["coin", "blanket", "basket"], || {
    to_palace();
    cmds("e; enter well; exit barge; s; se; give coin to penguin; se; n; wrap baby in blanket; get baby");
    cmds("put baby in basket; s; s; put basket on stoop; wait; wait; open door; enter igloo");
    cmds("get cotton balls; s; n; nw; w");
    circle();
    cmd("w");
    circle();
    from_cleveland();
    cmd("give cotton balls to trent");
}));
// The coded message gives the wife's number backwards.
task("phone book", ["lip balm"], || trip(["coded message"], || {
    must("read message", || carry("coded message"));
    to_palace();
    cmds("ne; yes; say \"riddle\"; w");
    cmd("" + peek(213));
    cmds("w; wait; wife, kiss my kneecaps; get all; d");
    // The creatures of the catacombs stay away while each noise is made in time.
    cmds("nw; se; ne; clap; e; ne; ne; hop; clap; kweepa; se; d; nw; clap; ne; n; hop; s; clap; ne; kweepa; u; nw; clap");
    cmds("get phone book; hop; nw; s; clap; se; kweepa; se; d; clap; hop; e; n; w; clap; e; w; kweepa; hop; clap; sw; sw; get raft");
    cmds("clap; n; ne; hop; kweepa; clap; e; nw; n; u; n; give phone book to trent");
    from_palace();
}));
// The shop takes the change that the penguins give.
task("goddesses", ["photo", "mouse", "angle", "frog", "cotton balls", "phone book"], || {
    cmds("get raft; get coin");
    to_desert();
    cmds("n; n; n; put raft in canal; enter raft; wait; wait; wait; wait; wait; wait; grab dock; s; e");
    cmds("s; buy exit; give coin to proprietor; search dust; n; open tube; get circle; drop circle");
    circle();
    cmds("wait; wait");
    for part in ["blender", "hose", "cotton balls", "angle", "headlight", "mouse", "photo", "phone book"] { cmd("give " + part + " to trent"); }
    // A key press ends the scratch and sniff pause.
    cmd("wait");
});

solve();
