// Replay the FLX10 MIDI list against the actual device and mapping definitions.
const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const vm = require("node:vm");
const read = f => fs.readFileSync(path.join(__dirname, "../../../res/controllers", f), "utf8");
const controls = JSON.parse(read("devices/Pioneer DDJ-FLX10.opendj-device")).controls;
const {rows, lights: outputs} = JSON.parse(read("Pioneer-DDJ-FLX10.opendj-mapping"));
const lookup = bytes => rows.find(r => (r.midi || controls[r.control].midi) === bytes);
function deck(index) {
    const group = "[Channel" + (index + 1) + "]";
    const state = {track_loaded: 1, bpm: 132, speed: 1.1, vinyl_mode: 1};
    const scratch = new Set(), lights = [], timers = new Map();
    const ctx = {
        engine: {
            getValue: (g, k) => g === group ? state[k] || 0 : 0,
            setValue(g, k, v) {
                assert.equal(g, group);
                state[k] = v;
            },
            scratchEnable: n => scratch.add(n),
            scratchDisable: n => scratch.delete(n),
            isScratching: n => scratch.has(n),
            beginTimer(ms, f, once) {
                assert.ok(once);
                timers.set(1, {ms, f});
                return 1;
            },
            stopTimer: id => timers.delete(id),
        },
        midi: {sendShortMsg: (...packet) => lights.push(packet)},
        script: {channelRegEx: /Channel(\d+)/},
    };
    vm.runInNewContext(read("Pioneer-DDJ-FLX10-script.js"), ctx);
    const send = (id, value = 127, type = "9") => {
        const row = lookup(type + index + " " + id);
        assert.ok(row?.js, type + index + " " + id);
        ctx.PioneerDDJFLX10[row.js.split(".")[1]](index, parseInt(id, 16), value,
            parseInt(type + index, 16), row.group);
    };
    return {send, group, state, scratch, lights, timers, script: ctx.PioneerDDJFLX10};
}

for (let i = 0; i < 4; ++i) {
    test("FLX10 deck " + (i + 1) + " SHIFT transport cannot pause or reverse a track", () => {
        const {group} = deck(i);
        const row = id => lookup("9" + i + " " + id);
        assert.equal(row("48").bind, group + ",start");
        assert.equal(row("68").bind, group + ",bpm_tap");
        assert.equal(row("50").bind, group + ",memory_loop_arm");
        assert.notEqual(row("47")?.bind, group + ",reverseroll");
        assert.equal(row("35").bind, group + ",quantize");
        assert.equal(row("38").bind, group + ",reverse");
        for (const [id, key] of [["47", "play_indicator"], ["48", "cue_indicator"], ["50", "active_loop_end"]]) {
            assert.deepEqual(outputs.filter(r => (r.midi || controls[r.control].midi) === "9" + i + " " + id)
                .map(r => r.bind), [group + "," + key]);
        }
    });

    test("FLX10 deck " + (i + 1) + " slip reverse ends on release or after eight beats", () => {
        const {send, state, timers} = deck(i);
        state.bpm = 120;
        send("15");
        assert.equal(state.reverseroll, 1);
        assert.equal(timers.get(1).ms, 4000);
        send("15", 0);
        assert.equal(timers.size, 0);
        assert.equal(state.reverseroll, 0);
        send("15");
        timers.get(1).f();
        assert.equal(state.reverseroll, 0);
        send("15", 0);
        assert.equal(state.reverseroll, 0);
    });

    test("FLX10 deck " + (i + 1) + " shifted jog edits grid, JUMP jog seeks", () => {
        const {send, state, scratch} = deck(i);
        send("67");
        assert.equal(scratch.size, 0);
        send("1F", 74, "B");
        assert.ok(state.beats_set_bpm > 120 && state.beats_set_bpm < 121);
        send("1F", 54, "B");
        assert.ok(Math.abs(state.beats_set_bpm - 120) < 1e-6);
        send("26", 67, "B");
        assert.ok(state.beats_translate_by > 0);
        send("26", 58, "B");
        assert.ok(state.beats_translate_by < 0);
        assert.equal(state.jog_search, undefined);
        const before = {...state};
        state.bpmlock = 1;
        send("26", 71, "B");
        send("1F", 71, "B");
        assert.deepEqual(state, {...before, bpmlock: 1});
        send("29", 67, "B");
        assert.ok(state.jog_search > 0);
        send("36");
        assert.ok(scratch.has(i + 1));
        send("67", 0);
        assert.equal(scratch.size, 0);
    });

    test("FLX10 deck " + (i + 1) + " shifted OUT reloops only when a loop is available", () => {
        const {send, state, script} = deck(i);
        send("4D");
        assert.ok(!state.reloop_toggle);
        Object.assign(state, {loop_start_position: 1, loop_end_position: 3, play: 1});
        send("4D");
        assert.equal(state.reloop_toggle, 1);
        state.loop_enabled = 1;
        send("4D", 0);
        assert.equal(state.reloop_toggle, 0);
        assert.equal(script.loopAdjustOut[i], false);
        send("4D");
        assert.equal(script.loopAdjustOut[i], true);
        assert.equal(state.reloop_toggle, 0);
        assert.equal(state.play, 1);
    });
}
