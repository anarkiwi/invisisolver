// Hypochondriac
//
// This release is unfinished and has no winning ending. The story stops only for a death, for
// school or for the player's own restart or quit. The goal is as far as it goes: both of the
// scoring events, worth 35 points, and the last scripted event, where Chuk introduces himself.

story("6f8996c5b8a86851a813fdf1ad43eb6c447573b499e4d4b89f767fbde1210071");
win("pc=a5ca");
win("global:1=35");
watch("pc=86a5");
watch("pc=bc6b");
lose(|| holds("pc=86a5") || holds("pc=bc6b"));

// Elsa answers the house telephone and listens to the Swedish tape. Global 85 is set while she does.
cmd("get out of bed");
while !carry("mangled cassette") { cmd("search trash"); }
cmds("open door; put mangled cassette in slot; press play; dial 491-7750");
if peek(85) != 1 { throw "Elsa is not on the telephone"; }

// She gives chase from the hall, and the back of the fireplace is the way out.
cmds("s; s; enter fireplace; enter rear wall; get torch");
while !in_room("Hazy Room") { cmd("e"); }

// The Contra does the opposite of what he is told. Asking picks the safe door, global 117.
cmd("contra, don't tell me about correct door");
if peek(117) == 0 { throw "the Contra named no door"; }
cmds("open correct door; n; u; u; e; u");
wait_until(|| holds("pc=a5ca"));
