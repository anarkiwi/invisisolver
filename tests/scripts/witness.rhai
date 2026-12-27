// The Witness

story("f9114633540afa98c3bb97d1b07ffafd0c0aa20ce179d48aa7e5f46953e0904d");
player("#79");
win("pc=16dfc");
let question = "prompt=f012";

// Linder is shot in front of the player at nine.
cmds("yes; n; n; ring bell; e");
wait_until(|| in_room("office"), "wait", question);
cmd("sit on wooden chair");
wait_until(|| within("muddy handgun", "office path"), "wait", question);
cmd("stand up");

// The butler's button clicks in the clock as long as the gun is in there.
task("button", [], || at("#207", ["push button"]));

// Phong, #77, tells how Monica took the death of her mother.
task("motive", [], || {
    wait_until(|| here("#77"), || walk("#77"));
    must("ask phong about suicide", || peek(146) != 0);
});

// Monica, #68, comes back at eleven and takes the gun out of the clock when nobody is in the office.
task("gun", ["button"], || {
    walk("#197");
    wait_until(|| within("#68", "#207"), "wait", question);
    walk("#207");
    cmds("handcuff monica; search monica; unlock clock; open clock; search monica");
});

task("arrest", ["motive", "gun"], || {
    wait_until(|| peek(13) == 0, "wait", question);
    cmds("arrest monica; yes");
});

solve();
