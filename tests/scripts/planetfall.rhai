// Planetfall
//
// Tasks before the shuttle leave what the ride needs in the Elevator Lobby and carry only the
// survival kit. Hunger and sleep limit how long a task may take, wherever it stands in the order.
// The illness gains a level every night and one more in Lawanda. It kills at level nine, but every
// level also takes away strength to carry things.

story("fb6023561fd4a15aba5d921fc9213bacc2d99c513927a96aaa96e03ea86d9ca6");
player("#236");
win("pc=1327e");
lose(|| holds("prompt=c084") && !won());

/// Colours of goo left in the kit.
fn goos() { ["red", "green", "brown"].filter(|colour| within(`blob of ${colour} goo`, "survival kit")) }

/// Global 188 is the level of hunger. The game refuses food at level zero and kills at level five.
fn keep_fed() {
    on("hunger", || peek(188) > 0 && carry("survival kit") && !goos().is_empty(), eat);
    on("thirst", || peek(188) > 0 && carry("canteen") && filled(), drink);
}

fn eat() { cmds(`open kit; eat ${goos()[0]} goo`); }
fn filled() { within("quantity of protein-rich liquid", "canteen") }
fn drink() { cmds("open canteen; drink liquid; drop canteen"); }

/// Fill the canteen at the machine in the kitchen and leave it with the card in the Mess Hall.
fn fill_canteen() {
    walk("Mess Hall");
    cmds("get canteen; get kitchen card; slide kitchen card through slot; S");
    cmds("open canteen; put canteen in niche; press button; get canteen; close canteen; N");
    cmds("drop canteen; drop kitchen card");
}

/// Whether the shuttle has left. Lawanda has no food, and its beds are deadly.
fn away() { within("shuttle access card", "Lawanda Platform") }

/// The level that ends a task. The second still leaves time to get to the Mess Hall or the dormitory.
fn limit() { if away() || carry("canteen") { 4 } else { 2 } }

/// Have a meal, which the game allows only to the hungry.
fn meal() {
    off("hunger");
    off("thirst");
    if goos().is_empty() {
        if away() { throw "no food"; }
        walk("Mess Hall");
        wait_until(|| peek(188) > 0);
        cmds("get canteen; open canteen; drink liquid");
        fill_canteen();
    } else {
        fetch("survival kit", "kit");
        wait_until(|| peek(188) > 0);
        eat();
    }
    keep_fed();
}

upkeep("food", || peek(188) >= limit(), meal);

// Global 190 is the level of tiredness. At level five the player drops where he stands, and beasts
// may find him. Whoever goes to bed hungry wakes up starving. Global 130 is the day.
upkeep("sleep", || peek(190) >= limit(), || {
    if away() { throw "no bed"; }
    wait_until(|| peek(190) > 0, || if peek(188) > 0 { meal() } else { cmd("wait") });
    walk("Dorm C");
    if peek(188) > 0 {
        meal();
        walk("Dorm C");
    }
    let day = peek(130);
    cmd("lie down");
    wait_until(|| peek(130) > day);
    cmds("stand up; get kit");
});

/// Leave everything but the kit in the lobby.
fn stow(words) {
    walk("Elevator Lobby");
    for word in words { cmd("drop " + word); }
}

/// Wait for the elevator that a button calls or sends off.
fn elevator(door, commands) {
    cmds(commands);
    wait_until(|| flag(door, 11));
}

fn ride_upper(way) {
    elevator("blue door", `N; slide upper card through slot; press ${way} button`);
    cmd("S");
}

/// Go up to the Comm Room, do something there and come back.
fn visit_tower(step) {
    walk("Elevator Lobby");
    elevator("blue door", "press blue button");
    ride_upper("up");
    walk("Comm Room");
    act(step);
    cmd("SW");
    ride_upper("down");
}

task("landing", [], || {
    wait_until(|| flag("escape pod bulkhead", 11));
    cmds("W; get in web");
    wait_until(|| here("survival kit"));
    cmds("get out of web; get kit; open door; out");
    wait_until(|| in_room("Crag"), "U");
    keep_fed();
});

task("key", ["landing"], || {
    walk("Tool Room");
    cmd("get bar");
    walk("Admin Corridor South");
    must("hold bar over crevice; drop bar", || carry("key"));
});

// The ladder is too heavy to carry along with the kit.
task("ladder", ["key"], || {
    walk("Mess Corridor");
    cmds("unlock padlock with key; remove padlock; drop padlock; drop kit; open door; N");
    must("drop key; drop brush; get ladder", || carry("ladder"));
    walk("Admin Corridor");
    cmds("drop ladder; extend ladder; put ladder across rift");
    fetch("survival kit", "kit");
});

task("cards", ["ladder"], || {
    walk("Small Office");
    must("open desk; get kitchen card and upper card; W; open desk; get shuttle card",
        || carry("shuttle access card"));
    stow(["upper card", "shuttle card"]);
    off("thirst");
    fill_canteen();
    keep_fed();
});

task("floyd", ["landing"], || {
    walk("Robot Shop");
    cmds("open floyd; get lower card; turn on floyd");
    stow(["lower card"]);
});

// Global 94 is the colour of the fluid that the communications system asks for, and 10 once it
// works. It asks after the first visit.
task("communications", ["cards"], || {
    fetch("upper elevator access card", "upper card");
    visit_tower("look");
    fetch("glass flask", "flask");
    while peek(94) != 10 {
        walk("Machine Shop");
        cmd("put flask under spout");
        cmd(`press ${["red", "blue", "green", "yellow", "gray", "brown", "black"][peek(94) - 1]} button`);
        cmd("get flask");
        visit_tower("pour fluid in hole");
    }
    stow(["flask", "upper card"]);
});

task("bedistor", ["landing"], || {
    walk("Storage East");
    must("get good bedistor", || carry("good ninety-ohm bedistor"));
    stow(["good bedistor"]);
});

task("pliers", ["landing"], || {
    fetch("pair of wide-nosed pliers", "pliers");
    stow(["pliers"]);
});

// Global 199 counts the turns of the ride. Braking has to be on time, without a meal in between.
// Floyd is #110. No bed or food waits in Lawanda.
task("shuttle", ["floyd", "communications", "bedistor", "pliers"], || {
    off("hunger");
    off("thirst");
    fetch("canteen");
    walk("Elevator Lobby");
    cmds("drop kit; get shuttle card; get lower card; get good bedistor");
    must("get pliers", || ["canteen", "shuttle access card", "lower elevator access card",
        "good ninety-ohm bedistor", "pair of wide-nosed pliers"].all(|item| carry(item)));
    elevator("red door", "press red button");
    elevator("red door", "S; slide lower card through slot; press down button");
    cmds("N; drop lower card");
    walk("Kalamontee Platform");
    wait_until(|| here("#110"));
    cmds("S; E; slide shuttle card through slot; press lever");
    wait_until(|| peek(199) >= 11);
    cmds("pull lever; pull lever");
    wait_until(|| flag("#203", 11));
    keep_fed();
    cmds("W; N; drop shuttle card");
    wait_until(|| here("#110"));
    walk("Fork");
    cmds("drop good bedistor; drop pliers");
});

task("defense", ["shuttle"], || {
    walk("Repair Room");
    while !carry("shiny seventeen-centimeter fromitz board") {
        if here("#110") {
            cmds("tell Floyd to go north; tell Floyd to get shiny board; get shiny board");
        } else {
            cmd("wait");
        }
    }
    walk("Planetary Defense");
    cmds("open panel; remove second board; drop fried board; insert shiny board in panel");
});

task("course", ["shuttle"], || {
    fetch("good ninety-ohm bedistor", "good bedistor");
    fetch("pair of wide-nosed pliers", "pliers");
    walk("Course Control");
    cmds("open cube; remove fused bedistor with pliers; drop fused bedistor; drop pliers");
    cmd("insert good bedistor in cube");
});

// Every booth waits only a moment for its button, too short for a drink. Global 186 is the level of
// the illness. From the third on the laser is too heavy without medicine.
task("laser", ["shuttle"], || {
    off("thirst");
    if peek(186) > 2 {
        walk("Infirmary");
        cmds("get bottle; open bottle; drink medicine; drop bottle");
    }
    walk("Lab Storage");
    cmds("open lab uniform; get teleportation card and battery");
    walk("Booth 3");
    cmds("slide teleportation card through slot; press 2");
    walk("Tool Room");
    cmds("remove old battery; drop old battery; insert new battery in laser");
    must("get laser", || carry("laser"));
    walk("Booth 2");
    must("slide teleportation card through slot; press 3", || in_room("Booth 3"));
    keep_fed();
});

// Floyd gives his life for the card, and the complex awakes behind the player. Only between
// the two is there time for a drink.
task("computer", ["defense", "course", "laser"], || {
    walk("Computer Room");
    wait_until(|| here("#110"));
    cmd("wait");
    walk("Main Lab");
    off("thirst");
    cmds("open bio-lock door; SE; E");
    wait_until(|| here("#110"));
    cmds("look through window; wait; open door; close door; wait; open door; close door");
    cmds("get miniaturization card; W; open door; W");
    keep_fed();
    cmds("SW; examine output; S");
    off("thirst");
    cmds("slide miniaturization card through slot; type 384; E; N; N; turn dial to 1");
    cmd("look into relay");
    wait_until(|| !within("speck", "micro-relay"), "burn speck");
    wait_until(|| peek(12) >= 10, "fire laser");
    cmds("S; throw laser into void; S; W; N; open desk; get mask; wear mask");
    cmds("press emergency button; open door; W; open lab door; W; W; open door; W; W; W; S; S");
    cmd("press button");
    wait_until(|| won(), "wait; N");
});

solve();
