// A Mind Forever Voyaging
//
// Each simulated year adds up the worth of its recorded evidence once per scene. Globals 190, 19,
// 82 and 137 must pass 10, 20, 40 and 14 for 2051, 2061, 2071 and 2081 before Perelman is shown
// the buffer. A recording depends on its year and place alone, so the player goes in and out of
// the years as the tasks ask for them.

story("81515840d2a3099f70fb78403dcba997f6d2d04e08cbe600be7e8603ff90582d");
player("#105");
// The quit after the closing credits, which only the end of the epilogue's skycab ride reaches.
win("pc=3603b");

/// Global 141 is set while a simulation runs. The prompt names a colour and a number of the
/// decoder, and one of the 32 codes in the table at global 83 answers it. The year follows from
/// Part II on.
fn simulate(year) {
    let suffix = if year == 2041 { "" } else { `; ${year}` };
    let answers = [];
    for index in 0..32 { answers.push(`${word(peek(83) + 2 * index)}${suffix}`); }
    cmd("enter simulation mode");
    if !choose(answers, || peek(141) == 1) { throw "no code was accepted"; }
}

/// Take a step in a year between two minutes of its day. Globals 171 and 64 are the simulated year
/// and clock. Curfew falls at 1260, so begin another day where the hour has passed.
fn visit(year, opens, closes, step) {
    if peek(141) == 1 && (peek(171) != year || peek(64) >= closes) { cmd("abort"); }
    if peek(141) == 0 { simulate(year); }
    wait_until(|| peek(64) >= opens);
    act(step);
}

/// Record a step. The buffer holds 90 minutes, and a full one stops recording.
fn film(step) {
    cmd("record on");
    act(step);
    cmd("record off");
}

fn film_at(place, step) {
    walk(place);
    film(step);
}

/// Record from the player's own flat.
fn film_home(step) {
    walk("Parkview Apartments");
    cmds("unlock door; w; unlock door; n");
    film(step);
    // A raid on the flat, which can come at any turn, closes the door.
    while room() != "Hall Near Your Apartment" { cmds("open door; s"); }
    cmds("e; e");
}

/// Spend more minutes than that in a year, which opens the next one. Global 203 is the table of
/// the minutes spent in each year.
fn stay(year, minutes) {
    while word(peek(203) + (year - 2041) / 5) <= minutes { visit(year, 0, 1190, "wait 60"); }
}

/// Read on when the story next stops for a key.
fn turn_pages() {
    wait_until(|| asks_key());
    while asks_key() { key("space"); }
}

key("space");
wait_until(|| holder("#59") == "PRISM.MESSAGES");

// Part I. The experts ask for nine recordings of 2041.
task("official", [], || visit(2041, 600, 960, || film_at("City Hall", "talk to official")));
task("court", [], || visit(2041, 0, 900, || film_at("Courthouse", "look")));
task("meal", [], || visit(2041, 0, 960, || film_at("Roy's Pagoda", "order soup")));
task("home life", [], || visit(2041, 0, 960, || film_home("look")));
task("newspaper", [], || visit(2041, 0, 960, || {
    walk("Bodanski Square");
    cmd("buy newspaper");
    film("read newspaper");
}));
task("movie", [], || visit(2041, 0, 960, || {
    walk("Cinema");
    cmd("buy ticket");
    film("watch movie");
}));
task("elder", [], || visit(2041, 0, 960, || {
    walk("Main & Church");
    cmds("n; w");
    wait_until(|| here("church elder"));
    film("talk to elder");
}));
task("power station", [], || visit(2041, 0, 960, || film_at("Power Station", "look")));
// The doors of the two tubecars are open while globals 20 and 81 are 1.
task("tube", [], || visit(2041, 0, 960, || {
    walk("Bodanski Square");
    cmd("d");
    wait_until(|| (peek(20) == 1 && here("red tubecar")) || (peek(81) == 1 && here("brown tubecar")));
    cmd("enter tubecar");
    film("wait");
    wait_until(|| !in_room("Tubecar"), "out");
}));

solve();

cmds("abort; peof");
turn_pages();

// Part II. On the first morning out of a simulation, message #309 calls for a test in Perelman's
// office and simulations stay closed until it is over. Global 207 is positive once the test begins.
on("test", || holder("#309") == "PRISM.MESSAGES", || {
    off("test");
    cmd("peof");
    wait_until(|| peek(207) > 0);
    while here("Dr. Grimwold") { cmd("yes"); }
});

task("window of 2051", [], || visit(2051, 0, 1100, || film_home("look through window")));
task("court of 2051", [], || visit(2051, 0, 900, || film_at("Courthouse", "look")));
task("official of 2051", [], || visit(2051, 600, 900, || film_at("City Hall", "talk to official")));
task("newspaper of 2051", [], || visit(2051, 0, 1100, || {
    walk("Bodanski Square");
    film("examine dispenser");
    cmd("buy newspaper");
    film("read newspaper");
}));
task("2061", [], || stay(2051, 300));
task("2071", ["2061"], || stay(2061, 400));
task("2081", ["2071"], || stay(2071, 600));

// The courthouse closes at 990.
let scenes = #{
    "2061": #{
        street: "Southway & River", "health center": "#50", school: "#165", airport: "Terminal",
        museum: "Museum Entrance", stadium: "Rockvil Stadium", court: "Courthouse", park: "#174",
    },
    "2071": #{
        court: "Courthouse", bank: "Bank", zoo: "Zoo", prison: "Rockvil Reformatory",
        stadium: "Rockvil Stadium", hall: "Huang Hall",
    },
};
for key in scenes.keys() {
    let year = key;
    for name in scenes[year].keys() {
        let place = scenes[year][name];
        task(`${name} of ${year}`, [year], || visit(parse_int(year), 0, 900, || film_at(place, "look")));
    }
}
task("banner of 2071", ["2071"], || visit(2071, 0, 900, || film_at("Zoo", "read banner")));
task("list of 2071", ["2071"], || visit(2071, 751, 900, || film_at("Main Library", "read list")));

solve();

if peek(141) == 1 { cmd("abort"); }
simulate(2081);
cmds("record on; s; peof");
wait_until(|| here("Dr. Perelman"));
cmd("show buffer to perelman");
turn_pages();

// Part III. Record the senator's threats, then stop the men who land on the roof. Global 216
// counts their steps. Fumes from the unvented sector knock them out. The feeder comes on line later.
cmd("peof");
wait_until(|| here("Senator Richard Ryder"));
film(|| wait_until(|| !here("Senator Richard Ryder")));
wait_until(|| peek(216) == 1);
cmd("enter interface mode");
key("n");
cmd("hvac controller, shut off ventilation in delta sector");
wait_until(|| holder("WNN Feeder") != "");
cmd("wnn feeder, transmit record buffer");
turn_pages();

// The epilogue. The simulation of 2091 needs no code and runs to the spaceport.
cmd("enter simulation mode");
wait_until(|| asks_key());
key("space");
