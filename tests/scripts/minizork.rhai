// Mini-Zork I
//
// The thief robs every room he can reach. Killing him gives back all he took,
// so he dies before any treasure is collected.

story("c74f01a232e8df4b05d7ebcba14870143f49b3c9a25f194f7a7d2c69e31ea4a6");
win("score=350");
// The Stone Barrow ends the game here.
win("pc=8639");
// Global 91 counts deaths.
lose(|| peek(91) > 0);

// Global 38 is whether the player can see. The torch burns forever and the lamp does not.
on("dark", || peek(38) == 0 && carry("brass lantern") && !lit("brass lantern"), || cmd("light lamp"));
on("save", || carry("torch") && carry("brass lantern") && lit("brass lantern"), || cmd("douse lamp"));

/// Each treasure with the word the parser takes for it.
fn treasures() {[
    ["painting", "painting"], ["jeweled egg", "egg"], ["gold coffin", "coffin"],
    ["sceptre", "sceptre"], ["crystal skull", "skull"], ["leather bag of coins", "bag"],
    ["torch", "torch"], ["trunk of jewels", "trunk"], ["large emerald", "emerald"],
    ["beautiful jeweled scarab", "scarab"], ["pot of gold", "pot"], ["chalice", "chalice"],
    ["huge diamond", "diamond"], ["sapphire-encrusted bracelet", "bracelet"],
    ["jade figurine", "figurine"]
]}

/// Put the treasures the player carries in the trophy case, except those still needed.
fn deposit(keep) {
    walk("Living Room");
    for item in treasures() {
        if carry(item[0]) && !keep.contains(item[0]) { cmd(`put ${item[1]} in case`); }
    }
}

/// Property 15 is a fighter's strength, and the player starts with 6.
fn heal() { wait_until(|| prop("you", 15) == 6); }

/// Fight to the end.
fn fight(foe) {
    while here(foe) { cmd(`kill ${foe} with sword`); }
}

/// Pushing the sword draws a random number. Set out only when the whole errand will go well.
fn when_lucky(errand, done) {
    while !would(errand, done) { cmd("push sword"); }
    errand.call();
}

cmds("n; n; u; get egg; d; s; e; open window; w; open sack; get garlic; w");
cmds("get lamp; e; u; get rope; d; w; drop rope; drop garlic; douse lamp; get sword");
cmds("open case; put egg in case; move rug; open trapdoor");

when_lucky(
    || {
        cmds("d; n");
        fight("troll");
        fetch("leather bag of coins", "bag");
        walk("Cyclops Room");
        cmd("odysseus");
        deposit([]);
    },
    || carry("sword")
);
cmd("douse lamp");
heal();
when_lucky(
    || { walk("Thief's Lair"); fight("thief"); },
    || in_room("Thief's Lair") && holder("thief") == ""
);
cmd("drop sword");
for item in treasures() {
    if within(item[0], "Thief's Lair") { fetch(item[0], item[1]); }
}
deposit([]);
cmd("douse lamp");
heal();

if !opened("trap door") { cmd("open trapdoor"); }
fetch("painting");
deposit([]);

fetch("rope");
fetch("matchbook");
fetch("wrench");
fetch("screwdriver");
cmd("press yellow button");
walk("Dam");
cmds("turn bolt with wrench; drop wrench");

walk("Dome Room");
cmds("tie rope to railing; d");
fetch("torch");
fetch("brass bell", "bell");
fetch("pair of candles", "candles");
cmd("douse candles");
fetch("black book", "book");
walk("Entrance to Hades");
cmds("ring bell; get candles; light match; light candles with match; read prayer");
cmds("drop matchbook; drop candles; drop book; drop bell");
fetch("crystal skull", "skull");
deposit(["torch"]);
cmd("drop screwdriver");

walk("Egyptian Room");
cmd("get coffin");
walk("Altar");
cmd("pray");
walk("Living Room");
cmds("open coffin; get sceptre; drop sceptre");
deposit(["torch"]);

fetch("trunk of jewels", "trunk");
deposit(["torch"]);
fetch("hand-held air pump", "pump");
fetch("sceptre");
walk("Dam Base");
cmds("inflate pile; drop pump; enter boat; launch");
while !here("red buoy") { cmd("look"); }
cmds("get buoy; e; get out of boat; open buoy; get emerald; drop buoy");
fetch("shovel");
walk("Sandy Cave");
cmds("dig sand; dig sand; dig sand; dig sand; drop shovel; get scarab");
walk("Aragain Falls");
cmd("wave sceptre");
walk("End of Rainbow");
cmd("get pot");
deposit(["torch"]);

// A flame explodes in the Gas Room, so the torch goes down the shaft and the lamp goes round.
// Only the empty-handed can squeeze into the Drafty Room.
fetch("clove of garlic", "garlic");
fetch("brass lantern", "lamp");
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
deposit([]);

// The secret path opens with the last treasure.
walk("West of House");
cmd("sw");
