// Suspended
//
// Six robots work at the same time, and a robot told to go somewhere keeps walking while others
// take orders. The best ending is ranking 1, global 187. Global 166
// counts casualties in thousands, and they stop growing once the weather is calm.
// Acid leaks into the Cavernous Room from the tremor at cycle 15. It kills a robot some cycles
// after it walks through, so each has time for one job on the other side.

story("7deefcd1e4f335dfd7b446f0d6a1dd7e8cd40d71f135fe7c5b788ecbd4749b19");
win("pc=bc0c");
win("global:187=1");
win("global:166=8");
lose(|| ended() && !won());

/// Wait until a robot is in a room.
fn arrive(robot, place) {
    wait_until(|| within(robot, place));
}

// Each robot's name also belongs to a second object, so these are numbers.
let auda = "#149";
let iris = "#158";
let poet = "#146";
let sensa = "#152";
let waldo = "#155";
let whiz = "#144";

// Poet calms the weather. Sensa fetches the ramp and the parts that Waldo needs.
cmds("poet, go to weather control; sensa, go to sub supply room; whiz, go to secondary channel");
arrive(sensa, "Sub Supply Room");
cmds("sensa, take ramp; sensa, go west; sensa, take container and grasper");
cmds("sensa, go to hallway junction; waldo, go to hallway junction; auda, go to gamma repair");
arrive(poet, "Weather Control Area");
cmds("poet, turn second dial to 100; poet, go to hallway end; iris, go to main supply room");
arrive(sensa, "Hallway Junction");
cmds("sensa, put ramp at dropoff");
arrive(waldo, "Hallway Junction");
cmds("waldo, take container and grasper; waldo, go to main supply; waldo, install grasper");
cmds("waldo, take red ic and yellow ic; sensa, go north; sensa, take ramp; sensa, go to small supply");

// Waldo repairs Iris and then the machine, while Poet rides to the camera and Sensa gets the cutter.
arrive(waldo, "Main Supply Room");
cmds("waldo, open panel; waldo, replace rough device with rough object; waldo, close panel");
arrive(poet, "Hallway End");
cmds("poet, get in car; poet, get out of car; poet, go to biology lab; waldo, take burned and fried chip");
arrive(poet, "Biological Laboratory");
cmds("poet, take camera");
arrive(sensa, "Small Supply Room");
cmds("sensa, put ramp at holder; sensa, get on ramp; sensa, take cutter; sensa, get off ramp");
cmds("sensa, take ramp; sensa, go to sloping corridor; poet, go to vehicle debarkation");
cmds("waldo, put red ic in red socket; waldo, put yellow ic in yellow socket");
arrive(poet, "Vehicle Debarkation Area");
cmds("poet, get in car; poet, get out of car; poet, go to primary channel");
arrive(sensa, "Sloping Corridor");
cmds("sensa, put ramp at dropoff; sensa, go to gamma repair");

// The open machine gives up a cable for one channel. Its fuse and a spare cable go back in.
cmds("waldo, push button; iris, take fuse; waldo, take cable; waldo, go to secondary channel");
cmds("iris, go to middle supply; iris, take cable; iris, go to main supply");

// Sensa and Auda uncover the cable for the other channel. Poet shows Iris the sign with the code.
arrive(sensa, "Gamma Repair");
arrive(auda, "Gamma Repair");
cmds("sensa, examine object; sensa, turn flowswitch; both sensa and auda, move fred");
cmds("sensa, cut cable with cutter");
arrive(poet, "Primary Channel");
cmds("poet, plug tv1 in; poet, aim tv1 at sign; sensa, take cable; sensa, go to primary channel");
cmds("iris, put cable in machine; iris, put fuse in machine");
arrive(waldo, "Secondary Channel");
cmds("whiz, take fourteen-inch cable");
cmds("whiz, replace nine-inch cable with fourteen-inch cable");
arrive(sensa, "Primary Channel");
cmds("sensa, replace four-inch cable with twelve-inch cable");

// The code is new in each game. Globals 154 and 153 hold its two circles, objects 1 to 8.
let circles = ["mum", "ble", "bar", "kla", "con", "boz", "tra", "foo"];
for half in [154, 153] { cmd(`iris, press ${circles[peek(half) - 1]} circle`); }
