// Trinity
//
// Kensington Gardens, the Wood and New Mexico are stages with no way back. In the Wood every task
// starts and ends at the foot of the stairs with empty hands. Each toadstool leads to a nuclear
// test and back once, while the shadow of the sundial lies on it.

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
}

/// Do something in the Wood and leave what it gave at the stairs.
fn trip(collect) {
    collect.call();
    walk("Bottom of Stairs");
    cmd("drop all");
}

/// Crossing the arbor turns the player and what they carry into their mirror image.
fn cross_arbor(at_top) {
    walk("Arboretum");
    cmds(`s; u; ${at_top}n; d`);
}

key("enter");

// The wind takes the umbrella into the tree.
task("umbrella", [], || {
    fetch("soccer ball", "ball");
    walk("Lancaster Gate");
    wait_until(|| within("umbrella", "tree"));
    cmds("throw ball at umbrella; take umbrella");
});

task("paper bird", [], || {
    walk("Round Pond");
    cmds("examine boats; take paper bird");
});

task("gnomon", [], || {
    walk("The Wabe");
    cmds("turn gnomon; take gnomon");
});

// The roadrunner takes the ruby to New Mexico.
task("crumbs", [], || {
    walk("Broad Walk");
    cmds("buy bag of crumbs; take bag; feed birds; take ruby");
});

task("missile", ["umbrella", "paper bird", "gnomon", "crumbs"], || {
    walk("Black Lion Gate");
    cmds("push perambulator e; again; push perambulator s; open perambulator; enter perambulator");
    cmds("open umbrella; take all; s; enter water; e");
    key("enter");
});

solve();

trip(|| ());

// Only the mirrored gnomon fits the dial. A second crossing turns the player back. The splinter
// lights the arbor.
task("sundial", [], || trip(|| {
    walk("South Bog");
    cmds("take log; take splinter");
    fetch("gnomon");
    cross_arbor("take axe; ");
    earn("Vertex", 5, "put gnomon in hole");
    cross_arbor("");
    walk("Vertex");
    cmds("set ring to sixth symbol; turn lever");
}));

// Nagasaki: the girl refolds the bird, and it grows.
task("spade", ["sundial"], || trip(|| {
    dial("sixth");
    fetch("crumpled piece of paper", "paper");
    fetch("umbrella");
    walk("Moor");
    cmds("enter toadstool; open umbrella; take all; e; take spade; w");
    wait_until(|| here("girl"));
    scores("give paper to girl; give umbrella to girl", 3);
    wait_until(|| here("giant bird"));
    cmds("sit on bird; go through door");
}));

task("garlic", [], || trip(|| {
    walk("Bluff");
    cmds("open front door; e; open back door; e; search pile; take garlic");
    earn("Cottage", 1, "put garlic in cauldron");
}));

// Siberia. The brew that makes the emerald kills a magpie left in the cage.
task("lemming", ["sundial"], || trip(|| {
    dial("fifth");
    walk("Bluff");
    cmds("open front door; e; open cage");
    if within("dead magpie", "birdcage") { cmds("take magpie; drop magpie"); }
    cmds("take cage; open back door; e");
    cmds("enter toadstool; d; ne; ne; examine fissure; take lemming; put lemming in cage; close cage");
    cmds("sw; sw; u; go through door");
}));

// Eniwetok: the dolphin throws a floating coconut.
task("coconut", ["sundial"], || trip(|| {
    dial("fourth");
    fetch("axe");
    earn("Chasm's Brink", 3, "chop tree with axe; push tree north");
    cmds("n; enter toadstool; d; open box; press button; s; ne; nw; w");
    wait_until(|| here("dolphin") && here("coconut"));
    cmds("point at coconut; take coconut; se; n; u; go through door");
    walk("Bluff");
    cmd("open front door");
    earn("Cottage", 2, "drop coconut; break coconut with axe; take coconut; hold coconut over cauldron");
}));

// The flytrap eats the bee, whose third sting would kill.
task("honey", [], || trip(|| {
    earn("Under Cliff", 3, "empty hive; empty hive");
    walk("North Bog");
    walk("Bluff");
    cmd("open front door");
    earn("Cottage", 1, "hold hand in cauldron");
}));

/// Light keeps the wight away from someone going in.
fn enter_ossuary() {
    fetch("splinter");
    walk("Barrow");
    cmds("show splinter to barrow wight; n");
}

// A spiked door shuts behind the player. The key opens the only other way out, the Ice Cavern.
task("cavern", ["sundial"], || trip(|| {
    enter_ossuary();
    cmds("search bones; take key; s; put key in hole; turn key; d");
}));

// Nevada: a skink runs from light to light.
task("skink", ["cavern"], || trip(|| {
    dial("third");
    enter_ossuary();
    cmds("enter toadstool; take lantern");
    cmds("w; take walkie-talkie; w; e; turn lantern on; drop lantern; w; put splinter in crevice; take skink");
    cmds("put skink in pocket; e; take lantern; e; go through door; s; turn key; d; turn lantern off");
}));

// The icicle melts within a few rooms of the last cold one.
task("lump", ["cavern"], || trip(|| {
    fetch("axe");
    walk("Ice Cavern");
    cmds("throw axe at icicles; take icicle; take axe");
    walk("Vertex");
    earn("Crater", 4, "touch lump with icicle; take lump");
}));

// Earth orbit: the magnetic lump clings to the satellite, and the brew needs a skink that died here. Global 164 is what the film can still
// take, and global 227 the satellite's progress.
task("orbit", ["lump", "skink"], || trip(|| {
    dial("second");
    fetch("axe");
    fetch("lump of metal", "lump");
    walk("Promontory");
    cmd("enter dish");
    wait_until(|| peek(164) > 0);
    cmds("s; sw; enter toadstool");
    cmds("take skink; kill skink");
    wait_until(|| peek(227) == 7);
    cmd("break bubble with axe");
}));

task("emerald", ["garlic", "coconut", "honey", "orbit"], || trip(|| {
    fetch("dead skink", "skink");
    earn("Cottage", 1, "put skink in cauldron");
    cmd("w");
    wait_until(|| within("emerald", "cauldron"));
    cmds("e; take emerald");
}));

task("shroud", ["spade"], || trip(|| {
    fetch("spade");
    earn("Cemetery", 3, "lift slab with spade");
    cmds("examine corpse; take shroud; take red boot; take green boot; take bandage; take silver coin");
}));

// The oarsman takes only the dead, with a coin.
task("crossing", ["emerald", "shroud", "lemming"], || {
    dial("seventh");
    walk("Bottom of Stairs");
    cmds("take shroud; wear it; take red boot; wear it; take green boot; wear it; take silver coin");
    cmds("take emerald; put emerald in green boot; take cage; take walkie-talkie; take lantern; take bag");
    walk("#565");
    wait_until(|| here("shades"));
    cmds("enter dory; give silver coin to oarsman; s; enter toadstool");
    // The soldiers' voices end when they leave the tower.
    wait_until(|| !flag("voices", 24));
    cmds("w; d; d");
});

solve();

// New Mexico, 5:05. The test is at 5:30, and globals 153 and 67 are the minute and second. The
// player carries everything from task to task but the cage and the lantern.

// Both boots with their jewels cross the desert quickly.
task("ruby", [], || {
    walk("Base of Tower");
    cmds("drop cage; take ruby; put ruby in red boot; take cage");
});

// Global 151 is the frequency of the jeep's radio.
task("radio", ["ruby"], || {
    walk("#534");
    cmds("open jeep; enter jeep; examine dial");
    scores(`set slider to ${peek(151)}`, 3);
    cmds("extend antenna; turn radio on; turn walkie-talkie on; leave jeep");
});

// The rattlesnake strikes a turn after the player enters, unless a lemming comes first.
task("tools", ["ruby"], || {
    fetch("birdcage", "cage");
    fetch("lantern");
    walk("Front Deck");
    cmds("open right door; w; n; close door; drop cage; turn lantern on; open cage; turn lantern off");
    scores("open door", 3);
    cmds("s; take paper; take screwdriver");
    earn("Kitchen", 1, "take knife");
});

// The binoculars and the lantern fall into the reservoir with the landing. The roadrunner would eat
// the bag if it were left on the ground here.
task("binoculars", ["ruby"], || {
    fetch("lantern");
    walk("South of Reservoir");
    cmds("drop all except bag and lantern; u; drop bag; d; ne; u; turn lantern on; take binoculars; d");
    scores("take binoculars", 1);
    cmds("take lantern; u; s; take bag; turn lantern off; d; drop lantern; drop binoculars");
    cmd("take all except cage, lantern and binoculars");
});

task("key", ["binoculars"], || {
    fetch("pair of binoculars", "binoculars");
    earn("Behind the Shed", 3, "examine shelter through binoculars");
    wait_until(|| here("roadrunner"));
    scores("point at key; take key", 4);
    cmd("drop binoculars");
});

// The voices on the radio name the line that failed.
task("breaker", ["radio", "key"], || earn("Base of Tower", 2, "unlock box; turn breaker; turn breaker"));

// The roadrunner wakes the dog over the crumbs, and the searchlight leaves the tower for a few
// minutes.
task("dog", ["breaker", "tools"], || {
    walk("Outside Blockhouse");
    cmd("give bag to shepherd");
    wait_until(|| here("roadrunner"));
});

// The voices name the line that failed. The colors differ in each game, and the diagram gives them
// only as text. Cutting the wire after 5:29 stops the test.
task("wire", ["dog"], || {
    walk("Base of Tower");
    scores("u; u; e; open book; take cardboard; read diagram; unscrew panel", 7);
    cmd("pull chain");
    wait_until(|| peek(153) == 29);
    let cuts = ["red", "blue", "striped", "white"].map(|wire| `cut ${wire} wire with knife`);
    if !choose(cuts, || peek(154) == 100) { throw "no wire stops the test"; }
});

solve();

cmds("e; n; n; wait");
key("enter");
