// Cutthroats
//
// The day runs by the clock: people keep appointments whether the player comes or not.

story("7b163a675a494a6373fc98742d02c11dc11d6e4178c3caeaadf6f250c90c5e1a");
player("#184");
win("pc=110c6");
lose(|| holds("prompt=9638") && !won());

/// Global 184 is 1 when the wreck holds the coins, and 2 when it holds the stamps.
fn coin() { peek(184) == 1 }

/// Globals 102 and 103 hold the place of the wreck once Johnny knows it, and the ship sails for it.
fn sailing() { peek(102) != 0 && peek(103) != 0 }

// Global 7 is the thirst, which breaks off whatever is tried from 4 up.
upkeep("meal", || peek(7) >= 3, || {
    walk("The Shanty");
    cmds("sit; order food; order drink; eat food; drink drink; get out of chair");
});

on("shark", || here("shark"), || cmd("open shark repellent"));

cmds("wind watch; get out of bed; open dresser; get passbook and room key; open door; n");
cmds("close door; lock door");

task("plan", [], || {
    walk("The Shanty");
    cmds("sit; order food; order drink; eat food; drink drink");
    wait_until(|| peek(17) >= 4);
    cmds("yes; get out of chair");
});

// Global 75 is set while the bank is open.
task("savings", ["plan"], || {
    walk("#154");
    wait_until(|| peek(75) != 0);
    cmds("n; withdraw $603; s; drop passbook");
});

task("lighthouse", ["plan"], || {
    walk("#169");
    wait_until(|| peek(15) >= 4);
});

task("lookout", ["lighthouse", "savings"], || {
    walk("Point Lookout");
    wait_until(|| peek(14) >= 1);
    cmds("yes; show $500");
    cmd(if coin() { "yes" } else { "no" });
});

// At the lighthouse the partners show a piece of the treasure, which tells the wreck. The rest depends on it.
solve();

// Global 12 is the share of the price that Johnny asks for.
task("outfitters", [], || {
    walk("Outfitters Int'l");
    wait_until(|| peek(12) > 0);
    cmd(`give $${peek(12)}`);
    cmd("buy flashlight and repellent");
    if !coin() {
        cmds("buy c battery and putty; buy electromagnet; rent compressor");
    }
});

// McGinty gets the Weasel's card at the ferry and locks it up in his office, but the window opens.
task("envelope", ["outfitters"], || {
    walk("#152");
    wait_until(|| within("Merchant Seaman's card", "envelope") && !within("McGinty", "McGinty Salvage") && !within("McGinty", "#162"));
    cmds("open window; enter window; get envelope; n");
    walk(if coin() { "#80" } else { "#61" });
    cmd("hide envelope under bunk");
});

// Johnny's appointment at the store comes first.
if !coin() {
    task("closet", ["outfitters"], || {
        walk("Upstairs Hallway");
        cmds("unlock door; open door; s; get all from closet; n; close door; lock door");
    });
}

// The ship sails for the wreck in the book when Johnny knows where it lies.
task("departure", ["envelope"] + if coin() { [] } else { ["closet"] }, || {
    walk(if coin() { "#73" } else { "#58" });
    let position = if coin() { "latitude is 40; longitude is 45" } else { "latitude is 25; longitude is 25" };
    while !sailing() { cmds(if here("Johnny Red") { position } else { "wait" }); }
    walk(if coin() { "#80" } else { "#61" });
    wait_until(|| within("cretin", "bunk"));
    cmds("get out of bunk; get envelope");
});

// There is nothing to drink under water.
task("stew", ["departure"], || {
    walk(if coin() { "#77" } else { "#60" });
    cmds("eat stew; drink water");
});

// Otherwise the Weasel spoils the dive.
task("proof", ["departure"], || {
    walk(if coin() { "#73" } else { "#58" });
    cmd("show envelope to johnny");
});

if coin() {
    task("suit", ["departure"], || {
        walk("#86");
        cmd("get flashlight and repellent and suit");
    });

    task("dive", ["suit", "stew", "proof"], || {
        cmd("wear suit");
        walk("#91");
        wait_until(|| here("Johnny Red"));
        cmds("attach airhose to suit; turn on compressor; dive in ocean; turn on flashlight");
        wait_until(|| in_room("Top Deck"), "d");
        cmd("d");
    });

    task("bunks", ["dive"], || {
        cmds("s; get iron bar; s; s; move bunks with bar; wedge bar under bunks; s; d; n; n");
    });

    task("coins", ["bunks"], || {
        cmds("n; get sword; n; push maple chest south; push maple chest south; push oak chest west");
        wait_until(|| here("#28"));
        cmds("get orange line; tie orange line to oak chest; pull orange line; e");
    });

    task("ascent", ["coins"], || {
        cmds("push maple chest south; push maple chest south; stand on maple chest; u; n; n");
        cmds("push cask north; push cask north; stand on cask; cut rope with sword; drop sword; u");
        wait_until(|| won(), "u");
    });
} else {
    task("tank", ["departure"], || {
        walk("#61");
        cmds("get wet suit; wear wet suit; get flippers; wear flippers; get mask; get air tank");
        walk("#65");
        cmds("get drill; open panel; get c battery; put c battery in drill; close panel");
        cmds("fill tank with air; get flashlight; get canister; get tube; get electromagnet");
    });

    task("dive", ["tank", "stew", "proof"], || {
        cmd("wear mask");
        walk("#67");
        cmd("wear air tank");
        wait_until(|| here("Johnny Red"));
        cmds("dive in ocean; turn on flashlight");
        wait_until(|| in_room("Top Deck"), "d");
    });

    task("mine", ["dive"], || {
        cmds("d; d; s; open door; s; put magnet on mine; turn on magnet; drop magnet; u");
    });

    task("stamps", ["mine"], || {
        cmds("remove tank; s; s; turn drill on; drill safe with drill; turn drill off");
        cmds("get glass case; n; n; wear air tank; d; n; u; turn drill on; drill case with drill");
        cmds("open tube; put glob on case");
    });

    task("ascent", ["stamps"], || {
        cmds("d; n");
        wait_until(|| won(), "u");
    });
}

solve();
