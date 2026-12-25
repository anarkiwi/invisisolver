// A Mind Forever Voyaging
//
// Each simulated year adds up the worth of its recorded evidence once per scene. Globals 190, 19,
// 82 and 137 must pass 10, 20, 40 and 14 for 2051, 2061, 2071 and 2081 before Perelman is shown
// the buffer.

story("81515840d2a3099f70fb78403dcba997f6d2d04e08cbe600be7e8603ff90582d");
player("#105");
// The quit after the closing credits, which only the end of the epilogue's skycab ride reaches.
win("pc=3603b");

/// Global 141 is set while a simulation runs. The prompt names a colour and a number of the
/// decoder, and one of the 32 codes in the table at global 83 answers it. The year follows from
/// Part II on.
fn simulate(year) {
    let answers = [];
    for index in 0..32 { answers.push(`${word(peek(83) + 2 * index)}${year}`); }
    cmd("enter simulation mode");
    if !choose(answers, || peek(141) == 1) { throw "no code was accepted"; }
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

/// Buildings open at their own minute of global 64.
fn film_from(minute, place, step) {
    wait_until(|| peek(64) >= minute);
    film_at(place, step);
}

/// Spend minutes in the simulation of a year, which opens the next one. Global 64 is its clock.
/// Curfew falls at 1260, so begin another day before that.
fn stay(year, minutes) {
    while minutes > 0 {
        if peek(64) > 1190 { cmd("abort"); }
        if peek(141) == 0 { simulate(year); }
        let before = peek(64);
        cmd("wait 60");
        minutes -= peek(64) - before;
    }
}

/// Open the doors to the lobby and to the apartment.
fn go_home() {
    walk("Parkview Apartments");
    cmds("unlock door; w; unlock door; n");
}

/// A raid on the flat, which can come at any turn, closes the door.
fn leave_home() {
    while room() != "Hall Near Your Apartment" { cmds("open door; s"); }
    cmds("e; e");
}

/// The doors of the two tubecars are open while globals 20 and 81 are 1.
fn ride() {
    walk("Bodanski Square");
    cmd("d");
    wait_until(|| (peek(20) == 1 && here("red tubecar")) || (peek(81) == 1 && here("brown tubecar")));
    cmd("enter tubecar");
    film("wait");
}

key("space");
// Part I. The experts ask for nine recordings of 2041.
wait_until(|| holder("#59") == "PRISM.MESSAGES");
simulate("");
film_from(600, "City Hall", "talk to official");
film_at("Courthouse", "look");
film_at("Roy's Pagoda", "order soup");
go_home();
film("look");
leave_home();
walk("Bodanski Square");
cmd("buy newspaper");
film("read newspaper");
walk("Cinema");
cmd("buy ticket");
film("watch movie");
walk("Main & Church");
cmds("n; w");
wait_until(|| here("church elder"));
film("talk to elder");
film_at("Power Station", "look");
ride();
cmds("abort; peof");
wait_until(|| asks_key());
while asks_key() { key("space"); }

// On the first morning out of a simulation, message #309 calls for a test in Perelman's office
// and simulations stay closed until it is over. Global 207 is positive once the test begins.
on("test", || holder("#309") == "PRISM.MESSAGES", || {
    off("test");
    cmd("peof");
    wait_until(|| peek(207) > 0);
    while here("Dr. Grimwold") { cmd("yes"); }
});

simulate("; 2051");
let start = peek(64);
go_home();
film("look through window");
leave_home();
film_at("Courthouse", "look");
film_from(600, "City Hall", "talk to official");
walk("Bodanski Square");
film("examine dispenser");
cmd("buy newspaper");
film("read newspaper");
stay("; 2051", start + 301 - peek(64));
cmd("abort");

simulate("; 2061");
start = peek(64);
film("look");
// The health center, the high school and Kennedy Park have no object names.
for place in ["#50", "#165", "Terminal", "Museum Entrance", "Rockvil Stadium", "Courthouse", "#174"] {
    film_at(place, "look");
}
stay("; 2061", start + 401 - peek(64));
cmd("abort");

simulate("; 2071");
start = peek(64);
// The courthouse and the library close at 990.
film_at("Courthouse", "look");
film_from(751, "Main Library", "read list");
film_at("Bank", "look");
for place in ["Zoo", "Rockvil Reformatory", "Rockvil Stadium", "Huang Hall"] {
    film_at(place, "look");
    if place == "Zoo" { film("read banner"); }
}
stay("; 2071", start + 601 - peek(64));
cmd("abort");

simulate("; 2081");
cmds("record on; s; peof");
wait_until(|| here("Dr. Perelman"));
cmd("show buffer to perelman");
wait_until(|| asks_key());
while asks_key() { key("space"); }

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
wait_until(|| asks_key());
while asks_key() { key("space"); }

// The epilogue. The simulation of 2091 needs no code and runs to the spaceport.
cmd("enter simulation mode");
wait_until(|| asks_key());
key("space");
