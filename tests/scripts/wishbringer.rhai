// Wishbringer
//
// By day the envelope has to reach the Magick Shoppe. By night every task waits until it can be done
// without meeting the Boot Patrol. No wish is made, so the score is full.

story("aced63a8dcaddc64119ce871ba0170fcdbfb07bf0fdb0eeec2b770f0b279fba1");
player("#219");
win("pc=18133");
// Global 215 is the score.
win("global:215=100");
answer_yes("prompt=a145");

// Global 76 counts arrests by the Boot Patrol.
lose(|| peek(76) > 0 || holds("prompt=a0e8") && !won());

/// Do something at a time when the patrol does not come by. It marches only while the player stays.
fn unseen(body) {
    let free = || peek(76) == 0;
    let dodge = ["wait", "s; wait", "n; wait", "e; wait", "w; wait", "in; wait"];
    when_lucky(body, free, || if !choose(dodge, free) { throw "cornered by the patrol"; });
}

task("envelope", [], || {
    walk("Post Office");
    cmds("wait; get envelope; n");
});

// The gravedigger keeps people out of the grave until he goes home.
task("bone", [], || {
    walk("Twilight Glen");
    cmds("e; d; get bone; u");
});

// The poodle guards the way to the village.
task("note", ["envelope", "bone"], || {
    walk("Outside Cottage");
    cmds("give bone to poodle; n; wait; get note");
});

task("coin", ["note"], || {
    walk("Park");
    cmds("look in fountain; get coin");
});

// Night falls outside the shop, and the village is another one.
task("delivery", ["coin"], || {
    walk("Cliff Bottom");
    cmds("u; w; n; u; e; s; u; open door; in; wait; wait; give envelope to woman; open envelope");
    cmds("read letter to woman; wait; get can; wait; wait; d; n; w; d; s; e; d");
});

// The snake in the can scares the troll away from the bridge.
/// Walk by night. The mists of the cemetery scatter what the player carries.
fn skirt(place) {
    walk(place, ["Twilight Glen", "Spooky Copse", "Creepy Corner"]);
}

task("stone", ["delivery"], || unseen(|| {
    skirt("North of Bridge");
    cmds("open can; get can; squeeze can; drop can; get wishbringer; open gate");
}));

task("hat", ["stone"], || unseen(|| {
    skirt("Cliff Bottom");
    cmds("break branch; get branch");
    at("Lake Edge", ["look in pit", "put branch in pit", "get branch", "drop branch", "dig in sand", "get whistle"]);
    cmds("blow whistle; w; wait; get hat; wait; blow whistle");
}));

// Boots march to the lighthouse, where there is no other way out.
task("word", ["hat"], || unseen(|| {
    skirt("Lighthouse");
    cmds("give hat to pelican");
    skirt("Bridge");
}));

// The tunnels under the graves lead to the jail, where only the empty-handed fit through the hole.
// The stone keeps the grue asleep until the blanket does.
task("worm", ["stone"], || unseen(|| {
    skirt("Lake Edge");
    cmds("look in pit; s; e; d; n; e; push bunk; drop all; u; get blanket; d; get all; n; e");
    cmds("put blanket on grue; open fridge; get worm; w; w; open stump; u");
}));

// A mailbox that has made a friend follows, and fights the one on the wharf.
task("mailbox", ["stone"], || unseen(|| {
    skirt("West of House");
    cmds("open mailbox; wait; wait; wait");
}));

task("token", ["worm"], || unseen(|| {
    skirt("Park");
    cmds("look in fountain; put worm in fountain; get token");
}));

task("glasses", ["stone"], || unseen(|| {
    skirt("Rotary East");
    cmds("buy ticket; in; show ticket to gravedigger; n; examine floor; get glasses; out; out");
}));

// The machine moves the player to the square that was picked, the hill with the tower. The hellhound
// lets nobody back to the village.
task("arcade", ["word", "mailbox", "token", "glasses"], || unseen(|| {
    skirt("Pleasure Wharf");
    cmds("wait; wait; s; put token in slot; push joystick west; again; push joystick south; again");
    cmds("press button");
}));

task("dungeon", ["arcade"], || unseen(|| {
    skirt("Hilltop");
    cmd(`say ${["kaluze", "fratto", "sorkin"][peek(209)]}`);
    cmds("s; wait; give note to mr crisp; get coat; look in coat; get key; unlock chain with key");
    cmds("pull lever; get note; read it; open hatch; u");
}));

task("broom", ["dungeon"], || unseen(|| {
    skirt("Round Chamber");
    cmds("u; wear glasses; get broom; examine panel; push second switch; d; remove glasses");
}));

task("drawbridge", ["dungeon"], || unseen(|| {
    skirt("Round Chamber");
    cmds("push painting; turn crank");
}));

// The note tells the name of the hellhound. The word opens the tower only once, so there is no way
// back in.
task("key", ["broom", "drawbridge"], || unseen(|| {
    skirt("Outside Cottage");
    cmds("alexis, heel; open door; in; get steel key; out");
}));

task("cat", ["key"], || unseen(|| {
    skirt("Rotary South");
    cmds("unlock door with steel key; in; wait; s; smash case with broom; examine sculpture");
    cmds("insert wishbringer in sculpture; knock on door");
}));

solve();
