// Bureaucracy
//
// The full 21 points, ending with the bank's apology at home.
story("9acf66291e83f1b8b728dfcbd90484c60b57040380eac4d894857b7ea6ad5629");
win("pc=2b5ed");
win("global:145=21");
lose(|| in_room("Death"));
player("#46");

// The prompt at 2015d reads one field of a form, letter by letter. Every other key prompt only pauses.
let pause = || asks_key() && !holds("prompt=2015d");
on("key", pause, || while pause.call() { key("enter"); });

fn enter(text) {
    for letter in text { key(if letter == ' ' { "space" } else { "" + letter }); }
    key("enter");
}

// A form asks for its fields in a random order. Globals 39 and 158 are the row and column of the cursor.
fn fill(form) {
    while holds("prompt=2015d") { enter(form[peek(39) + ":" + peek(158)]); }
}

cmd("n");
key("enter");
fill(#{
    "5:12": "Acme", "6:13": "Mary", "7:17": "Q", "7:37": "F", "8:15": "42", "9:14": "Main Street",
    "10:7": "Springfield", "10:33": "OH", "11:6": "12345", "11:21": "5551212", "12:24": "Widgets",
    "13:25": "mauve", "14:26": "John", "15:27": "Bill",
});

// The mail of the neighbourhood, wrongly delivered to other houses.
// The delivery man stands in the front door until he is paid.
task("treats", [], || {
    walk("Front Room");
    cmds("open door; give beezer card to man; open door");
});
// Global 58 counts the turns since the last meal. From 200 on the player is too weak to act.
// Global 167 is 3 once the only burger is served.
upkeep("burger", || peek(58) >= 170, || {
    if peek(167) == 3 { throw "no more food"; }
    walk("Restaurant");
    wait_until(|| holds("prompt=f5f4"));
    cmds("yes; special");
    wait_until(|| holds("prompt=14319"));
    cmds("yes; special; yes");
    wait_until(|| within("hamburger", "#53"));
    cmds("take burger; s; eat burger");
});
task("software", ["treats"], || {
    fetch("small case");
    walk("Bookshop");
    cmds("ask clerk about software; yes; open case; take adventure; give adventure to clerk");
    cmds("put recipe in case");
});
task("leaflet", ["treats"], || {
    walk("#77");
    cmds("open mailbox; take leaflet");
    walk("Hallway");
    cmds("knock on door; s; give leaflet to man; take mail; n");
});
task("ticket", ["treats"], || {
    fetch("letter");
    walk("Travel Agency");
    cmds("give letter to agent; take ticket");
});
task("macaw", ["treats"], || {
    walk("Behind Mansion");
    cmd("open door");
    walk("#83");
    cmd("ring doorbell");
    walk("Trophy Room");
    cmds("take painting; n; show painting to macaw; take mail; drop painting; e");
});
task("llama", ["treats"], || {
    fetch("bag of llama treats");
    walk("#192");
    cmds("open mailbox; open bag; empty bag in mailbox; take mail");
});
// The paranoid wants the answer that his caller gives in the farmhouse.
task("paranoid", ["treats"], || {
    fetch("hacksaw");
    walk("#224");
    cmd("wait");
    walk("Farmhouse");
    wait_until(|| here("weirdo"));
    cmd("say \"unfortunately, there's a radio connected to my brain\"");
    cmds("wait; e; s");
    cmd("say \"actually, it's the BBC controlling us from London\"");
    cmd("s");
    // He asks five of fifteen questions. A wrong answer makes him ask whether you are sure.
    let beliefs = ["aspartame", "666", "atm", "ohio", "delaware", "nfl", "yogurt", "garbage", "300",
        "cable tv", "killer bees", "traffic helicopter", "queen mum", "gi bill", "novocaine"];
    while holds("prompt=1e1cb") { choose(beliefs, || !holds("prompt=f5f4")); }
    cmds("cut door with hacksaw; press button; pull lever; plug power saw in generator; take power saw");
    cmds("give power saw to weirdo; sit on generator; n");
    wait_until(|| holder("weirdo") == "");
    cmds("u; take mail; drop hacksaw; drop knife; n");
});

// Global 163 is the withdrawal window and 184 the deposit window, negative after a visit.
fn withdrawal_slip() {
    cmd("go to window " + peek(163).abs());
    wait_until(|| holds("prompt=f5f4"));
    cmds("yes; fill out withdrawal slip");
    fill(#{ "5:12": "Acme", "6:13": "Mary", "7:17": "Q", "8:25": "75", "9:30": "N" });
}
// The cheque is in the last of the four misdelivered mails, whichever house that is.
task("bank", ["leaflet", "macaw", "llama", "paranoid"], || {
    fetch("your passport", "passport");
    walk("#40");
    // Global 144 counts the minutes until the bank closes, or below zero until it opens.
    while !in_room("#215") { cmd(if peek(144) < 0 { "wait" } else { "n" }); }
    cmds("open envelope; take cheque");
    withdrawal_slip();
    cmd("go to window " + peek(184).abs());
    cmds("no; give withdrawal slip to teller; give cheque to teller; show passport to teller");
    withdrawal_slip();
    cmds("give withdrawal slip to teller; show passport to teller; s; s");
});
task("cab", ["software", "ticket", "bank"], || {
    fetch("your Boysenberry computer", "computer");
    fetch("address book");
    walk("Back Room");
    cmds("open address book; read last page");
    // Words 4 and 5 of the table in global 176 are the two halves of the cab company's number.
    // Global 182 counts the promised cabs. Global 41 is the cab: 0 if the promise was empty,
    // 1 on its way, 2 waiting here, 5 at the airport.
    while peek(41) == 0 {
        let promised = peek(182);
        cmds("call " + word(peek(176) + 8) + "-" + word(peek(176) + 10) + "; Acme");
        if holds("prompt=1e1cb") { cmds("airport; Main; 42"); }
        wait_until(|| peek(182) > promised);
    }
    cmds("e; e");
    wait_until(|| peek(41) == 2);
    cmds("enter cab; yes; show passport to driver; yes");
    wait_until(|| peek(41) == 5);
    cmd("pay driver $17.50");
});

solve();

// Global 105 is the entrance and 11 the only one that leads to the Air Zalagasa desk.
while peek(105) != peek(11) { cmd("w"); }
cmd("n");

task("flight ticket", [], || {
    walk("Air Zalagasa Desk");
    wait_until(|| here("fat man"));
    wait_until(|| !here("fat man"));
    cmds("give ticket to clerk; direct");
});
// The crowd carries whoever comes down after the music stops to the check-in.
task("music", ["flight ticket"], || {
    walk("Top of Pillar");
    cmds("pull red wire; pull black wire; connect red wire to black wire");
});
task("flight 42", ["flight ticket"], || {
    walk("Top of Pillar");
    cmds("open grate; u; u; u; u; open grate; e; controllers, stop flight 42; w; d; d; d; d");
});
task("boarding", ["music", "flight 42"], || cmds("d; d"));

solve();

task("safety card", [], || cmds("stand; sit in 3c; take safety card"));
// The telephone rings soon after the meal and soon stops.
task("meal", ["safety card"], || {
    wait_until(|| holds("prompt=14319") || holds("prompt=1e1cb"));
    cmds("filet; yes; yes; stand; s; s; s; s; s; sit in 8d; press light; stand; n; n; n; n; n; sit in 3c");
    cmd("take piece of card");
});
task("parachute", ["meal"], || {
    cmds("stand; s; s; s; s; s; s; s; pick up phone; yes; yes; no");
    // Flag 26 of the attendant means standing by.
    wait_until(|| flag("flight attendant", 26));
    cmds("attendant, stinglai ka'abi; open hatch; lift handle; pull handle");
});

solve();

// Global 82 counts down the fall: at 2 the attendant stands at the window.
wait_until(|| peek(82) == 2);
cmds("knock on window; pull ripcord");
wait_until(|| in_room("hanging from a tree"));
cmds("take off parachute; put eclipse cartridge in computer; take eclipse cartridge");
cmds("put recipe cartridge in computer; get out of pot");
cmds("turn left handle and middle handle; turn left and right; turn left and middle; open door; w; take key-card");
cmds("e; e; e");

// The last digit of the difference between the room numbers gives the way on.
// Global 185 is the number of this room and 223 of the previous one.
while in_room("#80") { cmd(["e", "s", "u", "n", "d", "w"][(peek(185) - peek(223)) % 10]); }
cmd("put key-card in airlock slot");
// Flag 22 means open. Every try raises the blood pressure until it is enough to force the door.
while !flag("airlock door", 22) { cmd("open door"); }

cmds("n; w; w; w; w; connect modular plug to computer");
for text in ["RANDOM-Q-HACKER", "RAINBOW-TURTLE", "RUN", "PLANE.EXE"] { enter(text); }

// Global 55 is the name of the file the nerd opens next, a length and its letters.
// He may turn to another one at any time, which would leave a changed file for him to notice.
// Global 228 is set once he is about to open the copy of the program that kills his computer.
fn replace_file() {
    for text in ["COP", "DVH2.HAK"] { enter(text); }
    let name = blob();
    for i in 1..=byte(peek(55)) { name.push(byte(peek(55) + i)); }
    for text in [name.as_string(), "Y"] { enter(text); }
}
when_lucky(|| replace_file(), || peek(228) == 1, || enter("DIR"));
while holds("prompt=2015d") { enter("DIR"); }
cmds("w; u");
wait_until(|| in_room("hallway"));
cmds("w; s; s; w; read letter");
