// Nord and Bert Couldn't Make Head or Tail of It
//
// Each story is an object whose property 45 is its score and property 46 the score it can reach.
// Scoring the last point of a story ends it and sets its attribute 9. The mayor's story opens
// when the other seven have that attribute.

story("da4f072f7ba694b237cbc0969842919a53b79d4d7f1568c3b222483d3a1369ec");
player("#251");

let stories = [
    ["#26", [
        "shopping bizarre; mousse; pie",
        "misc; tax; sale; muscles; get tax; get sale",
        "i'll write; flower; claws; stationery; quarts; get quart; lox; jam; get lox",
        "smell flower; cent; get cent; open door; meets",
        || wait_until(|| here("#86")),
        "bratwurst; get sausage; mints; stake; get mint; get stake",
        "british; pudding; aunts; brat",
        "manicotti; give mint to murderer; kill murderer with stake",
        "cellar; seller; put lox on sale; buy lox",
    ]],
    ["#249", [
        "jacks; in; get contraption; pull ball; wear sleeves",
        "out; out; out; jack frost; remove jacket; turn crank; close box",
        "in; turn switch; pull metal; cut line with knife; close knife; turn faucet; pull plug",
    ]],
    ["#56", [
        "farm; teach old dog new tricks; get stone",
        "barn; don't cry over spilt milk; up; put nose to grindstone; get hammer; down",
        "field; make mountain out of molehill; kill two birds with one stone; look for needle in haystack",
        "barnyard; hammer swords into plowshares; hit broad side of barn; get tail; get ear",
        "make silk purse out of sow's ear; open purse; get penny",
        "stable; look gift horse in the mouth; lead horse to water; make horse drink; sow my wild oats",
        "road; put cart before horse; get in cart; market",
        "upset applecart; pick peck of pickled peppers; buy pig in poke; get bag",
        "get in cart; road; get out of cart; stable; pin tail on donkey; barn; let cat out of bag",
    ]],
    ["#38", [
        "eat my words; take umbrage with waitress; get hatchet; pull wool over her eyes",
        "eat humble pie; get sign; give waitress comeuppance; knock chip off her shoulder",
        "get her dander up; swallow my pride; turn tables on waitress; shake salt shaker",
        "open cookie; take advice with grain of salt; eat crow; get down to nitty-gritty",
        "get napkin; wave white flag; vent spleen on waitress; give waitress evil eye",
        "look at waitress with jaundiced eye; turn other cheek; get tablecloth",
        "give waitress short shrift; stand up; up; hit ceiling; call waitress on carpet",
        "get rake; get olive branch; get desserts; read sign; read waitress riot act",
        "rake waitress over coals; give waitress her just desserts; give waitress olive branch",
        "down; kitchen; clean blood with cape; grind axe; cook his goose; get his goat",
        "make cook laughing stock; wave cape; jump from frying pan into fire",
        "leave cook to his own devices; get hatchet; gore ox",
    ]],
    // Global 36 is the step of a caller at the door, 0 when none is due and 1 when one knocks.
    // Global 125 names the reply a joke waits for, and 43 is the backstroke.
    ["#162", [
        "act the part; who's there; bob who",
        || wait_until(|| peek(36) == 0),
        "kitchen; get all; wear gloves; blow into bottle; living room",
        || wait_until(|| peek(125) == 43),
        "backstroke",
        || wait_until(|| holder("your brother-in-law Bob") == "Kitchen"),
        "put bottle under cushion; get cord; touch cord to bob; get match; light match",
        "put match in hole; examine sponge; bob; give bob frontal lobotomy; get shade; wear shade",
        || wait_until(|| peek(36) == 1),
        "who's there; gorilla who",
        || wait_until(|| peek(36) == 1),
        "who's there; dwayne who",
    ]],
    ["#133", [
        "manor; pharmacy; open cabinet; get bottle",
        "interior; put bottle on mantel; yes; chair; get chair; kremlin; drop chair",
        "doldrums; get clock; pharmacy; get box; wind clock; put clock in box; close box",
        "kremlin; open box; get clock; stand on chair; open safe with key; open safe",
        "get revolution; get off chair; attic; revolve attic",
    ]],
    ["#227", [
        "shake a tower; head louse; pretty girl; dine on the shore; can of peas; get all",
        "take off my shoes; feed peas to rocks; red fox; hair raising; dear old queen",
        "loving shepherd; read between the lines; follow your shepherd",
        "pull rabbit out of hat; get hat; wear hat; get book; riddle while foam burns",
        "get icicle; well-oiled bicycle; stock room; clean giant; beanstalk; square meal",
        "crushing blow; drop all but hat; up; remove hat; give hat to giant; lead house",
        "bed sheets; tie sheets; down; show me to a seat; get all; give crushing blow to giant",
        "stock room; old self; make small talk; get bicycle; ride bicycle; clearing",
        "get off bicycle; pretty girl; give square meal to girl; gritty pearl; get pearl",
        "unlock door with key",
    ]],
    ["#279", [
        "mayor; take possession of horn; beat around bush; drop blessing; get laurel",
        "lobby; take beer under false pretenses; ajar",
        "bathroom; take lame duck; toot my own horn; get comb; search closet with fine-tooth comb",
        "get skeleton; give skeleton deep six; throw baby out with bathwater; get linen; get disguise",
        "down; square; get blessing; put blessing in disguise; air dirty linen",
        "lobby; give blessing to mayor; give decree to mayor; square; rest on laurels",
    ]],
];

// The last command prints the honors the town pays and asks whether to start over.
win("pc=23420");
for story in stories { win(`property:${story[0]}:45=${prop(story[0], 46)}`); }

key("space");
for story in stories {
    for step in story[1] { act(step); }
    if prop(story[0], 45) != prop(story[0], 46) { throw `${story[0]} is missing points`; }
}
