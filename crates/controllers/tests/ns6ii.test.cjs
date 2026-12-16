// Exercise the installed mapping, bundled scripts and openDJ prelude in
// isolation. No controller is opened. Real engine checks live in the tablet.
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const test = require("node:test");
const vm = require("node:vm");

const read = file => fs.readFileSync(path.join(__dirname, "../../../res/controllers", file), "utf8");
const mapping = JSON.parse(read("Numark NS6II.opendj-mapping"));
const device = JSON.parse(read("devices/Numark NS6II.opendj-device"));
const prelude = fs.readFileSync(path.join(__dirname, "../src/prelude.js"), "utf8");

function rig() {
    const values = new Map();
    const messages = [];
    const timers = new Set();
    let id = 0;
    const get = (group, key) => values.get(group+key) ?? (key === "num_samplers" ? 16 : 0);
    const set = (group, key, value) => {
        assert.ok(group.startsWith("[") && group.endsWith("]"), "Invalid group " + group);
        assert.ok(key && key !== "undefined" && !key.includes("NaN"), "Invalid key " + key);
        assert.ok(Number.isFinite(Number(value)), "Invalid value " + value);
        values.set(group+key, Number(value));
    };
    const native = {
        get, set, getParameter: get, setParameter: set, log() {},
        watch: () => ++id, unwatch() {}, softTakeover() {}, softTakeoverIgnoreNextValue() {},
        timerStart() { timers.add(++id); return id; },
        timerStop(n) { timers.delete(n); },
        send: msg => messages.push(Array.from(msg)),
        isScratching: () => false, scratchDisable() {},
    };
    const context = vm.createContext({});
    const hooks = vm.runInContext(prelude, context)(native, {
        useButtonBacklight: true, navEncoderAcceleration: 5, defaultLoopRootSize: "-1",
    }, false);
    for (const script of mapping.scripts) {
        vm.runInContext(read(script.file), context, {filename: script.file});
    }
    context.NS6II.init();
    function send(midi, value = 127) {
        const [status, number] = midi.split(" ").map(n => parseInt(n,16));
        const matches = mapping.rows.filter(row => row.midi === midi && row.js);
        assert.ok(matches.length, "Missing mapping " + midi);
        for (const row of matches) {
            const args = [status & 15, number, value, status, row.group].map(n => JSON.stringify(n));
            vm.runInContext(row.js + "(" + args.join(",") + ")", context);
        }
    }
    function tap(midi) {
        send(midi);
        // Release velocity is legal and must never count as an extra tap.
        send("8" + midi.slice(1), 64);
    }
    return {context, send, tap, set, get, messages,
        finishTimers() { for (const timer of timers) hooks.timer(timer); }};
}

test("NS6II device covers every mapped input and all script rows resolve", () => {
    const {context, messages} = rig();
    assert.equal(mapping.device, device.name);
    assert.deepEqual(mapping.controller.ports, device.match.midi_ports);
    const inputs = new Set(Object.values(device.controls).flatMap(control => control.midi.split("+")));
    assert.deepEqual(inputs, new Set(mapping.rows.map(row => row.midi.replace(/^8/, "9"))));
    for (const row of mapping.rows.filter(row => row.js)) {
        assert.equal(vm.runInContext("typeof " + row.js, context), "function", row.js);
    }
    assert.ok(messages.some(m => m.join() === "240,0,32,127,3,1,247"));
    context.NS6II.shutdown();
    assert.ok(messages.every(msg => msg.slice(1).every(b => b >= 0 && (b < 128 || b === 247))));
});

test("NS6II shift, stutter, grid movement and protected strip search", () => {
    const {send, tap, get, set} = rig();
    const read = key => get("[Channel1]", key);
    tap("90 00");
    assert.equal(read("play"),1);
    send("B0 2B", 64);
    send("B0 4B", 0);
    assert.equal(read("playposition"), 0);
    send("90 20");
    send("B0 4B", 0);
    assert.equal(read("playposition"), 0.5);
    send("90 04");
    assert.equal(read("cue_gotoandplay"), 1);
    send("80 04",0);
    send("B0 06", 127);
    assert.equal(read("jog_search"),-1);
    send("80 20",0);
    send("90 1F");
    send("B0 06", 5);
    assert.ok(read("beats_translate_by") > 0);
    const offset = read("beats_translate_by");
    set("[Channel1]", "bpmlock", 1);
    send("B0 06", 5);
    assert.equal(read("beats_translate_by"), offset);
    send("80 1F",0);
    assert.equal(read("slip_enabled"), 0);
    tap("90 1F");
    assert.equal(read("slip_enabled"), 1);
    tap("90 10");
    assert.equal(read("reverseroll"), 1);
    tap("90 10");
    assert.equal(read("reverseroll"), 0);
});

test("NS6II filter roll, FX assignment, touch release, beat divider and single FX", () => {
    const {send, tap, get, set, finishTimers} = rig();
    const unit = "[EffectRack1_EffectUnit1]";
    const slot = "[EffectRack1_EffectUnit1_Effect1]";
    const kill = "[EqualizerRack1_[Channel1]_Effect1]";
    send("9F 5A",64);
    send("B0 1A",127);
    assert.equal(get("[Channel1]", "beatlooproll_0.0625_activate"),1);
    send("9F 5A",0);
    assert.equal(get("[Channel1]", "beatlooproll_0.0625_activate"),0);
    send("9F 59");
    send("90 17");
    send("98 20");
    assert.equal(get(kill, "button_parameter3"),1);
    assert.equal(get(slot, "enabled"),1);
    send("9F 59",0);
    assert.equal(get(kill, "button_parameter3"),0);
    assert.equal(get(slot, "enabled"),0);
    tap("98 05");
    assert.equal(get(unit,"group_[Channel1]_enable"),1);
    tap("98 00");
    send("9F 5A");
    send("B0 1A",127);
    assert.equal(get(slot,"parameter1"),1);
    send("B8 03",1);
    assert.equal(get(slot,"beats_double"),1);
    send("B8 03",127);
    assert.equal(get(slot,"beats_halve"),1);
    tap("98 41");
    assert.equal(get(slot,"beats"),1);
    send("98 04");
    assert.equal(get(unit,"bpm_tap"),1);
    finishTimers();
    assert.equal(get(unit,"bpm_auto"),1);
    send("88 04",0);
    send("90 20");
    tap("98 04");
    assert.equal(get(unit,"focused_effect"),1);
    tap("98 0B");
    assert.equal(get(slot,"next_effect"),1);
    send("80 20",0);
    set(slot,"parameter1",0);
    send("B8 01",64);
    assert.equal(get(slot,"parameter1"),0.5);
    tap("98 01");
    assert.equal(get(slot,"button_parameter1"),1);
});

test("NS6II bank changes release pads, save ordinary cues and leave other layers alone", () => {
    const {send, tap, get, set} = rig();
    for (let i=0; i<4; i++) {
        const deck = "[Channel"+(1+i)+"]";
        const pad = "9"+(4+i)+" ";
        tap(pad+"00");
        set(deck,"hotcue_1_enabled",1);
        send(pad+"14");
        assert.equal(get(deck,"hotcue_1_gotoandplay"),1);
        assert.equal(get(deck,"beatloop_activate"),1);
        tap(pad+"0E");
        assert.equal(get(deck,"hotcue_1_gotoandplay"),0);
        set(deck,"hotcue_9_enabled",1);
        set(deck,"hotcue_9_endposition",-1);
        send(pad+"1C");
        assert.equal(get(deck,"hotcue_9_clear"),0);
        tap(pad+"09");
        assert.equal(get(deck,"slicer_loop"),0);
        send(pad+"1B");
        assert.equal(get(deck,"slicer_8_activate"),1);
        tap(pad+"09");
        assert.equal(get(deck,"slicer_loop"),1);
        assert.equal(get(deck,"slicer_8_activate"),0);
        tap(pad+"10");
        tap(pad+"10");
        send(pad+"1B");
        assert.equal(get(deck,"beatlooproll_64_activate"),1);
        tap(pad+"00");
        assert.equal(get(deck,"beatlooproll_64_activate"),0);
        assert.equal(get(deck,"slicer_enabled"),0);
    }
});

test("NS6II sampler velocity, fixed level, stop and shifted browse", () => {
    const {send, tap, get} = rig();
    tap("94 0B");
    tap("94 0B");
    send("94 16",32);
    assert.equal(get("[Sampler3]", "volume"),32 / 127);
    assert.equal(get("[Sampler3]", "cue_gotoandplay"),1);
    send("84 16",0);
    assert.equal(get("[Sampler3]", "cue_gotoandplay"),0);
    tap("94 1E");
    assert.equal(get("[Sampler3]", "cue_gotoandstop"),1);
    tap("94 0B");
    send("94 16",16);
    assert.equal(get("[Sampler3]", "volume"),1);
    send("BF 01",127);
    assert.equal(get("[Library]", "MoveVertical"),-5);
});

test("NS6II all pad pages accept presses with well-formed writes", () => {
    const {send, tap, context, get, messages} = rig();
    for (const [mode, count] of [["10",2],["00",3],["0E",3],["0B",2],["09",4]]) {
        for (let page=0; page<count; page++) {
            tap("94 "+mode);
            for (const address of ["14","15","16","17","18","19","1A","1B"]) {
                tap("94 "+address);
            }
            tap("94 28");
            tap("94 29");
            send("90 20");
            tap("94 28");
            tap("94 29");
            send("80 20",0);
        }
    }
    assert.equal(get("[Channel1]", "slicer_enabled"),0);
    assert.ok(messages.length>100);
    context.NS6II.shutdown();
});
