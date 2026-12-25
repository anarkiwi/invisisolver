// Sherlock: The Riddle of the Crown Jewels
story("1ef017bf8895620586bb6000d18f1c39fcf22e136e1364260ec8974fb5255315");
win("pc=156b9");
win("global:155=100");
player("you");

// An interrupted wait asks whether to go on, and some sounds want a key.
// 11594 asks what to do after an ending.
lose(|| holds("prompt=11594") && !holds("pc=156b9"));
on("key", || asks_key() && !holds("prompt=11594"), || while asks_key() && !holds("prompt=11594") { key("y"); });

key("enter");
cmd("$sound");
cmds("knock on door; u; n; take tobacco; take pipe; take newspaper; give paper to holmes");
while within("Holmes", "sofa") { cmd("wait 1 minute"); }
cmds("open bedroom door; w; take lamp; take magnifying glass; take ampoule; e; s; d; n; take matchbook; s; open door; e");
cmds("take off hat; take stethoscope; put ampoule in hat; wear hat; turn lamp on");
cmds("s; s; s; se; se; e; e; wait until 7:00 am");
cmds("e; s; se; take pacquet; take crayon; open pacquet; nw; n; e; n; e");
cmds("take white paper; put white paper on tomb; rub white paper with crayon; take white paper");
cmds("w; n; heat white paper with candles; read back of white paper; drop white paper; drop pacquet; drop crayon; drop clue paper");

/// Take a cab. Two blasts call a hansom. One calls a growler, which is not safe.
fn ride(place) {
    cmds("blow whistle; blow whistle; enter cab");
    cmd(place);
    cmd("get out");
}

cmds("s; s; w; w");
ride("birdcage walk");
cmds("negotiate with salesman; again; buy telescope");
ride("scotland yard");
cmds("e; d; take oar; u; w");

// Global 233 is the girl's heartbeat, 1 when fast and 2 when slow. The other pill kills her.
ride("covent garden");
cmds("wear stethoscope; listen to girl; open bag; open brown bottle; open blue bottle");
cmds(if peek(233) == 2 { "take yellow pill; give yellow pill to girl" } else { "take orange pill; give orange pill to girl" });
cmd("take off stethoscope");

// The bird fetches the ruby from Nelson's blind eye.
ride("pinchin lane");
cmds("w; ask sherman for pigeon; e");
ride("trafalgar square");
cmds("look at statue through telescope; show ruby to pigeon; tell pigeon to get ruby; let pigeon go");
ride("pinchin lane");
cmds("w; ask sherman for pigeon; e");
ride("madame tussaud's");
cmds("put tobacco in pipe; open matchbook; take match; light match; light pipe with match; drop lamp; drop match; n; ask holmes about ash; w");
cmds("holmes, give me newspaper; light newspaper with pipe; take torch; light torch with newspaper; take wax head; melt head with torch; take emerald; e; s; take lamp");

// The clapper of Big Ben swings within reach while global 98 is 1.
ride("houses of parliament");
cmds("take cotton balls; put cotton balls in ears; se; u");
while !carry("#242") {
    cmd(if peek(98) == 1 { "take sapphire" } else { "look" });
}
cmds("d; nw; take off cotton balls; drop cotton balls; drop telescope; drop matchbook; drop pipe");
ride("the embankment");
cmds("enter boat; put oar in oarlock; raise anchor; launch boat");
// #65 is the water under London Bridge, and #107 is off the Embankment.
while !within("old boat", "#65") { cmd("row east"); }
cmds("drop anchor; wait until 8:40 pm; take moss; raise anchor");
while !within("old boat", "#107") { cmd("row west"); }
cmds("n; drop anchor; get out");
cmd("examine opal with magnifying glass");
ride("threadneedle street");
cmds("give shilling to wiggins; wiggins, steal keys");
cmds("offer ruby to guard; offer emerald to guard; offer opal to guard; offer sapphire to guard; n; wear stethoscope; listen to dial");
for way in ["right", "right", "left", "right", "right"] { cmd("turn dial " + way); }
cmds("w; unlock 600 with key; take topaz; e; take off stethoscope; drop stethoscope; s");
ride("trafalgar square");
cmds("w; ask butler about mycroft; give ring to butler; e");
ride("tower of london");
// Global 103 is the password Mycroft gives.
let names = ["Boleyn", "Cleves", "Howard", "Parr", "Aragon", "Seymour"];
cmds("e; e");
cmd("guard, " + names[peek(103) - 1]);
cmds("n; n; se; u; take mace; d; nw; ne; hit bung with mace; look in keg; wiggins, take garnet; drop mace");
// Only someone as heavy as the armour can raise the portcullis.
cmds("sw; e; d; wear armour; u; w; s; s; s; take paddle; pull chain; take off armour; s");
cmds("enter boat; raise anchor; launch boat");
while !within("old boat", "#107") { cmd("paddle west"); }
cmds("n; drop anchor; get out; e; e; d");

// The meeting is on Monday, the second time the clock reaches two.
cmds("wait until 2:30 am; wait until 1:59 am; w");
cmds("denkeeper, swordfish; give garnet to akbar");
cmds("take off hat; take ampoule; hold breath; break ampoule; untie holmes; tie moriarty; tie akbar");
cmds("take whistle; take key; take jewels; unlock door with key; open door; n");
ride("buckingham palace");
cmd("give jewels to guard");
