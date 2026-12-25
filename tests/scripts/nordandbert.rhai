// Nord and Bert Couldn't Make Head or Tail of It
//
// Eight stories open from the town's list. A story can be left at any time and taken up again where
// it stopped, so tasks of different stories mix freely. A task ends in its story's home room, where
// the player leaves all they carry.
//
// Each story is an object whose property 45 is its score and property 46 the score it can reach.
// Scoring the last point of a story ends it. The mayor's story opens when the other seven are over.

story("da4f072f7ba694b237cbc0969842919a53b79d4d7f1568c3b222483d3a1369ec");
player("#251");

/// Each story with the commands that open it and lead to its home room.
fn stories() {#{
    shop: ["#26", "shopping bizarre", "i'll write"],
    jack: ["#249", "jacks", ""],
    farm: ["#56", "farm", "barn"],
    cafe: ["#38", "eat my words", ""],
    comic: ["#162", "act the part", "living room"],
    manor: ["#133", "manor", "kremlin"],
    tale: ["#227", "shake a tower", ""],
    mayor: ["#279", "mayor", "lobby"],
}}

// The last command prints the honors the town pays and asks whether to start over.
win("pc=23420");
for story in stories().values() { win(`property:${story[0]}:45=${prop(story[0], 46)}`); }

/// Take a step that has to score some points in a story. A caller in it may add more.
fn earn(name, points, step) {
    let story = stories()[name][0];
    let goal = prop(story, 45) + points;
    act(step);
    if prop(story, 45) < goal { throw `${prop(story, 45)} points, not ${goal}`; }
}

/// Go to the home room of a story that has one. The player leaves the cafe from the kitchen once.
fn go_home(name) {
    if in_room("Kitchen") { cmd("out"); }
    let way = stories()[name][2];
    if way != "" { cmd(way); }
}

/// Open a story, take a step and leave from its home room.
fn visit(name, step) {
    cmd(stories()[name][1]);
    go_home(name);
    act(step);
    if room() != "Beginning" && !won() {
        go_home(name);
        cmd("beginning");
    }
}

/// Open a story, take things in its home room, score some points and leave.
fn scene(name, things, points, step) {
    visit(name, || {
        for thing in things { cmd("get " + thing); }
        earn(name, points, step);
    });
}

key("space");

task("freezer", [], || scene("shop", [], 2, "dessert; mousse; pie"));
task("sale", [], || scene("shop", [], 2, "misc; tax; sale; get tax; get sale"));
task("shelf", [], || scene("shop", [], 2, "claws; stationery"));
task("cent", [], || scene("shop", [], 2, "flower; smell flower; cent; get cent"));
task("lox", [], || scene("shop", [], 4, "misc; muscles; i'll write; quarts; get quart; lox; jam; get lox; open door"));
task("meats", [], || scene("shop", [], 2, "meets; mints; stake; get mint; get stake"));
task("brat", [], || scene("shop", [], 1, || {
    cmd("meets");
    wait_until(|| here("#86"));
    cmds("bratwurst; get sausage");
}));
// The aunts stay a few turns, and only the brat drives them out.
task("aunts", ["brat"], || scene("shop", ["sausage"], 3, "british; pudding; aunts; brat"));
task("murderer", ["meats"], || scene("shop", ["mint", "stake"], 2,
    "manicotti; give mint to murderer; kill murderer with stake"));
task("cellar", ["sale", "cent", "lox"], || scene("shop", ["lox", "sale", "tax", "cent"], 2,
    "cellar; seller; put lox on sale; buy lox"));

/// Take the Jack of all Traits, first from inside the house.
fn get_jack() {
    if in_room("Jackville") { cmd("in"); }
    cmd("get contraption");
}

task("rabbit", [], || scene("jack", [], 1, || { get_jack(); cmd("pull ball"); }));
task("frost", [], || scene("jack", [], 4, || {
    get_jack();
    cmds("wear sleeves; out; out; out; jack frost; remove jacket; turn crank; close box");
}));
task("mermaid", ["frost"], || scene("jack", [], 6, || {
    get_jack();
    cmds("in; turn switch; pull metal; cut line with knife; close knife; turn faucet; pull plug");
}));

task("old dog", [], || scene("farm", [], 1, "road; teach old dog new tricks; get stone"));
task("spilt milk", ["old dog"], || scene("farm", [], 1, "don't cry over spilt milk"));
task("hammer", [], || scene("farm", [], 1, "up; put nose to grindstone; get hammer; down"));
task("mountain", [], || scene("farm", [], 1, "field; make mountain out of molehill"));
task("birds", ["old dog", "mountain"], || scene("farm", ["stone"], 1, "field; kill two birds with one stone"));
task("needle", [], || scene("farm", [], 1, "field; look for needle in haystack"));
task("swords", ["hammer"], || scene("farm", ["hammer"], 1, "barnyard; hammer swords into plowshares"));
task("tail", [], || scene("farm", [], 1, "barnyard; hit broad side of barn; get tail"));
task("purse", ["needle"], || scene("farm", ["needle"], 1,
    "barnyard; get ear; make silk purse out of sow's ear; open purse; get penny"));
task("horse", [], || scene("farm", [], 3, "stable; look gift horse in the mouth; lead horse to water; make horse drink"));
task("oats", [], || scene("farm", [], 1, "stable; sow my wild oats"));
task("pig in a poke", ["horse", "purse"], || scene("farm", ["penny"], 4, || {
    cmds("road; put cart before horse; get in cart; market");
    cmds("upset applecart; pick peck of pickled peppers; buy pig in poke; get bag");
    cmds("get in cart; road; get out of cart");
}));
task("donkey", ["pig in a poke", "tail"], || scene("farm", ["tail", "needle"], 1, "stable; pin tail on donkey"));
task("cat", ["pig in a poke"], || scene("farm", ["bag"], 1, "let cat out of bag"));

task("bottle", [], || scene("manor", [], 2, || {
    cmds("pharmacy; open cabinet; get bottle; interior; put bottle on mantel; yes; chair; get chair");
}));
task("bomb", [], || scene("manor", [], 2, || {
    cmds("doldrums; get clock; pharmacy; get box; wind clock; put clock in box; close box; kremlin");
    cmd("open box");
}));
task("revolution", ["bottle", "bomb"], || scene("manor", ["clock"], 3, || {
    cmds("stand on chair; open safe with key; open safe; get revolution; get off chair; attic; revolve attic");
}));

task("girl", [], || scene("tale", [], 2, "pretty girl; dine on the shore; can of peas"));
task("pearl", ["girl"], || scene("tale", [], 1, "shore; take off my shoes"));
task("fox", ["girl"], || scene("tale", ["peas"], 2, "shore; feed peas to rocks; red fox"));
task("hair", ["fox"], || scene("tale", [], 1, "shore; hair raising"));
task("shepherd", ["hair"], || scene("tale", [], 3,
    "shore; dear old queen; loving shepherd; read between the lines; follow your shepherd"));
task("hat", ["shepherd"], || scene("tale", [], 2, "factory; pull rabbit out of hat"));
task("bicycle", ["shepherd"], || scene("tale", [], 2,
    "factory; get book; riddle while foam burns; get icicle; well-oiled bicycle"));
task("old self", ["shepherd"], || scene("tale", [], 2, "stock room; old self; make small talk with old self"));

/// Ride to the clearing on the way the old self told.
fn ride_out() { cmds("factory; get bicycle; stock room; ride bicycle; clearing; get off bicycle"); }

// The louse turns back into a house when the player leaves the story, so the way from the clearing
// to the cloud is one trip. The hat carries it to the giant.
task("giant", ["bicycle", "old self", "hat"], || scene("tale", [], 9, || {
    ride_out();
    cmds("head louse; get bicycle; ride bicycle; factory; get off bicycle; get hat; wear hat");
    cmds("stock room; clean giant; beanstalk; square meal; crushing blow; up; remove hat");
    cmds("give hat to giant; lead house; bed sheets; tie sheets; down");
    cmds("show me to a seat; get all; give crushing blow to giant; stock room; factory");
}));
task("door", ["pearl", "giant"], || scene("tale", [], 2, || {
    cmds("shore; get key; get pearl; factory; get meal");
    ride_out();
    cmds("pretty girl; give square meal to girl; gritty pearl; get pearl; unlock door with key");
}));

// The waitress counts insults in global 105 and serves the next dish at each count, whatever the
// insult was. These need nothing. A task that waits for a dish gives the insults still open.
let insults = #{
    umbrage: "take umbrage with waitress",
    wool: "pull wool over her eyes",
    chip: "knock chip off her shoulder",
    dander: "get her dander up",
    spleen: "vent spleen on waitress",
    "evil eye": "give waitress evil eye",
    "jaundiced eye": "look at waitress with jaundiced eye",
    tables: "turn tables on waitress; stand up",
    ceiling: "up; hit ceiling; down",
    carpet: "up; call waitress on carpet; down",
    "riot act": "up; read waitress riot act; down",
    coals: "up; get rake; rake waitress over coals; down",
    desserts: "up; get desserts; give waitress her just desserts; down",
};
let insult = |name| if name in insults { earn("cafe", 1, insults.remove(name)); };
let insult_until = |condition| wait_until(condition, || insult.call(insults.keys()[0]));
let served = |count| insult_until.call(|| peek(105) >= count);

for key in insults.keys() {
    let name = key;
    task(name, [], || visit("cafe", || insult.call(name)));
}
task("humble pie", [], || visit("cafe", || {
    served.call(2);
    earn("cafe", 1, "eat humble pie");
}));
task("comeuppance", ["wool"], || scene("cafe", [], 1, "get sign; give waitress comeuppance"));
task("pride", [], || visit("cafe", || {
    served.call(4);
    earn("cafe", 1, "swallow my pride");
}));
task("advice", [], || visit("cafe", || {
    served.call(6);
    earn("cafe", 1, "shake salt shaker; open cookie; take advice with grain of salt");
}));
task("shrift", [], || visit("cafe", || {
    served.call(6);
    earn("cafe", 1, "get tablecloth; give waitress short shrift");
}));
task("crow", [], || visit("cafe", || {
    served.call(7);
    earn("cafe", 1, "eat crow; get down to nitty-gritty");
}));
task("white flag", [], || visit("cafe", || {
    served.call(8);
    earn("cafe", 1, "get napkin; wave white flag");
}));
task("cheek", [], || visit("cafe", || {
    served.call(9);
    earn("cafe", 1, "turn other cheek");
}));
task("olive branch", [], || scene("cafe", [], 1, "up; get olive branch; give waitress olive branch; down"));

// The waitress lets only a player with 12 points into the kitchen.
task("blood", [], || visit("cafe", || {
    insult_until.call(|| prop("#38", 45) >= 12);
    earn("cafe", 1, "kitchen; clean blood with cape");
    wait_until(|| here("cook's goose"));
    cmd("out");
}));
task("axe", ["blood"], || scene("cafe", ["hatchet"], 1, "kitchen; grind axe; out"));
task("goose", ["blood"], || scene("cafe", [], 1, "kitchen; cook his goose; out"));
task("goat", ["blood"], || scene("cafe", [], 1, "kitchen; get his goat; out"));
task("laughing stock", ["blood"], || scene("cafe", [], 1, "kitchen; make cook laughing stock; out"));
// The cape works on a cook who is hot already. Then he does not let the player out.
task("ox", ["axe", "goose", "goat", "laughing stock"], || scene("cafe", ["hatchet", "cape"], 4, || {
    cmds("kitchen; wave cape; jump from frying pan into fire; leave cook to his own devices");
    cmds("get hatchet; gore ox");
}));

// Bob settles down before the player can leave. Global 36 is 1 when a caller knocks: his sister once
// the whoopee cushion and the hot foot have made the crowd laugh, and he himself from the bathroom.
task("bob", [], || scene("comic", [], 1, || {
    cmds("who's there; bob who");
    wait_until(|| peek(36) == 0);
    on("knock", || peek(36) == 1, || {
        cmds("who's there; gorilla who");
        wait_until(|| peek(36) == 1);
        cmds("who's there; dwayne who");
    });
}));
// Global 125 names the reply a joke waits for, and 43 is the backstroke. Then Bob gets more food.
task("whoopee cushion", ["bob"], || scene("comic", [], 2, || {
    cmds("kitchen; get bottle; blow into bottle; living room");
    wait_until(|| peek(125) == 43);
    cmd("backstroke");
    wait_until(|| holder("your brother-in-law Bob") == "Kitchen");
    cmd("put bottle under cushion");
}));
task("shock", ["bob"], || scene("comic", [], 1,
    "kitchen; get gloves; wear gloves; living room; get cord; touch cord to bob"));
task("hot foot", ["bob"], || scene("comic", [], 1, "get match; light match; put match in hole"));
task("sponge", ["bob"], || scene("comic", [], 1, "examine sponge"));
task("lobotomy", ["bob"], || scene("comic", [], 1,
    "kitchen; get knife; living room; give bob frontal lobotomy"));
task("lamp shade", ["bob"], || scene("comic", [], 1, "get shade; wear shade"));

solve();

// The mayor's story opens when the other seven are over.
task("horn", [], || scene("mayor", [], 1, "square; take possession of horn"));
task("bush", [], || scene("mayor", [], 1, "square; beat around bush"));
task("beer", [], || scene("mayor", [], 1, "take beer under false pretenses"));
task("jar", [], || scene("mayor", [], 1, "ajar"));
task("duck", [], || scene("mayor", [], 1, "bathroom; take lame duck"));
task("trumpet", ["horn", "duck"], || scene("mayor", ["horn"], 1, "bathroom; toot my own horn"));
// The six-pack is the deep six.
task("skeleton", ["beer", "jar"], || scene("mayor", ["beer"], 2,
    "bathroom; get comb; search closet with fine-tooth comb; get skeleton; give skeleton deep six"));
task("bath", ["trumpet", "skeleton"], || scene("mayor", [], 1,
    "bathroom; throw baby out with bathwater; get linen; get disguise"));
// No one can carry an open blessing into the town house.
task("disguise", ["bush", "bath"], || scene("mayor", ["disguise"], 1,
    "square; get blessing; put blessing in disguise"));
task("linen", ["bath"], || scene("mayor", ["linen"], 1, "square; air dirty linen"));
task("blessing", ["disguise"], || scene("mayor", ["disguise"], 1, "give blessing to mayor"));
task("decree", ["blessing", "linen"], || scene("mayor", [], 1, "give decree to mayor"));
task("laurels", ["decree"], || scene("mayor", [], 1, "square; get laurel; rest on laurels"));

solve();
