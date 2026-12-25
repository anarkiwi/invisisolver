// Suspended
//
// Six robots work at the same time, and a robot told to go somewhere keeps walking while others
// take orders. The best ending is ranking 1, global 187. Global 166 counts casualties in thousands.
// They stop growing once the weather is calm, until the tremor at cycle 75.
// Acid leaks into the Cavernous Room from the tremor at cycle 15. It kills a robot some cycles
// after it walks through, so each has time for one job on the other side.

story("7deefcd1e4f335dfd7b446f0d6a1dd7e8cd40d71f135fe7c5b788ecbd4749b19");
win("pc=bc0c");
win("global:187=1");
win("global:166=8");
lose(|| ended() && !won());

/// Wait until a robot is in a room. A look takes one cycle and a wait three.
fn arrive(robot, place) {
    wait_until(|| within(robot, place), "look");
}

// Each robot's name also belongs to a second object, so these are numbers.
let auda = "#149";
let iris = "#158";
let poet = "#146";
let sensa = "#152";
let waldo = "#155";

// Poet and Sensa have by far the longest ways, so they get each order as soon as they can follow it,
// whatever the others do. Poet calms the weather and shows Iris a sign with a camera. Sensa cuts a
// cable for one channel with a tool from a high shelf. Only the ramp leads up to the north and down
// again, and Poet has to get there before Sensa takes it along.

/// List orders with the robot and the room each has to wait for.
fn errands(ways) {
    let list = [];
    for way in ways {
        for order in way[2].split("; ") { list.push([way[0], way[1], order]); }
    }
    list
}

fn ready(list) { !list.is_empty() && within(list[0][0], list[0][1]) }

let poet_errands = errands([
    [poet, "Central Chamber", "whiz, go to secondary channel; poet, go to weather control"],
    [poet, "Weather Control Area", "poet, turn second dial to 100; poet, go to sloping corridor"],
    [poet, "Hallway End", "poet, get in car"],
    [poet, "vehicle", "poet, get out of car"],
    [poet, "Vehicle Debarkation Area", "poet, go to biology lab"],
    [poet, "Biological Laboratory", "poet, take camera; poet, go to vehicle debarkation"],
    [poet, "Vehicle Debarkation Area", "poet, get in car"],
    [poet, "vehicle", "poet, get out of car"],
    [poet, "Primary Channel", "poet, plug tv1 in; poet, aim tv1 at sign"],
]);
let sensa_errands = errands([
    [sensa, "Central Chamber", "auda, go to sloping corridor; sensa, go to sub supply room"],
    [sensa, "Sub Supply Room", "sensa, take ramp; sensa, go to hallway junction"],
    [sensa, "Hallway Junction", "sensa, put ramp at dropoff"],
    [poet, "Sloping Corridor", "poet, go to hallway end"],
    [sensa, "Hallway Junction", "sensa, go north"],
    [sensa, "Sloping Corridor", "sensa, take ramp; sensa, go to small supply"],
    [sensa, "Small Supply Room", "sensa, put ramp at holder; sensa, get on ramp; sensa, take cutter"],
    [sensa, "Small Supply Room", "sensa, get off ramp; sensa, take ramp; sensa, go to sloping corridor"],
    [sensa, "Sloping Corridor", "sensa, put ramp at dropoff; auda, go to gamma repair; sensa, go to gamma repair"],
    [poet, "Hallway End", "poet, go to primary channel"],
    [sensa, "Gamma Repair", "sensa, examine object; sensa, turn flowswitch"],
    [auda, "Gamma Repair", "both sensa and auda, move fred"],
    [sensa, "Gamma Repair", "sensa, cut cable with cutter; sensa, take cable; sensa, go to primary channel"],
    [sensa, "Primary Channel", "sensa, replace four-inch cable with twelve-inch cable"],
]);
on("errands", || ready(poet_errands) || ready(sensa_errands), || {
    while ready(poet_errands) || ready(sensa_errands) {
        cmd(if ready(poet_errands) { poet_errands.shift()[2] } else { sensa_errands.shift()[2] });
    }
});

// Waldo is too clumsy for small parts without the grasper.
task("grasper", [], || {
    cmd("waldo, go to middle supply");
    arrive(waldo, "Middle Supply Room");
    cmds("waldo, take container and grasper; waldo, install grasper; waldo, go to main supply");
});

task("iris", ["grasper"], || {
    cmd("iris, go to main supply");
    arrive(waldo, "Main Supply Room");
    arrive(iris, "Main Supply Room");
    cmds("waldo, open smooth metal panel; waldo, replace rough device with rough object; waldo, close smooth metal panel");
});

task("machine", ["grasper"], || {
    arrive(waldo, "Main Supply Room");
    cmds("waldo, take red ic and yellow ic; waldo, take burned and fried chip");
    cmds("waldo, put red ic in red socket; waldo, put yellow ic in yellow socket; waldo, push button");
});

// The open machine gives up a cable for the other channel, safely without its fuse.
task("secondary channel", ["iris", "machine"], || {
    cmds("iris, take fuse; waldo, take cable; waldo, go to secondary channel");
    arrive(waldo, "Secondary Channel");
    cmds("whiz, take fourteen-inch cable; whiz, replace nine-inch cable with fourteen-inch cable");
});

task("spare cable", ["secondary channel"], || {
    cmd("iris, go to middle supply");
    arrive(iris, "Middle Supply Room");
    cmds("iris, take cable; iris, go to main supply");
    arrive(iris, "Main Supply Room");
    cmds("iris, put cable in machine; iris, put fuse in machine");
});

// The code is new in each game. Globals 154 and 153 hold its two circles, objects 1 to 8.
task("code", ["spare cable"], || {
    wait_until(|| poet_errands.is_empty() && sensa_errands.is_empty(), "look");
    let circles = ["mum", "ble", "bar", "kla", "con", "boz", "tra", "foo"];
    for half in [154, 153] { cmd(`iris, press ${circles[peek(half) - 1]} circle`); }
});

solve();
