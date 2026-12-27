// The Hitchhiker's Guide to the Galaxy

story("88b968cb0ab1f564fa40183e4e5fe93c41157fe7883a802ca31ae3095769acf6");
player("#31");
win("pc=19e29");
lose(|| holds("prompt=726a") && !won());

/// The Dark leads to the room in global 73, and only one sense finds the way out. After the drive has
/// had tea, the room changes every turn. Global 74 counts the turns, and the senses take four to return.
fn leave_dark(room) {
    let ways = #{
        "Vogon Hold": [121, "smell; examine shadow"], "Lair": [99, "smell; examine shadow"],
        "Living Room": [76, "touch; drink liquid"], "Inside the Sperm Whale": [213, "touch; drink liquid"],
        "Country Lane": [137, "see; examine light"], "Presidential Speedboat": [66, "see; examine light"],
        "Entry Bay Number Two": [190, "listen; aft"], "War Chamber": [86, "listen; aft"],
    };
    wait_until(|| in_room("Dark") && peek(74) > 3 && peek(73) == ways[room][0]);
    must(ways[room][1], || in_room(room));
}

fn board() {
    leave_dark("Entry Bay Number Two");
    wait_until(|| in_room("Bridge"), "aft; up");
}

/// Take a thing. While it is out of sight, only waiting passes a turn.
fn grab(object, word) {
    while !carry(object) {
        cmd("get " + word);
        if !carry(object) { cmd("wait"); }
    }
}

/// Let the drive on the Bridge take the player to a room for an errand, come back and stow what it
/// brought in the thing, which holds everything.
fn dream(room, errand) {
    cmd("turn on drive");
    leave_dark(room);
    act(errand);
    board();
    cmd("put all in thing");
}

// The Earth is gone after a fixed number of turns.
task("bulldozer", [], || {
    cmds("get up; turn on light; get gown; wear gown; look in pocket; take analgesic; get all; S");
    cmds("get mail; S; lie down in front of bulldozer; wait; wait; wait; wait; wait; wait; wait; follow Ford");
});
task("beer", ["bulldozer"], || {
    cmds("enter pub; look shelf; buy sandwich; drink beer; drink beer; drink beer; exit");
});
task("dog", ["beer"], || cmd("feed dog sandwich"));
task("hitchhike", ["dog"], || {
    cmd("get towel");
    let device = "electronic Sub-Etha signaling device";
    wait_until(|| within(device, "Country Lane") || carry(device));
    cmds("get device; push green button");
    leave_dark("Vogon Hold");
});
task("babel fish", ["hitchhike"], || {
    cmds("eat peanuts; take off gown; put gown on hook; put towel over drain");
    wait_until(|| here("#141"));
    cmds("get satchel; put satchel in front of panel; put mail on satchel");
    must("push dispenser button", || carry("babel fish"));
    cmds("get gown; wear gown; get all");
});
// The switch names a word of a poem that only the fish can translate.
task("plotter", ["babel fish"], || {
    cmd("push switch");
    wait_until(|| in_room("Captain's Quarters"));
    cmds("wait; wait; wait; wait; wait; enjoy poetry");
    wait_until(|| in_room("Vogon Hold"));
    // Globals 107 and 106 pick a line and a word of the captain's second verse.
    let words = [["fripping", "lyshus", "wimbgunts"], ["gashee", "morphousite", "thou"], ["bleem", "miserable", "venchit"]];
    cmd(`type "${words[(peek(107) - 1) / 2][peek(106) - 1]}"`);
    must("get plotter", || carry("atomic vector plotter"));
    wait_until(|| in_room("Airlock"));
    cmds("examine thumb; press green button");
    leave_dark("Entry Bay Number Two");
    cmd("read brochure");
    wait_until(|| in_room("Bridge"), "aft; up");
    wait_until(|| here("satchel"));
    cmds("drop brochure; drop guide; put all in thing");
});

solve();

// Every task on the ship starts and ends on the Bridge.
task("pincer", [], || {
    wait_until(|| carry("#12"), "take pincer");
    cmd("put pincer in thing");
});
task("cup", [], || cmds("d; port; touch pad; get cup; starboard; up; drop cup"));
task("spare drive", [], || {
    cmds("d; aft; aft; yes; yes; aft; no; look; look; drop thing");
    wait_until(|| carry("#11"), "get rasp");
    cmds("get pliers; put rasp in thing; put pliers in thing; get improbability drive");
    cmds("get thing; fore; fore; up; drop drive");
    grab("#156", "thing");
});
// The first use of the drive picks a room at random. #99 is the Lair.
task("interface", ["cup", "spare drive"], || {
    grab("atomic vector plotter", "plotter");
    cmds("get towel; drop plotter; put small plug in plotter; put bit in cup");
    wait_until(|| would("turn on drive", || peek(73) == 99));
    dream("Lair", || {
        cmds("say my name; e; examine memorial; get sharp stone; put towel on your head");
        cmds("carve my name on the memorial; remove towel; drop stone; w; sw; get interface");
    });
});
task("tea", ["interface"], || {
    cmds("get interface; d; port");
    if here("#88") { cmd("get interface"); }
    cmds("open panel; take circuit; drop circuit; insert interface in nutrimat; close panel");
    cmds("touch pad; starboard; up; put large plug in large receptacle");
    wait_until(|| peek(215) >= 7);
    cmds("turn on drive; d; port");
    wait_until(|| carry("#9"), "get tea");
    cmds("starboard; up; drop tea; remove bit; put bit in tea");
});

// Tea makes the drive go everywhere.
task("party", ["tea"], || {
    dream("Living Room", "examine arthur; drop wine; get fluff; open bag; put fluff in bag; get wine");
    cmds("open handbag; get tweezers; get jacket fluff; put all in thing");
});
task("whale", ["tea"], || {
    dream("Inside the Sperm Whale", || {
        wait_until(|| carry("flowerpot"), "get flowerpot");
        cmds("put it in thing; examine thumb; press red button; give thumb to robot; wait");
        cmds("show warranty; press green button");
    });
    // The full thing leaves no strength for the flowerpot, which waits on the Bridge.
    cmds("get flowerpot; drop flowerpot");
});
task("speedboat", ["tea"], || {
    dream("Presidential Speedboat", || {
        cmds("look under seat; unlock box with key; get glass; get wrench");
        cmds("push autopilot button; steer towards rocky spire");
        wait_until(|| peek(90) == 1);
        cmds("stand up; out; wave at crowd");
        wait_until(|| here("Trillian"));
        cmds("guards, drop rifles; Trillian, shoot rifles; enter");
    });
    cmds("d; aft; d; get fluff; get tools; up; fore; up; put all in thing");
});
task("Arthur", ["tea"], || dream("Country Lane", || {
    cmds("N; open satchel; get fluff; get towel; give towel to Arthur; idiot");
    cmds("walk around bulldozer; Prosser, lie in the mud; S; W; buy beer; buy peanuts");
    cmds("drink beer; drink beer; E; N; give fluff to Arthur");
}));
task("fleet", ["tea"], || dream("War Chamber", || {
    wait_until(|| carry("ultra-plasmic vacuum awl"), "get awl");
    wait_until(|| in_room("Maze"));
    while !here("particle") {
        cmd("N");
        if !here("particle") { cmd("E"); }
    }
    cmd("get particle");
}));
task("fruit", ["party", "whale", "speedboat", "Arthur"], || {
    cmd("get flowerpot");
    for fluff in ["seat", "satchel", "jacket", "pocket"] { cmd(`put ${fluff} fluff in flowerpot`); }
    wait_until(|| within("plant", "flowerpot"));
    cmds("port; examine plant; get fruit");
    wait_until(|| carry("fruit"), "get fruit");
    cmds("drop flowerpot; put all in thing");
});
// The door wants tea and no tea at once, which takes the particle of common sense away. The tea is gone then.
task("chisel", ["party", "whale", "speedboat", "Arthur", "fleet"], || {
    cmds("remove bit; take tea; take no tea; d; aft; open door; drink tea; port");
    wait_until(|| carry("thermo-fusion chisel"), "get chisel");
    cmds("put chisel in thing; starboard; fore; up");
});
// Marvin waits for the player with the tool in global 219.
task("hatch", ["pincer", "fruit", "chisel"], || {
    cmds("d; aft; port; Marvin, open the hatch; starboard; d; eat fruit");
    let tools = ["chipper", "rasp", "pincer", "tweezers", "pliers", "awl", "chisel", "wrench", "screwdriver", "toothbrush"];
    let tool = tools[peek(219) - 10];
    cmd(`get ${tool}`);
    cmd(`drop all but ${tool}`);
    cmds("drop thing; starboard");
    wait_until(|| peek(220) == 2);
    cmd(`give ${tool} to Marvin`);
    cmds("port; d");
});

solve();
