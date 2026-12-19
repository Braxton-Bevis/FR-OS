// Replay the DDJ-FLX10 MIDI list, F1–F7 and F11–F16, through the packaged
// device and mapping. The Rust mappings test covers real engine controls.
const assert = require("node:assert/strict");
const {test} = require("node:test");
const fs = require("node:fs");
const path = require("node:path");
const vm = require("node:vm");

const read = file => fs.readFileSync(path.join(__dirname, "../../../res/controllers", file), "utf8");
const {controls} = JSON.parse(read("devices/Pioneer DDJ-FLX10.opendj-device"));
const {rows} = JSON.parse(read("Pioneer-DDJ-FLX10.opendj-mapping"));
const unit = "[EffectRack1_EffectUnit5]";
const slot = "[EffectRack1_EffectUnit5_Effect1]";
const color = deck => "[QuickEffectRack1_[Channel" + deck + "]]";

function fixture() {
    const state = new Map(), leds = new Map();
    const set = (group, key, value) => state.set(group + key, +value);
    const get = (group, key) => state.get(group + key) ?? 0;
    const engine = {getValue: get, setValue: set, setParameter: set};
    const midi = {sendShortMsg: (s, n, v) => leds.set(s * 256 + n, v)};
    const ctx = {engine, midi};
    vm.runInNewContext(read("Pioneer-DDJ-FLX10-script.js"), ctx);
    const fx = ctx.PioneerDDJFLX10;
    const send = (s, n, v = 127) => {
        const msg = [s, n].map(b => b.toString(16).padStart(2, "0").toUpperCase()).join(" ");
        const matches = rows.filter(r => (r.midi || controls[r.control].midi).split("+").includes(msg));
        assert.equal(matches.length, 1, msg);
        const [row] = matches;
        assert.ok(row.js, msg);
        fx[row.js.split(".")[1]](s & 15, n, v, s, row.group);
    };
    set(unit, "enabled", 1);
    set(unit, "route", 6);
    set(slot, "loaded_effect", 1);
    return {send, set, get, fx, lamp: (s, n) => leds.get(s * 256 + n)};
}

test("F15 LEVEL/DEPTH uses the full pair and never waits for pickup", () => {
    const {send, set, get} = fixture();
    set(slot, "meta", 0.5);
    send(0xb4, 0x22, 77); // unmatched fine byte
    for (const v of [0, 1, 128, 129, 8192, 16382, 16383]) {
        const old = get(slot, "meta");
        send(0xb4, 0x02, v >> 7);
        assert.equal(get(slot, "meta"), old);
        send(0xb4, 0x22, v & 127);
        assert.equal(get(slot, "meta"), v / 16383);
    }
});

test("F1 COLOR is independent per channel with an exact dry center", () => {
    const {send, get} = fixture();
    for (let d = 1; d <= 4; d++) send(0xb6, 0x16 + d, 10 * d);
    for (let d = 4; d > 0; d--) {
        send(0xb6, 0x36 + d, d);
        assert.ok(Math.abs(get(color(d), "super1") - (1280 * d + d) / 16383) < 0.0001);
        send(0xb6, 0x16 + d, 64);
        send(0xb6, 0x36 + d, 0);
        assert.equal(get(color(d), "super1"), 0.5);
    }
});

test("F2–F7 repeated COLOR buttons bypass all four channels and LEDs include FILTER and SHIFT", () => {
    const {send, get, fx, lamp} = fixture();
    for (const [n, preset] of [2, 3, 5, 6, 4, 1].entries()) {
        for (const shift of [0, 8]) {
            send(0x96, n + shift);
            send(0x96, n + shift, 0);
            fx.colorFxLights();
            for (let d = 1; d <= 4; d++) {
                assert.equal(get(color(d), "loaded_chain_preset"), shift ? 0 : preset);
            }
            for (let i = 0; i < 6; i++) {
                const level = !shift && i === n ? 127 : 0;
                assert.equal(lamp(0x96, i), level);
                assert.equal(lamp(0x96, i + 8), level);
            }
        }
    }
});

test("F13 SELECT uses the available DSPs and ECHO clears the tablet's Ping Pong", () => {
    const {send, set, get} = fixture();
    set(slot, "parameter3", 1);
    for (const [i, kind] of [18, 1, 27, 12, 2, 7, 25, 4, 6, 24, 36, 8, 25, 25].entries()) {
        send(0x94, 0x20 + i);
        send(0x94, 0x20 + i, 0);
        assert.equal(get(slot, "loaded_effect"), kind);
        if (i === 1) assert.equal(get(slot, "parameter3"), 0);
    }
});

test("F11/F12 change reverb size and F14 never routes MIC or SAMPLER to master", () => {
    const {send, set, get} = fixture();
    send(0x94, 0x24);
    set(slot, "parameter1", 0.5);
    send(0x94, 0x4b);
    assert.ok(get(slot, "parameter1") > 0.5);
    send(0x94, 0x4a);
    assert.ok(Math.abs(get(slot, "parameter1") - 0.5) < 1e-6);
    for (const [n, route] of [1, 2, 3, 4, 6, 0, 0].entries()) {
        send(0x94, 0x10 + n);
        send(0x94, 0x10 + n, 0);
        assert.equal(get(unit, "route"), route);
    }
});

test("F16 toggles once, restores the rack, respects the channel and follows a touch change", () => {
    const {send, set, get, fx, lamp} = fixture();
    set(unit, "enabled", 0);
    send(0x94, 0x47);
    send(0x94, 0x47, 0);
    assert.equal(get(unit, "enabled"), 1);
    assert.equal(get(slot, "enabled"), 1);
    fx.beatFxLights();
    assert.equal(lamp(0x94, 0x47), 127);
    set(slot, "enabled", 0);
    fx.beatFxLights();
    assert.equal(lamp(0x94, 0x47), 0);
    send(0x94, 0x15);
    send(0x94, 0x47);
    assert.equal(get(slot, "enabled"), 0);
    send(0x94, 0x43);
    assert.equal(lamp(0x94, 0x43), 127);
    send(0x94, 0x43, 0);
    assert.equal(lamp(0x94, 0x43), 0);
});
