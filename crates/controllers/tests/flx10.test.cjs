// Exercise the shipped FLX10 script without opening MIDI ports. For hardware
// verification and the Rust interpreter tests see docs/flx10-ipad.md.
const assert = require("node:assert/strict");
const test = require("node:test");
const fs = require("node:fs");
const path = require("node:path");
const vm = require("node:vm");

const read = file => fs.readFileSync(path.join(__dirname, "../../../res/controllers", file), "utf8");
const controls = JSON.parse(read("devices/Pioneer DDJ-FLX10.opendj-device")).controls;
const rows = JSON.parse(read("Pioneer-DDJ-FLX10.opendj-mapping")).rows;
const midi = row => row.midi || controls[row.control].midi;
const mapped = bytes => rows.filter(row => midi(row).split("+").includes(bytes));

function rig() {
    const state = new Map();
    const lights = [], writes = [];
    const engine = {
        getValue: (g, key) => state.get(g + key) ?? 0,
        setValue(g, key, v) {
            writes.push([g, key, +v]);
            state.set(g + key, +v);
        },
    };
    const ctx = {engine, midi: {sendShortMsg: (...args) => lights.push(args), routeNote() {}},
        script: {channelRegEx: /Channel(\d+)/, triggerControl: (g, k) => engine.setValue(g, k, 1)}};
    vm.runInNewContext(read("Pioneer-DDJ-FLX10-script.js"), ctx);
    const send = (bytes, value = 127) => {
        const [status, note] = bytes.split(" ").map(n => parseInt(n, 16));
        const bound = mapped(bytes).filter(r => r.js);
        assert.equal(bound.length, 1, bytes);
        const row = bound[0];
        ctx.PioneerDDJFLX10[row.js.split(".")[1]](status & 15, note, value, status, row.group);
    };
    return {send, lights, writes, get: engine.getValue, set: engine.setValue, script: ctx.PioneerDDJFLX10};
}

test("FLX10 controls resolve and every JS row has a handler", () => {
    const {script} = rig();
    for (const r of rows) {
        assert.ok(midi(r));
        if (r.js) assert.equal(typeof script[r.js.split(".")[1]], "function", r.js);
    }
});

test("FLX10 BEAT SYNC toggles the live deck state and immediately updates both lights", () => {
    const {send, get, set, script, lights, writes} = rig();
    for (let d = 0; d < 4; d++) {
        const group = "[Channel" + (d + 1) + "]";
        const sync = "9" + d + " 58";
        const lamp = value => {
            for (const [status, note] of [[0x90 + d, 0x58], [0x9F, 0x1C + d]]) {
                assert.equal(lights.findLast(([s,n]) => s === status && n === note)?.[2], value);
            }
        };
        send(sync);
        assert.equal(get(group, "sync_enabled"), 1);
        lamp(127);
        send(sync, 0);
        set(group, "play", 0);
        set(group, "jog", -0.1);
        set(group, "jog", 0);
        lamp(127);
        const beforeOff = writes.length;
        send(sync);
        lamp(0);
        send("9" + d + " 78");
        send("9" + d + " 78", 0);
        script.syncPressed(d, 0x58, 64, 0x80 + d, group);
        assert.equal(get(group, "sync_enabled"), 0);
        assert.deepEqual(writes.slice(beforeOff), [[group, "sync_enabled", 0]]);
        lamp(0);
        set(group, "sync_enabled", 1);
        send(sync);
        send(sync, 0);
        assert.equal(get(group, "sync_enabled"), 0);
        lamp(0);
        send("9" + d + " 5C");
        assert.equal(get(group, "sync_leader"), 2);
        assert.equal(get(group, "sync_enabled"), 0);
    }
});

test("CALL, MEMORY, DELETE, vinyl, reverse and queue bindings", () => {
    for (let d = 0; d < 4; d++) {
        for (const [note, key] of Object.entries({"51":"memory_prev","53":"memory_next",
            "3D":"memory_set","3E":"memory_delete","17":"vinyl_mode","38":"reverse"})) {
            const [row] = mapped("9" + d + " " + note);
            assert.equal(row?.bind, "[Channel" + (d + 1) + "]," + key);
        }
    }
    assert.equal(mapped("96 67")[0]?.bind, "[Library],AutoDjAddBottom");
});

test("shifted jumps move sixteen beats, PAGE is independent per deck", () => {
    const {send,get} = rig();
    for (let d = 0; d < 4; d++) {
        const group = "[Channel" + (d + 1) + "]";
        send("9" + d + " 61");
        assert.equal(get(group,"beatjump"), -16);
        send("9" + d + " 62");
        assert.equal(get(group,"beatjump"), 16);
    }
    send("90 2E");
    send("90 2E",0);
    send("97 21");
    send("99 21");
    assert.equal(get("[Channel1]", "beatjump"), 16);
    assert.equal(get("[Channel2]", "beatjump"), 1);
    send("90 26");
    send("97 27");
    assert.equal(get("[Channel1]", "beatjump"), 8);
});

test("tempo range requests use the speed-preserving engine action", () => {
    const {send,get,set} = rig();
    for (const [before,after] of [[.06,.1],[.1,.16],[.16,1],[1,.06]]) {
        set("[Channel3]","rateRange",before);
        send("92 60");
        send("92 60",0);
        assert.equal(get("[Channel3]","rate_range_set"),after);
        assert.equal(get("[Channel3]","rateRange"),before);
    }
});

test("JUMP jog platter and BEAT FX AUTO/TAP accept their own MIDI messages", () => {
    const {send,get,writes} = rig();
    send("B2 29", 67);
    assert.ok(get("[Channel3]","jog_search") > 0);
    send("94 66");
    send("94 6B");
    const fx = "[EffectRack1_EffectUnit5]";
    assert.deepEqual(writes.slice(-4), [
        [fx,"bpm_auto",1], [fx,"bpm_auto",0], [fx,"bpm_tap",1], [fx,"bpm_tap",0],
    ]);
});

test("SAMPLER VOL sets all sixteen slots from both CC bytes", () => {
    const {send,get} = rig();
    for (const v of [0x3fff, 0x2000, 1, 0]) {
        send("B6 03",v >> 7);
        send("B6 23",v & 127);
        for (let i=1; i<=16; i++) assert.equal(get("[Sampler" + i + "]","volume"), v / 16383);
    }
});

test("part ISO only affects the designated channel and its available stems", () => {
    const {send,get,set,lights} = rig();
    const group = "[Channel4]";
    set(group,"stem_count",5);
    send("93 39");
    send("93 39",0);
    assert.deepEqual(lights.at(-1),[0x93,0x39,127]);
    for (const [cc, low, parts] of [["07","27",[2,3]],["0B","2B",[4]],["0F","2F",[1,5]]]) {
        send("B3 " + cc,64);
        send("B3 " + low,0);
        for (const n of parts) {
            assert.equal(get("[Channel4_Stem" + n + "]","volume"),1);
            assert.equal(get("[Channel2_Stem" + n + "]","volume"),0);
        }
    }
    send("93 39");
    assert.deepEqual(lights.at(-1),[0x93,0x39,0]);
});

test("stem pad 7 enables echo-out and pressing the vocal twice restores dry sound", () => {
    const {send,get,set,script} = rig();
    set("[Channel1]", "stem_count", 5);
    script.keyboardStems["[Channel1]"] = true;
    send("97 46");
    assert.equal(get("[Channel1]", "stem_fx_mode"),1);
    for (const state of [1,0]) {
        send("97 40");
        send("97 40",0);
        assert.equal(get("[Channel1_Stem4]", "mute"),state);
        assert.equal(get("[QuickEffectRack1_[Channel1_Stem4]]", "enabled"),state);
    }
});

test("iPad KEYBOARD requests separation on entry and track replacement, without muting unready audio", () => {
    const {send, set, get, script, writes, lights} = rig();
    const deck = "[Channel1]";
    set("[Master]", "tablet_stems", 1);
    set(deck, "track_loaded", 1);
    set(deck, "pad_slot_5", 7);
    send("90 69");
    assert.equal(get(deck, "prepare_stems"), 0);
    send("90 69");
    assert.equal(get(deck, "prepare_stems"), 1);
    set(deck, "prepare_stems", 0);
    set(deck, "stem_busy", 1);
    set(deck, "stem_count", 5);
    send("97 40");
    send("98 42");
    assert.equal(get(deck, "prepare_stems"), 0);
    assert.ok(!writes.some(([, key]) => key === "mute"));
    assert.equal(script.stemPadLit(deck, 4), false);
    set(deck, "stem_ready", 1);
    script.stemCountChanged(1, deck, "stem_ready");
    assert.ok(lights.some(([s, n, v]) => s === 0x97 && n === 0x40 && v > 0));
    send("97 40");
    assert.equal(get("[Channel1_Stem4]", "mute"), 1);
    // Replacement may arrive before the outgoing deck's busy flag clears.
    assert.equal(get(deck, "stem_busy"), 1);
    set(deck, "stem_ready", 0);
    set(deck, "stem_count", 0);
    script.stemCountChanged(0, deck, "stem_count");
    assert.equal(get(deck, "prepare_stems"), 1);
    assert.equal(get("[Channel2]", "prepare_stems"), 0);
});

test("tablet ACTIVE PART and Part ISO request preparation and leave unready channels alone", () => {
    const {send, set, get, writes, lights} = rig();
    set("[Master]", "tablet_stems", 1);
    for (const [channel, note] of ["0D", "0E", "0F", "39"].entries()) {
        const deck = "[Channel" + (channel + 1) + "]";
        set(deck, "stem_count", 5);
        send("9" + channel + " " + note, 0);
        assert.equal(get(deck, "prepare_stems"), 0);
        send("9" + channel + " " + note);
        assert.equal(get(deck, "prepare_stems"), 1);
    }
    assert.ok(!lights.some(([, n, v]) => n >= 13 && n <= 15 && v !== 0));
    send("B3 0F", 64);
    send("B3 2F", 0);
    assert.ok(!writes.some(([, key]) => key === "mute" || key === "volume"));
    set("[Channel4]", "stem_ready", 1);
    send("B3 0F", 64);
    send("B3 2F", 0);
    for (const n of [1, 5]) assert.equal(get("[Channel4_Stem" + n + "]", "volume"), 1);
});

test("three ACTIVE PART buttons respect linked drums, separate vocal and grouped bass + instruments", () => {
    for (const count of [4, 5]) {
        const {send, set, get, lights, script} = rig();
        const deck = "[Channel1]";
        set("[Master]", "tablet_stems", 1);
        set(deck, "stem_ready", 1);
        set(deck, "stem_count", count);
        const mutes = () => [1, 2, 3, 4, 5].map(n => get("[Channel1_Stem" + n + "]", "mute"));
        send("90 0E");
        assert.deepEqual(mutes(), [0, 0, 0, 1, 0]);
        set("[Channel1_Stem2]", "mute", 1);
        send("90 0F");
        assert.deepEqual(mutes(), [0, 1, 1, 1, 0]);
        send("90 0F");
        assert.deepEqual(mutes(), [0, 0, 0, 1, 0]);
        send("90 0D");
        assert.deepEqual(mutes(), [1, 0, 0, 1, count === 5 ? 1 : 0]);
        set("[Channel1_Stem5]", "mute", 0);
        script.activePartLights(deck);
        assert.deepEqual(lights.slice(-3)[0], [0x90, 0x0d, 0]);
        assert.equal(script.stemPadLit(deck, 5), false);
        send("90 0D");
        assert.deepEqual(mutes(), [0, 0, 0, 1, 0]);
    }
});

test("SHIFT solos vocals, instruments, bass or the whole kit, and clears prior stem effects", () => {
    const {send, set, get, script} = rig();
    set("[Master]", "tablet_stems", 1);
    set("[Channel1]", "stem_ready", 1);
    set("[Channel1]", "stem_count", 5);
    script.keyboardStems["[Channel1]"] = true;
    for (const [note, solo] of [["40", [4]], ["41", [3]], ["42", [2]], ["44", [1, 5]], ["45", [1, 5]]]) {
        set("[QuickEffectRack1_[Channel1_Stem1]]", "enabled", 1);
        send("98 " + note);
        const playing = [1, 2, 3, 4, 5].filter(n => get("[Channel1_Stem" + n + "]", "mute") === 0);
        assert.deepEqual(playing, solo);
        assert.equal(get("[QuickEffectRack1_[Channel1_Stem1]]", "enabled"), 0);
    }
});

test("desktop does not require tablet readiness controls or trigger preparation", () => {
    const {send, set, get, script} = rig();
    send("90 0E");
    assert.equal(get("[Channel1_Stem4]", "mute"), 1);
    set("[Channel1]", "stem_count", 5);
    script.keyboardStems["[Channel1]"] = true;
    send("97 40");
    assert.equal(get("[Channel1_Stem4]", "mute"), 0);
    assert.equal(get("[Channel1]", "prepare_stems"), 0);
});

test("crossfader starts only loaded, paused, assigned decks and back-cues its own starts", () => {
    const {send,set,get} = rig();
    set("[Mixer]","crossfader_enabled",1);
    set("[Channel1]","orientation",2);
    set("[Channel1]","track_loaded",1);
    set("[Channel2]","orientation",1);
    set("[Channel2]","track_loaded",1);
    function sweep(value) {
        // The plain binding delivers the new value before the observer sees it.
        set("[Master]","crossfader",value);
        send("B6 3F",0);
    }
    sweep(-1);
    send("91 3F");
    sweep(0);
    assert.equal(get("[Channel1]","play"),1);
    assert.equal(get("[Channel2]","play"),0);
    assert.equal(get("[Channel3]","play"),0);
    sweep(-1);
    assert.equal(get("[Channel1]","cue_gotoandstop"),1);
    assert.equal(get("[Channel2]","cue_gotoandstop"),0);
    send("91 3F",0);
    set("[Channel1]","play",0);
    sweep(0);
    assert.equal(get("[Channel1]","play"),0);
    set("[Mixer]","crossfader_enabled",0);
    send("90 3F");
    sweep(-1);
    sweep(0);
    assert.equal(get("[Channel1]","play"),0);
    set("[Mixer]","crossfader_enabled",1);
    set("[Mixer Profile]","xFaderReverse",1);
    sweep(1);
    sweep(0);
    assert.equal(get("[Channel1]","play"),1);
});

test("jog adjusts loop boundaries in seconds and 4 BEAT resets the length when entering", () => {
    const {send,get,set} = rig();
    const g = "[Channel1]";
    set(g,"beatloop_size",16);
    send("90 14");
    assert.equal(get(g,"beatloop_size"),4);
    assert.equal(get(g,"beatloop_activate"),1);
    send("90 14",0);
    set(g,"duration",120);
    set(g,"loop_enabled",1);
    set(g,"loop_start_position",4);
    set(g,"loop_end_position",6);
    send("90 4C");
    send("B0 21",72);
    assert.equal(get(g,"saved_loop_start"),4.0025);
    assert.equal(get(g,"saved_loop_end"),6);
    send("90 4D");
    send("B0 21",56);
    assert.equal(get(g,"saved_loop_start"),4);
    assert.equal(get(g,"saved_loop_end"),5.9975);
    assert.equal(get(g,"play"),0);
});

test("VIEW on either side toggles the live library once, including after a touch close", () => {
    const {send, set, get} = rig();
    const key = "maximize_library";
    for (const expected of [1, 0, 1]) {
        send("96 7A");
        send("96 7A", 0);
        assert.equal(get("[Master]", key), expected);
    }
    set("[Master]", key, 0);
    send("96 7A");
    assert.equal(get("[Master]", key), 1);
});

test("shifted browse notes are distinct, even when SHIFT releases first", () => {
    const {send, get, writes} = rig();
    for (const [note, key] of [["68","RelatedTracks"],["66","PlaylistPalette"]]) {
        send("96 " + note);
        send("96 " + note, 0);
        assert.equal(get("[Library]", key), 1);
        assert.equal(get("[Master]", "maximize_library"), 0);
    }
    for (const [i,note] of ["5D","6D","5E","6F"].entries()) {
        send("96 " + note);
        send("96 " + note, 0);
        assert.equal(get("[Channel" + (i+1) + "]","LoadSelectedTrack"), 0);
    }
    assert.equal(writes.filter(x => x[1] === "GoToItem").length,4);
});
