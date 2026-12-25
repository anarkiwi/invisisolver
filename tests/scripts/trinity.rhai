// Trinity
//
// Each toadstool in the Wood leads to a nuclear test and back once. The cottage's cauldron needs
// something from most of them, and the last leads to the first test in New Mexico.

story("cb3e868ac0d06e41ccd2522ba8e49842134146d822dec23b47dedd39070588d6");
win("pc=18107");
win("global:154=100");
player("#103");

/// Global 154 is the score.
fn scores(step, points) {
    let goal = peek(154) + points;
    must(step, || peek(154) == goal);
}

/// Go to a room and do something worth points.
fn earn(place, points, step) {
    walk(place);
    scores(step, points);
}

/// The ring moves the sun, and the toadstool in the shadow of the gnomon opens.
fn dial(symbol) {
    walk("Vertex");
    cmd(`set ring to ${symbol} symbol`);
    walk("Bottom of Stairs");
}

/// Leave things at the stairs, in the middle of the Wood.
fn stow(list) {
    walk("Bottom of Stairs");
    cmds(list);
}

/// Crossing the arbor turns the player and what they carry into their mirror image.
fn cross_arbor(at_top) {
    walk("Arboretum");
    cmds(`s; u; ${at_top}n; d`);
}

key("enter");
cmds("e; take ball; n; n; wait; throw ball at umbrella; take umbrella; sw; examine boats; take paper bird");
cmds("s; turn gnomon; take gnomon; sw; n; buy bag of crumbs; take bag; feed birds; take ruby");
cmds("n; push perambulator e; again; push perambulator s; open perambulator; enter perambulator");
cmds("open umbrella; take all; s; enter water; e");
key("enter");

// Only the mirrored gnomon fits the dial. A second crossing turns the player back.
cmds("n; ne; take log; take splinter");
cross_arbor("take axe; ");
earn("Vertex", 5, "put gnomon in hole");
cross_arbor("");
walk("Vertex");
cmds("set ring to sixth symbol; turn lever");

// Nagasaki: the girl refolds the bird, and it grows.
stow("drop all; take paper; take umbrella");
walk("Moor");
cmds("enter toadstool; open umbrella; take all; e; take spade; w");
wait_until(|| here("girl"));
scores("give paper to girl; give umbrella to girl", 3);
wait_until(|| here("giant bird"));
cmds("sit on bird; go through door");

// Siberia: a lemming.
dial("fifth");
cmds("drop spade; take splinter");
walk("Bluff");
cmds("open front door; e; open cage; take cage; open back door; e; search pile; take garlic");
cmds("enter toadstool; d; ne; ne; examine fissure; take lemming; put lemming in cage; close cage");
cmds("sw; sw; u; go through door");
earn("Cottage", 1, "put garlic in cauldron");
stow("drop cage; take axe");

// Eniwetok: the dolphin throws a floating coconut.
dial("fourth");
earn("Chasm's Brink", 3, "chop tree with axe; push tree north");
cmds("n; enter toadstool; d; open box; press button; s; ne; nw; w");
wait_until(|| here("dolphin") && here("coconut"));
cmds("point at coconut; take coconut; se; n; u; go through door");

// The flytrap eats the bee, whose third sting would kill.
earn("Under Cliff", 3, "empty hive; empty hive");
walk("North Bog");
walk("Cottage");
scores("hold hand in cauldron; drop coconut; break coconut with axe; take coconut; hold coconut over cauldron", 3);
stow("drop coconut; drop axe");

// Nevada: a skink runs from light to light.
dial("third");
walk("Barrow");
cmds("show splinter to barrow wight; n; search bones; take key; enter toadstool; take lantern");
cmds("w; take walkie-talkie; w; e; turn lantern on; drop lantern; w; put splinter in crevice; take skink");
cmds("put skink in pocket; e; take lantern; e; go through door; s; put key in hole; turn key; d; turn lantern off");
stow("drop lantern; drop walkie-talkie; take axe");

// The icicle melts within a few rooms of the last cold one. The magnetic lump clings to the satellite later.
dial("second");
walk("Ice Cavern");
cmds("throw axe at icicles; take icicle; take axe");
walk("Vertex");
earn("Crater", 4, "touch lump with icicle; take lump");

// Earth orbit: global 164 is what the film can still take, and global 227 the satellite's progress.
walk("Promontory");
cmd("enter dish");
wait_until(|| peek(164) > 0);
cmds("s; sw; enter toadstool; take skink; kill skink");
wait_until(|| peek(227) == 7);
cmd("break bubble with axe");
earn("Cottage", 1, "put skink in cauldron");
cmd("w");
wait_until(|| within("emerald", "cauldron"));
cmds("e; take emerald");
stow("drop all");

// The oarsman takes only the dead, with a coin.
dial("seventh");
cmd("take spade");
earn("Cemetery", 3, "lift slab with spade");
cmds("drop spade; examine corpse; take shroud; wear it; take red boot; wear it; take green boot; wear it");
cmds("take bandage; take silver coin; drop bandage");
stow("take emerald; put emerald in green boot; take cage; take walkie-talkie; take lantern; take bag");
walk("#565");
wait_until(|| here("shades"));
cmds("enter dory; give silver coin to oarsman; s; enter toadstool");

// New Mexico, 5:05. The test is at 5:30, and globals 153 and 67 are the minute and second.
// The soldiers' voices end when they leave the tower.
wait_until(|| !flag("voices", 24));
cmds("w; d; d; drop cage; take ruby; put ruby in red boot; take cage");
cmds("nw; nw; nw; open jeep; enter jeep; examine dial");
// Global 151 is the frequency of the jeep's radio.
scores(`set slider to ${peek(151)}`, 3);
cmds("extend antenna; turn radio on; turn walkie-talkie on; leave jeep");

// The rattlesnake strikes a turn after the player enters, unless a lemming comes first.
walk("Front Deck");
cmds("open right door; w; n; close door; drop cage; turn lantern on; open cage; turn lantern off");
scores("open door", 3);
cmds("s; take paper; take screwdriver");
earn("Kitchen", 1, "take knife");

// The roadrunner would eat the bag if it were left on the ground here.
walk("South of Reservoir");
cmds("drop all except bag; u; drop bag; d; ne; u; take binoculars; s; d; take lantern; u; n; d");
scores("turn lantern on; take binoculars", 1);
cmds("u; s; take bag; turn lantern off; d; drop lantern; take walkie-talkie; take screwdriver; take knife");

earn("Behind the Shed", 3, "examine shelter through binoculars");
wait_until(|| here("roadrunner"));
scores("point at key; take key", 4);

// The voices on the radio name the line that failed. Cutting its wire after 5:29 stops the test.
earn("Base of Tower", 2, "unlock box; turn breaker; turn breaker");

// The roadrunner wakes the dog when the crumbs are gone, and the searchlight leaves the tower.
walk("Outside Blockhouse");
cmd("give bag to shepherd");
wait_until(|| here("roadrunner"));
walk("Base of Tower");
scores("u; u; e; open book; take cardboard; read diagram; unscrew panel", 7);
cmd("pull chain");
wait_until(|| peek(153) == 29);

// The colors differ in each game. The diagram gives them only as text.
let cuts = ["red", "blue", "striped", "white"].map(|wire| `cut ${wire} wire with knife`);
if !choose(cuts, || peek(154) == 100) { throw "no wire stops the test"; }
cmds("e; n; n; wait");
key("enter");
