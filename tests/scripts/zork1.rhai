// Zork I
//
// The thief robs every room he can reach, and only he can open the egg. Killing him gives back
// all he took with the egg open, so he dies before any treasure is collected.

story("37084966477dff679282de42974b2077156b1bd68fad92a65d4ea94d8eb64d79");
win("score=350");
win("text=Inside the Barrow");
// Global 102 counts deaths.
lose(|| peek(102) > 0);

// Global 51 is whether the player can see. The torch burns forever and the lamp does not.
on("dark", || peek(51) == 0 && carry("brass lantern") && !lit("brass lantern"), || cmd("light lamp"));
on("save", || carry("torch") && carry("brass lantern") && lit("brass lantern"), || cmd("douse lamp"));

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

/// Put the treasures the player carries in the trophy case, except those still needed.
fn deposit(keep) {
    walk("Living Room");
    for item in treasures() {
        if carry(item[0]) && !keep.contains(item[0]) { cmd(`put ${item[1]} in case`); }
    }
}

/// Property 7 is the player's strength, below zero while wounded.
fn heal() { wait_until(|| prop("cretin", 7) >= 0); }

/// Fight to the end, picking the weapon up when it is knocked away.
fn fight(foe, weapon, word) {
    while here(foe) {
        cmd(if carry(weapon) { `kill ${foe} with ${word}` } else { "get " + word });
    }
}

/// Every greeting draws a random number. Set out only when the whole errand will go well.
fn when_lucky(errand, done) {
    while !would(errand, done) { cmd("hello"); }
    errand.call();
}

cmds("n; n; u; get egg; d; s; e; open window; w; open sack; get garlic; w");
cmds("get lamp; e; u; get rope; get knife; d; w; drop rope; drop garlic; douse lamp; get sword");
cmds("open case; move rug; open trapdoor");

// The thief may already be in the maze, and he knocks the knife away or kills.
when_lucky(
    || {
        cmds("d; n");
        fight("troll", "sword", "sword");
        cmd("drop sword");
        fetch("leather bag of coins", "bag");
        walk("Cyclops Room");
        cmd("odysseus");
        deposit(["jewel-encrusted egg"]);
    },
    || carry("nasty knife")
);
cmd("douse lamp");
heal();

// A gift distracts the thief for one blow.
when_lucky(
    || {
        walk("Treasure Room");
        if carry("jewel-encrusted egg") { cmd("give egg to thief"); }
        fight("thief", "nasty knife", "nasty knife");
    },
    || in_room("Treasure Room") && holder("thief") == ""
);
cmd("drop nasty knife");
for item in treasures() {
    if within(item[0], "Treasure Room") { fetch(item[0], item[1]); }
}
deposit([]);
cmd("douse lamp");
heal();

if !opened("trap door") { cmd("open trapdoor"); }
fetch("painting");
deposit([]);

// Quiet the Loud Room before the dam opens.
fetch("rope");
walk("Loud Room");
cmd("echo");
fetch("platinum bar", "bar");
fetch("matchbook");
fetch("wrench");
cmd("press yellow button");
at("Dam", ["turn bolt with wrench"]);
cmd("drop wrench");

walk("Dome Room");
cmds("tie rope to railing; d");
fetch("torch");
fetch("pair of candles", "candles");
cmd("douse candles");
fetch("black book", "book");
fetch("brass bell", "bell");
walk("Entrance to Hades");
cmds("ring bell; get candles; light match; light candles with match; read prayer");
cmds("drop matchbook; drop candles; drop book");
fetch("crystal skull", "skull");
deposit(["torch"]);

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
fetch("crystal trident", "trident");
deposit(["torch"]);

// The sceptre would puncture the boat in hand, so it rides in the bottom.
fetch("sceptre");
walk("Dam Base");
cmds("inflate pile; drop pump; throw sceptre in boat; enter boat; launch; get sceptre");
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

// The songbird answers the canary in the forest.
if within("golden clockwork canary", "jewel-encrusted egg") { cmd("get canary from egg"); }
else { cmd("get canary"); }
walk("Forest Path");
cmds("wind canary; get bauble");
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
walk("Timber Room");
cmds("drop all; w; get all from basket; s; open lid; put coal in machine; close lid");
cmds("turn switch with screwdriver; open lid; drop screwdriver; get diamond; n; put diamond in basket");
cmds("put torch in basket; e; get lamp; get garlic; get bracelet");
walk("Shaft Room");
cmds("raise basket; get diamond; get torch");
fetch("jade figurine", "figurine");
deposit([]);

// The map appears with the last treasure.
cmds("get map; examine map");
walk("West of House");
cmds("sw; w");
