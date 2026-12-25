// hitchhiker
story("88b968cb0ab1f564fa40183e4e5fe93c41157fe7883a802ca31ae3095769acf6");
win("pc=19e29");
lose(|| holds("prompt=726a") && !holds("pc=19e29"));
watch("pc=19e29");
let tool = "";
let word = "";

cmds("get up; turn on light; get gown; wear gown; look in pocket; take analgesic; get all; S");
cmds("get mail; S; lie down in front of bulldozer; wait; wait; wait; wait; wait; wait; wait");
cmds("follow Ford; enter pub; look shelf; buy sandwich; drink beer; drink beer; drink beer");
cmds("exit; feed dog sandwich; get towel");
wait_until(|| holds("in=electronic Sub-Etha signaling device:Country Lane") || carry("electronic Sub-Etha signaling device"));
cmds("get device; push green button");
while peek(0) == 25 {
    if peek(74) > 3 {
        cmds("smell; examine shadow");
    } else {
        cmd("wait");
    }
}
cmds("eat peanuts; take off gown; put gown on hook; put towel over drain");
wait_until(|| here("#141"));
cmds("get satchel; put satchel in front of panel; put mail on satchel; push dispenser button");
if !carry("babel fish") { throw "expected state=carry(babel fish)"; }
cmds("get gown; wear gown; get all; push switch");
wait_until(|| in_room("Captain's Quarters"));
cmds("wait; wait; wait; wait; wait; enjoy poetry");
wait_until(|| in_room("Vogon Hold"));
if peek(107) <= 2 {
    word = #{"1": "fripping", "2": "lyshus", "3": "wimbgunts"}[peek(106).to_string()];
}
if peek(107) >= 3 && peek(107) <= 4 {
    word = #{"1": "gashee", "2": "morphousite", "3": "thou"}[peek(106).to_string()];
}
if peek(107) >= 5 {
    word = #{"1": "bleem", "2": "miserable", "3": "venchit"}[peek(106).to_string()];
}
cmd(`type "${word}"`);
cmd("get plotter");
if !carry("atomic vector plotter") { throw "expected state=carry(atomic vector plotter)"; }
wait_until(|| in_room("Airlock"));
cmds("examine thumb; press green button");
while peek(0) == 25 {
    if peek(74) > 3 {
        cmds("listen; aft");
    } else {
        cmd("wait");
    }
}
if !in_room("Entry Bay Number Two") { throw "expected room=Entry Bay Number Two"; }
cmd("read brochure");
while !in_room("Bridge") {
    cmds("aft; up");
}
cmds("wait; wait; put all into thing");
while !carry("#12") {
    cmd("take pincer");
}
cmds("put pincer into thing; d; port; touch pad; get cup; starboard; aft; aft; yes; yes; aft");
cmds("no; look; look; drop thing");
while !carry("#11") {
    cmd("get rasp");
}
cmds("get pliers; put rasp into thing; put pliers into thing; get improbability drive");
cmds("get thing; fore; fore; up; drop drive; drop cup");
while !carry("atomic vector plotter") {
    cmd("get plotter");
    if !carry("atomic vector plotter") {
        cmd("wait");
    }
}
while !carry("#156") {
    cmd("get thing");
    if !carry("#156") {
        cmd("wait");
    }
}
cmds("get towel; drop plotter; put small plug in plotter; put bit in cup");
while !(carry("#88") || holds("in=#88:Galley")) {
    cmd("turn on drive");
    while peek(0) == 25 {
        if peek(74) <= 3 {
            cmd("wait");
        } else {
            if peek(73) == 99 || peek(73) == 121 {
                cmds("smell; look at shadow");
            }
            if peek(0) == 25 && peek(73) == 76 {
                cmds("touch; drink liquid");
            }
            if (peek(0) == 25 && peek(73) == 137) || (peek(0) == 25 && peek(73) == 66) {
                cmds("see; examine light");
            }
            if (peek(0) == 25 && peek(73) == 190) || (peek(0) == 25 && peek(73) == 86) {
                cmds("listen; aft");
            }
        }
    }
    if in_room("Entry Bay Number Two") || in_room("Bridge") {
        cmd("aft");
        if in_room("Bridge") {
            cmds("d; aft; d; wait; wait; wait; up; fore");
        }
        cmd("up");
    } else {
        if in_room("Lair") {
            cmds("say my name; e; examine memorial; get sharp stone; put towel on your head");
            cmds("carve my name on the memorial; remove towel; drop stone; w; sw");
            cmd("get interface");
        }
        if in_room("Living Room") {
            cmds("examine arthur; drop wine; get fluff; open bag; put fluff in bag; get wine");
        }
        if in_room("Country Lane") {
            cmds("N; open satchel; get fluff; get towel; give towel to Arthur; idiot");
            cmds("walk around bulldozer; Prosser, lie in the mud; S; W; buy beer");
            cmds("buy peanuts; drink beer; drink beer; E; N; give fluff to Arthur");
        }
        if in_room("Presidential Speedboat") {
            cmds("look under seat; unlock box with key; get glass; get wrench");
            cmds("push autopilot button; steer towards rocky spire");
            wait_until(|| peek(90) == 1);
            cmds("stand up; out; wave at crowd");
            wait_until(|| here("Trillian"));
            cmds("guards, drop rifles; Trillian, shoot rifles; enter");
        }
        if in_room("Inside the Sperm Whale") {
            while !carry("flowerpot") {
                cmd("get flowerpot");
            }
            cmds("put it in thing; examine thumb; press red button; give thumb to robot");
            cmds("wait; show warranty; press green button");
        }
        if in_room("War Chamber") {
            while !carry("ultra-plasmic vacuum awl") {
                cmd("get awl");
            }
            wait_until(|| in_room("Maze"));
            while !here("particle") {
                cmd("N");
                if !here("particle") {
                    cmd("E");
                }
            }
            cmd("get particle");
        }
        wait_until(|| peek(0) == 25);
        while peek(0) == 25 {
            if peek(74) > 3 && peek(73) == 190 {
                cmds("listen; aft");
            } else {
                cmd("wait");
            }
        }
        while !in_room("Bridge") {
            cmds("aft; up");
        }
    }
}
cmds("d; port");
if here("#88") {
    cmd("get interface");
}
cmds("open panel; take circuit; drop circuit; insert interface in nutrimat; close panel");
cmds("touch pad; starboard; up; put large plug in large receptacle");
wait_until(|| peek(215) >= 7);
cmds("turn on drive; d; port");
while !carry("#9") {
    cmd("get tea");
}
cmds("starboard; up; drop tea; remove bit; put bit in tea");
while !holds("in=#69:handbag") {
    cmd("turn on drive");
    wait_until(|| peek(73) == 76);
    cmds("touch; drink liquid");
    if in_room("Lair") {
        cmds("say my name; e; examine memorial; get sharp stone; put towel on your head");
        cmds("carve my name on the memorial; remove towel; drop stone; w; sw; get interface");
    }
    if in_room("Living Room") {
        cmds("examine arthur; drop wine; get fluff; open bag; put fluff in bag; get wine");
    }
    if in_room("Country Lane") {
        cmds("N; open satchel; get fluff; get towel; give towel to Arthur; idiot");
        cmds("walk around bulldozer; Prosser, lie in the mud; S; W; buy beer; buy peanuts");
        cmds("drink beer; drink beer; E; N; give fluff to Arthur");
    }
    if in_room("Presidential Speedboat") {
        cmds("look under seat; unlock box with key; get glass; get wrench");
        cmds("push autopilot button; steer towards rocky spire");
        wait_until(|| peek(90) == 1);
        cmds("stand up; out; wave at crowd");
        wait_until(|| here("Trillian"));
        cmds("guards, drop rifles; Trillian, shoot rifles; enter");
    }
    if in_room("Inside the Sperm Whale") {
        while !carry("flowerpot") {
            cmd("get flowerpot");
        }
        cmds("put it in thing; examine thumb; press red button; give thumb to robot; wait");
        cmds("show warranty; press green button");
    }
    if in_room("War Chamber") {
        while !carry("ultra-plasmic vacuum awl") {
            cmd("get awl");
        }
        wait_until(|| in_room("Maze"));
        while !here("particle") {
            cmd("N");
            if !here("particle") {
                cmd("E");
            }
        }
        cmd("get particle");
    }
    wait_until(|| peek(0) == 25);
    while peek(0) == 25 {
        if peek(74) > 3 && peek(73) == 190 {
            cmds("listen; aft");
        } else {
            cmd("wait");
        }
    }
    while !in_room("Bridge") {
        cmds("aft; up");
    }
}
cmds("open handbag; get tweezers; get fluff; get thing; put all in thing");
while !holds("in=flowerpot:#156") {
    cmd("turn on drive");
    wait_until(|| peek(73) == 213);
    cmds("touch; drink liquid");
    if in_room("Lair") {
        cmds("say my name; e; examine memorial; get sharp stone; put towel on your head");
        cmds("carve my name on the memorial; remove towel; drop stone; w; sw; get interface");
    }
    if in_room("Living Room") {
        cmds("examine arthur; drop wine; get fluff; open bag; put fluff in bag; get wine");
    }
    if in_room("Country Lane") {
        cmds("N; open satchel; get fluff; get towel; give towel to Arthur; idiot");
        cmds("walk around bulldozer; Prosser, lie in the mud; S; W; buy beer; buy peanuts");
        cmds("drink beer; drink beer; E; N; give fluff to Arthur");
    }
    if in_room("Presidential Speedboat") {
        cmds("look under seat; unlock box with key; get glass; get wrench");
        cmds("push autopilot button; steer towards rocky spire");
        wait_until(|| peek(90) == 1);
        cmds("stand up; out; wave at crowd");
        wait_until(|| here("Trillian"));
        cmds("guards, drop rifles; Trillian, shoot rifles; enter");
    }
    if in_room("Inside the Sperm Whale") {
        while !carry("flowerpot") {
            cmd("get flowerpot");
        }
        cmds("put it in thing; examine thumb; press red button; give thumb to robot; wait");
        cmds("show warranty; press green button");
    }
    if in_room("War Chamber") {
        while !carry("ultra-plasmic vacuum awl") {
            cmd("get awl");
        }
        wait_until(|| in_room("Maze"));
        while !here("particle") {
            cmd("N");
            if !here("particle") {
                cmd("E");
            }
        }
        cmd("get particle");
    }
    wait_until(|| peek(0) == 25);
    while peek(0) == 25 {
        if peek(74) > 3 && peek(73) == 190 {
            cmds("listen; aft");
        } else {
            cmd("wait");
        }
    }
    while !in_room("Bridge") {
        cmds("aft; up");
    }
}
while !holds("in=#17:Hatchway") {
    cmd("turn on drive");
    wait_until(|| peek(73) == 66);
    cmds("see; examine light");
    if in_room("Lair") {
        cmds("say my name; e; examine memorial; get sharp stone; put towel on your head");
        cmds("carve my name on the memorial; remove towel; drop stone; w; sw; get interface");
    }
    if in_room("Living Room") {
        cmds("examine arthur; drop wine; get fluff; open bag; put fluff in bag; get wine");
    }
    if in_room("Country Lane") {
        cmds("N; open satchel; get fluff; get towel; give towel to Arthur; idiot");
        cmds("walk around bulldozer; Prosser, lie in the mud; S; W; buy beer; buy peanuts");
        cmds("drink beer; drink beer; E; N; give fluff to Arthur");
    }
    if in_room("Presidential Speedboat") {
        cmds("look under seat; unlock box with key; get glass; get wrench");
        cmds("push autopilot button; steer towards rocky spire");
        wait_until(|| peek(90) == 1);
        cmds("stand up; out; wave at crowd");
        wait_until(|| here("Trillian"));
        cmds("guards, drop rifles; Trillian, shoot rifles; enter");
    }
    if in_room("Inside the Sperm Whale") {
        while !carry("flowerpot") {
            cmd("get flowerpot");
        }
        cmds("put it in thing; examine thumb; press red button; give thumb to robot; wait");
        cmds("show warranty; press green button");
    }
    if in_room("War Chamber") {
        while !carry("ultra-plasmic vacuum awl") {
            cmd("get awl");
        }
        wait_until(|| in_room("Maze"));
        while !here("particle") {
            cmd("N");
            if !here("particle") {
                cmd("E");
            }
        }
        cmd("get particle");
    }
    wait_until(|| peek(0) == 25);
    while peek(0) == 25 {
        if peek(74) > 3 && peek(73) == 190 {
            cmds("listen; aft");
        } else {
            cmd("wait");
        }
    }
    while !in_room("Bridge") {
        cmds("aft; up");
    }
}
cmds("d; aft; d; get fluff; get tools; up; fore; up");
while !(!holds("in=#140:satchel") && !holds("in=#140:sandstone memorial")) {
    cmd("turn on drive");
    wait_until(|| peek(73) == 137);
    cmds("see; examine light");
    if in_room("Lair") {
        cmds("say my name; e; examine memorial; get sharp stone; put towel on your head");
        cmds("carve my name on the memorial; remove towel; drop stone; w; sw; get interface");
    }
    if in_room("Living Room") {
        cmds("examine arthur; drop wine; get fluff; open bag; put fluff in bag; get wine");
    }
    if in_room("Country Lane") {
        cmds("N; open satchel; get fluff; get towel; give towel to Arthur; idiot");
        cmds("walk around bulldozer; Prosser, lie in the mud; S; W; buy beer; buy peanuts");
        cmds("drink beer; drink beer; E; N; give fluff to Arthur");
    }
    if in_room("Presidential Speedboat") {
        cmds("look under seat; unlock box with key; get glass; get wrench");
        cmds("push autopilot button; steer towards rocky spire");
        wait_until(|| peek(90) == 1);
        cmds("stand up; out; wave at crowd");
        wait_until(|| here("Trillian"));
        cmds("guards, drop rifles; Trillian, shoot rifles; enter");
    }
    if in_room("Inside the Sperm Whale") {
        while !carry("flowerpot") {
            cmd("get flowerpot");
        }
        cmds("put it in thing; examine thumb; press red button; give thumb to robot; wait");
        cmds("show warranty; press green button");
    }
    if in_room("War Chamber") {
        while !carry("ultra-plasmic vacuum awl") {
            cmd("get awl");
        }
        wait_until(|| in_room("Maze"));
        while !here("particle") {
            cmd("N");
            if !here("particle") {
                cmd("E");
            }
        }
        cmd("get particle");
    }
    wait_until(|| peek(0) == 25);
    while peek(0) == 25 {
        if peek(74) > 3 && peek(73) == 190 {
            cmds("listen; aft");
        } else {
            cmd("wait");
        }
    }
    while !in_room("Bridge") {
        cmds("aft; up");
    }
}
while holds("in=#15:War Chamber") {
    cmd("turn on drive");
    wait_until(|| peek(73) == 86);
    cmds("listen; aft");
    if in_room("Lair") {
        cmds("say my name; e; examine memorial; get sharp stone; put towel on your head");
        cmds("carve my name on the memorial; remove towel; drop stone; w; sw; get interface");
    }
    if in_room("Living Room") {
        cmds("examine arthur; drop wine; get fluff; open bag; put fluff in bag; get wine");
    }
    if in_room("Country Lane") {
        cmds("N; open satchel; get fluff; get towel; give towel to Arthur; idiot");
        cmds("walk around bulldozer; Prosser, lie in the mud; S; W; buy beer; buy peanuts");
        cmds("drink beer; drink beer; E; N; give fluff to Arthur");
    }
    if in_room("Presidential Speedboat") {
        cmds("look under seat; unlock box with key; get glass; get wrench");
        cmds("push autopilot button; steer towards rocky spire");
        wait_until(|| peek(90) == 1);
        cmds("stand up; out; wave at crowd");
        wait_until(|| here("Trillian"));
        cmds("guards, drop rifles; Trillian, shoot rifles; enter");
    }
    if in_room("Inside the Sperm Whale") {
        while !carry("flowerpot") {
            cmd("get flowerpot");
        }
        cmds("put it in thing; examine thumb; press red button; give thumb to robot; wait");
        cmds("show warranty; press green button");
    }
    if in_room("War Chamber") {
        while !carry("ultra-plasmic vacuum awl") {
            cmd("get awl");
        }
        wait_until(|| in_room("Maze"));
        while !here("particle") {
            cmd("N");
            if !here("particle") {
                cmd("E");
            }
        }
        cmd("get particle");
    }
    wait_until(|| peek(0) == 25);
    while peek(0) == 25 {
        if peek(74) > 3 && peek(73) == 190 {
            cmds("listen; aft");
        } else {
            cmd("wait");
        }
    }
    while !in_room("Bridge") {
        cmds("aft; up");
    }
}
cmds("remove bit; take tea; take no tea; get thing; get flowerpot");
cmds("put seat fluff in flowerpot; put satchel fluff in flowerpot");
cmds("put jacket fluff in flowerpot; put pocket fluff in flowerpot");
wait_until(|| holds("in=plant:flowerpot"));
cmds("port; examine plant; get fruit");
while !carry("fruit") {
    cmd("get fruit");
}
cmds("d; aft; open door; drink tea; port; drop flowerpot");
while !carry("thermo-fusion chisel") {
    cmd("get chisel");
    if !carry("thermo-fusion chisel") {
        cmd("put all in thing");
    }
}
cmds("Marvin, open the hatch; starboard; d; eat fruit");
tool = #{"10": "chipper", "11": "rasp", "12": "pincer", "13": "tweezers", "14": "pliers", "15": "awl", "16": "chisel", "17": "wrench", "18": "screwdriver", "19": "toothbrush"}[peek(219).to_string()];
cmd(`get ${tool}`);
cmd(`drop all but ${tool}`);
cmds("drop thing; starboard");
wait_until(|| peek(220) == 2);
cmd(`give ${tool} to Marvin`);
cmds("port; d");
