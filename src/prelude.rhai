// Functions every script can use, built on the host functions.

/// Run commands separated by semicolons.
fn cmds(list) {
    for command in list.split(";") { command.trim(); cmd(command); }
}

/// Wait for a condition.
fn wait_until(condition) {
    while !condition.call() { cmd("wait"); }
}

/// Type a command, a list of commands separated by semicolons, or call a closure.
fn act(step) {
    if type_of(step) == "Fn" { step.call(); } else { cmds(step); }
}

/// Take a step after which a condition must hold. A refused command then fails here, not later.
fn must(step, condition) {
    act(step);
    if !condition.call() { throw `${step} did not work`; }
}

/// Whether a condition would hold after a step, without taking it.
fn would(step, condition) {
    predict(|| { act(step); condition.call() }) == true
}

/// Take the first step after which a condition holds. Returns false if there is none.
fn choose(steps, condition) {
    for step in steps {
        if would(step, condition) {
            act(step);
            return true;
        }
    }
    false
}

/// Run commands or closures in a room, walking back before each one.
fn at(room, steps) {
    for step in steps {
        walk(room);
        act(step);
    }
}

/// Go to an object and take it, wherever it is now.
fn fetch(object, word) {
    while !carry(object) {
        walk(object);
        cmd("get " + word);
    }
}

fn fetch(object) { fetch(object, object); }

/// Bring an object to a room and drop it there.
fn bring(object, word, room) {
    while !within(object, room) {
        fetch(object, word);
        walk(room);
        cmd("drop " + word);
    }
}

/// Press keys separated by spaces.
fn keys(list) {
    for name in list.split(" ") { key(name); }
}

/// Let the timer of the prompt run a number of times.
fn idle(times) {
    for turn in 0..times { tick(); }
}
