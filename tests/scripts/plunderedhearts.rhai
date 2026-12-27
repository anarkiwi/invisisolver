// Plundered Hearts

story("3ca0810d1132de6fcd41ecb2c616f5f60c029ee1264e8757fcc274972af069b2");
player("#192");
win("pc=1cc3e");
win("global:1=25");
lose(|| holds("prompt=78e9") && !won());

// The first ship is a scene of its own, and so are the days on the second.
cmds("z; stand up; z; z; get coffer; z; hit crulley with coffer; z; z; read missive; yes; z");
cmds("z; stand up");
wait_until(|| !here("captain jamison"));

// The captain takes a boy in the cupboard's clothes for his own and hands over the coffer.
task("clothes", [], || {
    at("Landing", ["open cupboard; in; get clothes; remove frock; tear it; wear breeches; wear shirt; out"]);
    wait_until(|| carry("coffer"));
    cmds("open coffer; get invitation");
});

// The crew quarters lie beyond the hold, which has a way up to the deck too.
task("bottle", [], || {
    if room() in ["Poop", "Main Deck", "Forecastle", "Galley"] { at("Main Deck", ["open hatch; d"]); }
    fetch("leather bottle", "bottle");
});

// The door to the deck is barred, so the way up is by the window.
task("deck", ["clothes"], || {
    at("Captain's Quarters", ["smash window with coffer; s; climb rope"]);
    wait_until(|| in_room("Poop"), "u");
});

task("fire", ["deck"], || {
    at("Main Deck", ["dip rag in water; open hatch; d"]);
    cmds("throw rag at fire; u");
});
task("anchor", ["deck"], || at("Forecastle", ["raise lever"]));
task("dagger", ["deck"], || fetch("dagger", "dagger"));

task("cask", ["bottle", "fire", "anchor", "dagger"], || {
    at("Quarterdeck", ["sit in cask"]);
    wait_until(|| in_room("Lagoon"), "cut line with dagger");
    cmd("get pork");
    wait_until(|| in_room("Shallows"));
    cmds("get out of cask; w");
});
solve();

task("garter", [], || {
    at("Kitchen", ["z; get garter; w"]);
});

// Nobody lets a lady wander about outside.
task("gown", ["garter"], || {
    walk("Clearing");
    cmds("u; remove clothes; get gown; wear it");
});

// The butler keeps guests out of the private hall, but there is a way under a table.
task("ball", ["gown"], || {
    at("Foyer", ["show invitation to butler; s"]);
    wait_until(|| !here("captain jamison"));
    cmds("e; n");
});

task("library", ["ball"], || at("Library", ["get treatise; get hat; press island; n"]));
task("key", ["library"], || fetch("large key", "key"));
task("horn", ["library"], || {
    if in_room("Library") { cmds("open portrait; n"); }
    fetch("powder horn", "horn");
});
task("crocodile", ["library"], || {
    at("Anteroom", ["put laudanum on pork; give pork to crocodile; z; z"]);
});
task("papa", ["key", "crocodile"], || {
    at("Dungeon", ["w; unlock door with key; open it; n; give garter to papa"]);
    cmds("s; e; n; n; u; s");
});
// From here on Lafond and the captain set the pace.
task("lafond", ["papa", "horn"], || {
    if !in_room("Library") { walk("Stairwell"); cmd("s"); }
    walk("Ballroom");
    wait_until(|| !within("butler", "Foyer"));
    walk("Foyer");
    cmds("u; e; open door; n; drink wine; pour wine in green goblet; pour wine in blue goblet");
    cmds("put laudanum in blue goblet; get spices; blow spices at lafond");
});

// The light from the window calls the crew.
task("signal", ["lafond"], || cmds("get tray; wave it in moonlight"));

task("butler", ["signal"], || {
    cmds("s; give blue goblet to butler; z; z; z; z; s");
});

task("falcon", ["butler"], || {
    walk("Library");
    cmds("open portrait; n");
    walk("Dungeon");
    cmds("get rapier; attack crulley; again; wake falcon with salts; unlock chain with brooch");
});

task("duel", ["falcon"], || {
    walk("Stairwell");
    cmd("s");
    walk("Foyer");
    cmds("u; e; s; untie rope; climb down rope; get all; s; s; s");
    cmds("z; z; yes; get pistol; load it; shoot crulley");
});

solve();
