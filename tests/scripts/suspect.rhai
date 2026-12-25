// Suspect

story("cdfc32fc1512f2fa89410656d7015204e94efff8aeda93a0c60cbda6eedfc30b");
win("pc=1a11e");
lose(|| holds("pc=178ea"));
watch("pc=178ea");
let question = "prompt=7f2c";

walk("Long Hall South");
wait_until(|| in_room("Long Hall Begins"), "s");
walk("Entry Hall");
wait_until(|| within("#80", "Front Porch"), "wait 1 minute", question);
cmds("open front door; examine weather");
walk("East Coat Closet");
cmd("examine wet overcoat");
walk("Hall at Office");
cmds("n; examine basket; take business card; take manila folder; take fairy mask");
cmds("look into fairy mask; drop notebook; drop pen; n; w; open tool chest; take crowbar");
cmd("hide behind bmw");
wait_until(|| within("trust folder", "BMW's trunk"), "wait 1 minute", question);
wait_until(|| !within("#170", "Garage"), "wait 1 minute", question);
cmds("stand; open bmw's trunk with crowbar; drop crowbar; take trust folder; read documents");
walk("Office");
walk("Near Fireplace");
wait_until(|| within("sheet of paper", "fieldstone fireplace"), "wait 1 minute", question);
cmds("take paper; read paper");
walk("East Coat Closet");
cmd("take wet overcoat");
walk("Kitchen");
cmd("take basket");
// Each global is 1 once the detective has taken in that piece of evidence.
let evidence = [
    [28, "show business card to detective"], [25, "show paper to detective"],
    [27, "show manila folder to detective"], [26, "show trust folder to detective"],
    [31, "show wet overcoat to detective"], [22, "tell detective about weather"],
    [29, "show dark hair to detective"], [30, "detective, fingerprint glass"],
];
for item in evidence { wait_until(|| peek(item[0]) == 1, || { walk("#50"); cmd(item[1]); }); }
wait_until(|| won(), || { walk("#50"); cmd("detective, arrest michael and alicia"); });
