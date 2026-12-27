// Mini-Zork I
//
// Every task starts and ends in the Living Room with the lamp, and the torch once it is found. A
// task waits only for those it names. The treasures can otherwise be collected in any order.

story("c74f01a232e8df4b05d7ebcba14870143f49b3c9a25f194f7a7d2c69e31ea4a6");
player("#30");
win("score=350");
// The Stone Barrow ends the game here.
win("pc=8639");
// Global 91 counts deaths.
lose(|| peek(91) > 0);
// The thief stabs whoever he meets, and the lamp does not last without the torch.
avoid(|| peek(91) > 0 || within("torch", "thief"), ["wait", "look"]);

// Global 38 is whether the player can see. The torch burns forever and the lamp does not.
on("dark", || peek(38) == 0 && carry("brass lantern") && !flag("brass lantern", 19), || cmd("light lamp"));
on("save", || carry("torch") && carry("brass lantern") && flag("brass lantern", 19), || cmd("douse lamp"));

/// Each treasure with the word the parser takes for it.
fn treasures() {[
    ["painting", "painting"], ["jeweled egg", "egg"], ["gold coffin", "coffin"],
    ["sceptre", "sceptre"], ["crystal skull", "skull"], ["leather bag of coins", "leather bag"],
    ["torch", "torch"], ["trunk of jewels", "trunk"], ["large emerald", "emerald"],
    ["beautiful jeweled scarab", "scarab"], ["pot of gold", "pot"], ["chalice", "chalice"],
    ["huge diamond", "diamond"], ["sapphire-encrusted bracelet", "bracelet"],
    ["jade figurine", "figurine"]
]}

/// Put the treasures the player carries in the trophy case. The torch gives light to the end.
fn deposit() {
    hand_over(treasures().filter(|item| item[0] != "torch"), "Living Room", |word| `put ${word} in case`);
}

/// Property 15 is a fighter's strength, and the player starts with 6.
fn heal() { wait_until(|| prop("you", 15) == 6); }

/// Fight to the end.
fn fight(foe) {
    while here(foe) { cmd(`kill ${foe} with sword`); }
}

/// Take a treasure unless the thief is quicker. What he takes comes back when he dies.
fn collect(object, word) {
    while !carry(object) && !["thief", "large bag", "Thief's Lair"].contains(holder(object)) {
        walk(object);
        cmd("get " + word);
    }
}

/// Leave everything but the lights at home, run an errand and deposit what it brought.
fn trip(errand) {
    deposit();
    errand.call();
    deposit();
    cmds("drop all; get lamp; get torch");
}

task("equip", [], || {
    cmds("n; n; u; get egg; d; s; e; open window; w; open sack; get garlic; w");
    cmds("get lamp; e; u; get rope; d; w; drop rope; drop garlic; douse lamp; get sword");
    cmds("open case; put egg in case; move rug; open trapdoor");
});

// Pushing the sword draws a random number.
task("troll", ["equip"], || {
    when_lucky(
        || {
            cmds("d; n");
            fight("troll");
            fetch("leather bag of coins", "leather bag");
            walk("Cyclops Room");
            cmd("odysseus");
            deposit();
        },
        || carry("sword"),
        "push sword"
    );
    cmds("open trapdoor; douse lamp");
    heal();
});

// The thief robs every room he can reach. Killing him gives back all he took.
task("thief", ["troll"], || {
    fetch("sword");
    when_lucky(
        || { walk("Thief's Lair"); fight("thief"); },
        || in_room("Thief's Lair") && holder("thief") == "",
        "push sword"
    );
    cmd("drop sword");
    fetch_all(treasures().filter(|item| within(item[0], "Thief's Lair")));
    deposit();
    cmd("douse lamp");
    heal();
});

task("painting", ["troll"], || trip(|| collect("painting", "painting")));

// The trunk is under water until the dam opens.
task("dam", ["troll"], || trip(|| {
    fetch("wrench");
    cmd("press yellow button");
    at("Dam", ["turn bolt with wrench"]);
}));

task("trunk", ["dam"], || trip(|| collect("trunk of jewels", "trunk")));

// With a light load there is a way down from the Altar, which the map shows only after a turn there.
task("torch", ["troll"], || trip(|| {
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
    cmds("drop matchbook; drop candles; drop book; drop bell");
    collect("crystal skull", "skull");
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

// A flame explodes in the Gas Room, so the torch goes down the shaft and the lamp goes round.
// Only the empty-handed can squeeze into the Drafty Room.
task("mine", ["dam", "torch", "thief"], || trip(|| {
    fetch("clove of garlic", "garlic");
    fetch("screwdriver");
    walk("Shaft Room");
    cmds("put torch in basket; put screwdriver in basket");
    fetch("sapphire-encrusted bracelet", "bracelet");
    fetch("small pile of coal", "coal");
    walk("Shaft Room");
    cmds("put coal in basket; lower basket");
    walk("Ladder Room");
    cmds("drop all; w; get all from basket; s; open lid; put coal in machine; close lid");
    cmds("turn switch with screwdriver; open lid; drop screwdriver; get diamond; n; put diamond in basket");
    cmds("put torch in basket; e; get lamp; get garlic; get bracelet");
    walk("Shaft Room");
    cmds("pull chain; get diamond; get torch");
    fetch("jade figurine", "figurine");
}));

solve();

// The secret path opens with the last treasure.
cmd("put torch in case");
walk("West of House");
cmd("sw");
