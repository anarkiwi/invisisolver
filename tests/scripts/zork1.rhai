// Zork I
//
// Every task starts and ends in the Living Room with the lamp, and the torch once it is found. A
// task waits only for those it names. The treasures can otherwise be collected in any order.

story("37084966477dff679282de42974b2077156b1bd68fad92a65d4ea94d8eb64d79");
player("#44");
win("score=350");
win("pc=a855");
// Global 102 counts deaths.
lose(|| peek(102) > 0);

// Global 51 is whether the player can see. The torch burns forever and the lamp does not.
on("dark", || peek(51) == 0 && carry("brass lantern") && !flag("brass lantern", 19), || cmd("light lamp"));
on("save", || carry("torch") && carry("brass lantern") && flag("brass lantern", 19), || cmd("douse lamp"));

/// Each treasure with the word the parser takes for it.
fn treasures() {[
    ["painting", "painting"], ["jewel-encrusted egg", "egg"], ["golden clockwork canary", "canary"],
    ["beautiful brass bauble", "bauble"], ["platinum bar", "bar"], ["gold coffin", "coffin"],
    ["sceptre", "sceptre"], ["crystal skull", "skull"], ["leather bag of coins", "bag"],
    ["torch", "torch"], ["crystal trident", "trident"], ["trunk of jewels", "trunk"],
    ["large emerald", "emerald"], ["beautiful jeweled scarab", "scarab"], ["pot of gold", "pot"],
    ["chalice", "chalice"], ["huge diamond", "diamond"], ["sapphire-encrusted bracelet", "bracelet"],
    ["jade figurine", "figurine"]
]}

/// Put the treasures the player carries in the trophy case. The torch gives light to the end.
fn deposit() {
    hand_over(treasures().filter(|item| item[0] != "torch"), "Living Room", |word| `put ${word} in case`);
}

/// Property 7 is the player's strength, below zero while wounded.
fn heal() { wait_until(|| prop("cretin", 7) >= 0); }

/// Fight to the end, picking the weapon up when it is knocked away.
fn fight(foe, weapon, word) {
    while here(foe) {
        cmd(if carry(weapon) { `kill ${foe} with ${word}` } else { "get " + word });
    }
}

/// Leave everything but the lights at home, collect something and deposit it.
fn trip(collect) {
    deposit();
    collect.call();
    deposit();
    cmds("drop all; get lamp; get torch");
}

task("equip", [], || {
    cmds("n; n; u; get egg; d; s; e; open window; w; open sack; get garlic; w");
    cmds("get lamp; e; u; get rope; get knife; d; w; drop rope; drop garlic; douse lamp; get sword");
    cmds("open case; move rug; open trapdoor");
});

// The thief may already be in the maze, and he knocks the knife away or kills. Every greeting draws
// a random number.
task("troll", ["equip"], || {
    when_lucky(
        || {
            cmds("d; n");
            fight("troll", "sword", "sword");
            cmd("drop sword");
            fetch("leather bag of coins", "bag");
            walk("Cyclops Room");
            cmds("odysseus");
            walk("Living Room");
            cmd("put bag in case");
        },
        || carry("nasty knife"),
        "hello"
    );
    cmd("douse lamp");
    heal();
});

// The thief robs every room he can reach, and only he can open the egg. Killing him gives back all
// he took. A gift distracts him for one blow.
task("thief", ["troll"], || {
    fetch("nasty knife");
    if here("jewel-encrusted egg") { cmd("get egg"); }
    when_lucky(
        || {
            walk("Treasure Room");
            if carry("jewel-encrusted egg") { cmd("give egg to thief"); }
            fight("thief", "nasty knife", "nasty knife");
        },
        || in_room("Treasure Room") && holder("thief") == "",
        "hello"
    );
    cmd("drop nasty knife");
    fetch_all(treasures().filter(|item| within(item[0], "Treasure Room")));
    deposit();
    cmd("douse lamp");
    heal();
    if !flag("trap door", 11) { cmd("open trapdoor"); }
});

task("painting", ["thief"], || trip(|| fetch("painting")));

task("bar", ["thief"], || trip(|| {
    walk("Loud Room");
    cmd("echo");
    fetch("platinum bar", "bar");
}));

// The way north is under water until the dam opens.
task("dam", ["thief"], || trip(|| {
    fetch("wrench");
    cmd("press yellow button");
    at("Dam", ["turn bolt with wrench"]);
}));

task("trunk", ["dam"], || trip(|| fetch("trunk of jewels", "trunk")));
task("trident", ["dam"], || trip(|| fetch("crystal trident", "trident")));

// With a light load there is a way down from the Altar, which the map shows only after a turn there.
task("torch", ["thief"], || trip(|| {
    fetch("rope");
    walk("Dome Room");
    cmds("tie rope to railing; d");
    fetch("torch");
    walk("Altar");
    cmd("d");
}));

task("skull", ["torch"], || trip(|| {
    fetch("matchbook");
    fetch("pair of candles", "candles");
    cmd("douse candles");
    fetch("black book", "book");
    fetch("brass bell", "bell");
    walk("Entrance to Hades");
    cmds("ring bell; get candles; light match; light candles with match; read prayer");
    cmds("drop matchbook; drop candles; drop book");
    fetch("crystal skull", "skull");
}));

// The coffin is too big for any way out but prayer.
task("coffin", ["torch"], || trip(|| {
    walk("Egyptian Room");
    cmd("get coffin");
    walk("Altar");
    cmd("pray");
    walk("Living Room");
    cmds("open coffin; get sceptre");
}));

// The sceptre makes the rainbow solid.
task("pot", ["coffin"], || trip(|| {
    fetch("sceptre");
    walk("End of Rainbow");
    cmds("wave sceptre; get pot");
}));

// The river has no way back but the rainbow.
task("emerald", ["dam", "pot"], || trip(|| {
    fetch("hand-held air pump", "pump");
    walk("Dam Base");
    cmds("inflate pile; drop pump; enter boat; launch");
    while !here("red buoy") { cmd("look"); }
    cmds("get buoy; e; get out of boat; open buoy; get emerald; drop buoy");
}));

task("scarab", ["pot"], || trip(|| {
    fetch("shovel");
    walk("Sandy Cave");
    cmds("dig sand; dig sand; dig sand; dig sand; drop shovel; get scarab");
}));

// The songbird answers the canary in the forest.
task("bauble", ["thief"], || trip(|| {
    cmds("get egg; get canary from egg; get canary");
    walk("Forest Path");
    cmds("wind canary; get bauble");
}));

// A flame explodes in the Gas Room, so the torch goes down the shaft and the lamp goes round.
// Only the empty-handed can squeeze into the Drafty Room.
task("mine", ["dam", "torch"], || trip(|| {
    fetch("clove of garlic", "garlic");
    fetch("screwdriver");
    walk("Shaft Room");
    cmds("put torch in basket; put screwdriver in basket");
    fetch("sapphire-encrusted bracelet", "bracelet");
    fetch("small pile of coal", "coal");
    walk("Shaft Room");
    cmds("put coal in basket; lower basket");
    walk("Timber Room");
    cmds("drop all; w; get all from basket; s; open lid; put coal in machine; close lid");
    cmds("turn switch with screwdriver; open lid; drop screwdriver; get diamond; n; put diamond in basket");
    cmds("put torch in basket; e; get lamp; get garlic; get bracelet");
    walk("Shaft Room");
    cmds("raise basket; get diamond; get torch");
    fetch("jade figurine", "figurine");
}));

solve();

// The map appears with the last treasure.
cmds("put torch in case; get map; examine map");
walk("West of House");
cmds("sw; w");
