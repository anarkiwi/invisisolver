// Hypochondriac
//
// This release is unfinished and has no winning ending. The story stops only for a death, for
// school or for the player's own restart or quit. The goal is as far as it goes: both of the
// scoring events, worth 35 points, and the last scripted event, where Chuk introduces himself.

story("6f8996c5b8a86851a813fdf1ad43eb6c447573b499e4d4b89f767fbde1210071");
player("#71");
win("pc=a5ca");
win("global:1=35");
watch("pc=86a5");
watch("pc=bc6b");
lose(|| holds("pc=86a5") || holds("pc=bc6b"));

// Elsa answers the house telephone and listens to the Swedish tape. Global 85 is set while she does.
task("telephone", [], || {
    cmd("get out of bed");
    wait_until(|| carry("mangled cassette"), "search trash");
    must("open door; put mangled cassette in slot; press play; dial 491-7750", || peek(85) == 1);
});

// She gives chase from the hall, and the back of the fireplace is the way out. It closes for good.
task("fireplace", ["telephone"], || {
    cmds("s; s; enter fireplace; enter rear wall; get torch");
    wait_until(|| in_room("Hazy Room"), "e");
});

// The Contra does the opposite of what he is told. Asking picks the safe door, global 117.
task("contra", ["fireplace"], || {
    must("contra, don't tell me about correct door", || peek(117) != 0);
    cmds("open correct door; n");
});

task("chuk", ["contra"], || {
    cmds("u; u; e; u");
    wait_until(|| holds("pc=a5ca"));
});

solve();
