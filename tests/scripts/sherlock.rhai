// Sherlock: The Riddle of the Crown Jewels
story("1ef017bf8895620586bb6000d18f1c39fcf22e136e1364260ec8974fb5255315");
win("pc=156b9");
win("global:155=100");
player("you");

// An interrupted wait asks whether to go on, and some sounds want a key.
// 11594 asks what to do after an ending.
lose(|| holds("prompt=11594") && !won());
let sound = || asks_key() && !holds("prompt=11594");
on("key", sound, || while sound.call() { key("y"); });

// Global 93 is the table with the time: minute, hour and day of the month.
fn minute() { byte(peek(93) + 1) }
fn hour() { byte(peek(93) + 2) }
fn day() { byte(peek(93) + 3) }

/// Take a cab unless the player is there. Two blasts call a hansom. One calls a growler, which is not safe.
fn ride(place) {
    if room().contains(place) { return; }
    cmds("blow whistle; blow whistle; enter cab");
    cmd(place);
    cmd("get out");
}

key("enter");
cmd("$sound");

// Holmes drops his newspaper to cover his ears when Big Ben strikes, so the player takes it back.
// Without the lamp the fog stops the player at the door. The bedroom is locked until the visitor goes.
task("lamp", [], || {
    cmds("knock on door; u; n; take newspaper; give paper to holmes");
    while within("Holmes", "sofa") { cmd("wait 1 minute"); }
    cmds("w; take lamp; e; s; d; open door; e; turn lamp on; holmes, give me newspaper; drop clue paper");
});

// Every other task starts and ends in a street where a cab stops.
task("bedroom", ["lamp"], || {
    ride("Baker Street");
    cmds("w; u; n; w; take magnifying glass; take ampoule; e; s; d; e");
});
task("pipe", ["lamp"], || {
    ride("Baker Street");
    cmds("w; u; n; take tobacco; take pipe; put tobacco in pipe; s; d; n; take matchbook; s; e");
});
task("riddle", ["lamp"], || {
    ride("Broad Sanctuary");
    // The verger locks the Abbey from six in the evening to seven in the morning.
    if hour() < 7 || hour() >= 17 { cmd("wait until 7:01 am"); }
    cmds("e; s; se; take pacquet; take crayon; open pacquet; nw; n; e; n; e");
    cmds("take white paper; put white paper on tomb; rub white paper with crayon; take white paper");
    cmds("w; n; heat white paper with candles; read back of white paper");
    cmds("drop white paper; drop pacquet; drop crayon; s; s; w; w");
});
task("telescope", ["lamp"], || {
    ride("Birdcage Walk");
    cmds("negotiate with salesman; again; buy telescope");
});
task("oar", ["lamp"], || {
    ride("Whitehall");
    cmds("e; d; take oar; u; w");
});
// Global 233 is the girl's heartbeat, 1 when fast and 2 when slow. The other pill kills her.
task("girl", ["lamp"], || {
    ride("Covent Garden");
    cmds("take off hat; take stethoscope; wear hat");
    cmds("wear stethoscope; listen to girl; open bag; open brown bottle; open blue bottle");
    let pill = if peek(233) == 2 { "yellow pill" } else { "orange pill" };
    cmds(`take ${pill}; give ${pill} to girl; take off stethoscope`);
});
// The bird fetches the ruby from Nelson's blind eye.
task("ruby", ["telescope"], || {
    ride("Pinchin Lane");
    cmds("w; ask sherman for pigeon; e");
    ride("Trafalgar Square");
    cmds("look at statue through telescope; show ruby to pigeon; tell pigeon to get ruby; let pigeon go");
    ride("Pinchin Lane");
    cmds("w; ask sherman for pigeon; e; drop telescope");
});
task("emerald", ["pipe"], || {
    ride("Marylebone Road");
    cmds("open matchbook; take match; light match; light pipe with match; drop lamp; drop match; n; ask holmes about ash; w");
    cmds("light newspaper with pipe; take torch; light torch with newspaper");
    cmds("take wax head; melt head with torch; take emerald; e; s; take lamp; drop matchbook; drop pipe");
});
// The clapper of Big Ben swings within reach while global 98 is 1. The cotton is in the bag.
task("sapphire", ["girl"], || {
    ride("Parliament Square");
    cmds("take cotton balls; drop bag; put cotton balls in ears; se; u");
    while !carry("#242") { cmd(if peek(98) == 1 { "take sapphire" } else { "look" }); }
    cmds("d; nw; take off cotton balls; drop cotton balls");
});
// The moss under London Bridge is within reach at low tide, about a quarter to nine twice a day.
// #65 is the water under the bridge, and #107 is off the Embankment.
task("opal", ["oar", "bedroom"], || {
    ride("The Embankment");
    cmds("enter boat; put oar in oarlock; raise anchor; launch boat");
    while !within("old boat", "#65") { cmd("row east"); }
    cmd("drop anchor");
    let now = hour() * 60 + minute();
    cmd("wait until " + if now >= 526 && now < 1252 { "8:52 pm" } else { "8:46 am" });
    cmds("take moss; raise anchor");
    while !within("old boat", "#107") { cmd("row west"); }
    cmds("n; drop anchor; get out");
    cmds("examine opal with magnifying glass; drop magnifying glass");
});
// The guard takes a bribe of four gems. Wiggins wants the shilling left from the telescope.
task("topaz", ["ruby", "emerald", "opal", "sapphire"], || {
    ride("Threadneedle Street");
    cmds("give shilling to wiggins; wiggins, steal keys");
    cmds("offer ruby to guard; offer emerald to guard; offer opal to guard; offer sapphire to guard; n; wear stethoscope; listen to dial");
    for way in ["right", "right", "left", "right", "right"] { cmd("turn dial " + way); }
    cmds("w; unlock 600 with key; take topaz; e; take off stethoscope; drop stethoscope; s");
});
// The box also holds the ring that Mycroft wants to see.
task("password", ["topaz"], || {
    ride("Trafalgar Square");
    cmds("w; ask butler about mycroft; give ring to butler; e");
});

// The Tower lets the player in once, and the only way out is by the river. Only someone as heavy as
// the armour can raise the portcullis. Global 103 is the password.
task("garnet", ["password"], || {
    ride("Tower of London");
    let names = ["Boleyn", "Cleves", "Howard", "Parr", "Aragon", "Seymour"];
    cmds("e; e");
    cmd("guard, " + names[peek(103) - 1]);
    cmds("n; n; se; u; take mace; d; nw; ne; hit bung with mace; look in keg; wiggins, take garnet; drop mace");
    cmds("sw; e; d; wear armour; u; w; s; s; s; take paddle; pull chain; take off armour; s");
    cmds("enter boat; raise anchor; launch boat");
    while !within("old boat", "#107") { cmd("paddle west"); }
    cmds("n; drop anchor; get out");
});
// The meeting is on Monday, the 20th, at two in the morning. The story ends seven hours later.
// Akbar takes all that the player holds, but does not look under the hat.
task("moriarty", ["garnet", "riddle"], || {
    ride("The Embankment");
    cmds("e; e; d; take off hat; put ampoule in hat; wear hat");
    while day() < 20 { cmd(if hour() < 3 { "wait until 3:00 am" } else { "wait until 1:59 am" }); }
    cmds("w; denkeeper, swordfish; give garnet to akbar");
    cmds("take off hat; take ampoule; hold breath; break ampoule; untie holmes; tie moriarty; tie akbar");
    cmds("take whistle; take key; take jewels; unlock door with key; open door; n");
    ride("Buckingham Palace");
    cmd("give jewels to guard");
});

solve();
