// Exercise the shipped P9-P14 bindings, including routeNote's input and LED direction.
const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const vm = require("node:vm");
const read = file => fs.readFileSync(path.join(__dirname, "../../../res/controllers", file), "utf8");
const {controls} = JSON.parse(read("devices/Pioneer DDJ-FLX10.opendj-device"));
const {rows} = JSON.parse(read("Pioneer-DDJ-FLX10.opendj-mapping"));
const bindings = new Map();
for (const row of rows.filter(r => r.js)) {
    for (const bytes of (row.midi || controls[row.control].midi).split("+")) {
        const [s,n] = bytes.split(" ").map(v => parseInt(v, 16));
        bindings.set(s * 128 + n, row);
    }
}

const group = d => "[Channel" + (d + 1) + "]";
const slot = (d, n = 1) => "[EffectRack1_EffectUnit" + (6 + d) + "_Effect" + n + "]";
function rig() {
    const state = new Map(), routes = new Map(), lights = new Map(), connections = new Map();
    const note = (s, n) => routes.get((s & 15) * 128 + n) ?? n;
    const engine = {
        getValue: (g,k) => state.get(g+k) ?? 0,
        setValue: (g,k,v) => state.set(g+k,+v),
        makeConnection(g,k,callback) {
            const watchers = connections.get(g+k) || [];
            watchers.push(callback);
            connections.set(g+k, watchers);
            return {trigger() { callback(engine.getValue(g,k),g,k); }};
        },
        beginTimer() { return 1; },
        softTakeover() {},
        stopTimer() {},
    };
    const midi = {
        routeNote: (ch, from, to) => routes.set(ch * 128 + from, to),
        sendShortMsg: (status, n, v) => lights.set(status * 128 + n, v),
    };
    const ctx = {engine, midi, script: {channelRegEx: /Channel(\d+)/, samplerRegEx: /Sampler(\d+)/}};
    vm.runInNewContext(read("Pioneer-DDJ-FLX10-script.js"), ctx);
    const mapping = ctx.PioneerDDJFLX10;
    for (const deck of mapping.decks) {
        [0,1,2,3,7,6,5,8].forEach((p,i) => engine.setValue(deck, "pad_slot_" + (i + 1), p));
        mapping.routePads(deck);
    }
    const send = (s, n, v = 127) => {
        const status = s | 0x10;
        const control = note(s,n);
        const row = bindings.get(status * 128 + control);
        assert.ok(row, "missing handler for " + s.toString(16) + " " + n.toString(16));
        mapping[row.js.split(".")[1]](s & 15, control, v, s, row.group);
    };
    const led = (s,n) => lights.get(s * 128 + note(s,n));
    const notify = (g,k,v) => {
        engine.setValue(g,k,v);
        assert.ok(connections.has(g+k), "missing subscription to " + g + k);
        for (const callback of connections.get(g+k)) callback(v,g,k);
    };
    return {send, led, mapping, notify, get: engine.getValue, set: engine.setValue};
}

test("FLX10 alternate mode stays selected on release with its own LED on all four decks", () => {
    const {send, get, led} = rig();
    for (let d = 0; d < 4; ++d) {
        const deck = 0x90 + d;
        const modes = [0x1B,0x1E,0x20,0x22,0x69,0x6B,0x6D,0x6F];
        modes.forEach((key, tab) => {
            if (tab >= 4) send(deck, 0x3F);
            send(deck,key);
            send(deck,0x3F,0);
            send(deck,key,0);
            assert.equal(get(group(d),"pad_tab"),tab);
            for (const note of modes) assert.equal(led(deck,note),note === key ? 127 : 0);
        });
    }
});

test("SHIFT with a plain pad mode note selects the second mode only on that side", () => {
    const {send, get} = rig();
    send(0x90,0x3F);
    send(0x90,0x1E);
    send(0x91,0x1E);
    assert.equal(get(group(0),"pad_tab"),5);
    assert.equal(get(group(1),"pad_tab"),1);
    send(0x80,0x3F,64);
    send(0x97,0x10);
    assert.equal(get(slot(0),"loaded_effect"),8);
    send(0x97,0x10,0);
    send(0x90,0x1E);
    assert.equal(get(group(0),"pad_tab"),1);
});

test("both Pad FX modes, PAGE arrows and shifted MIDI channels reach all 32 effects", () => {
    const {send, get, led} = rig();
    const banks = [
        [1,2,3,3,4,6,5,1], [39,14,18,19,13,16,27,34],
        [8,7,9,10,11,12,7,2], [36,17,26,35,38,37,30,31],
    ];
    for (let d = 0; d < 4; ++d) {
        const deck = 0x90 + d, pads = 0x97 + d * 2;
        banks.forEach((ids, bank) => {
            const second = bank > 1;
            send(deck, second ? 0x6B : 0x1E);
            const prev = second ? 0x29 : 0x25;
            send(deck, prev + (bank & 1) * 8);
            assert.equal(get(group(d),"pad_tab"),second ? 5 : 1);
            assert.equal(get(group(d),"pad_fx_bank"),bank);
            assert.equal(led(deck,prev),(bank & 1) ? 127 : 0);
            assert.equal(led(deck,prev + 8),(bank & 1) ? 0 : 127);
            ids.forEach((id,pad) => {
                const note = (second ? 0x50 : 0x10) + (bank & 1) * 8 + pad;
                const resting = led(pads,note);
                assert.ok(resting > 0 && resting < 127);
                send(pads + 1,note);
                assert.equal(get(slot(d),"loaded_effect"),id);
                assert.equal(get(slot(d),"enabled"),1);
                assert.equal(get(group(d),"pad_fx_held"),1 << pad);
                assert.equal(led(pads,note),127);
                assert.equal(led(pads + 1,note),127);
                send(pads - 16,note,64);
                assert.equal(get(slot(d),"enabled"),0);
                assert.equal(get(group(d),"pad_fx_held"),0);
                assert.equal(led(pads,note),resting);
            });
        });
    }
});

test("Pad FX release is per pad, ignores reserved slots and clears on page, track and disconnect", () => {
    const {send, get, set, mapping} = rig();
    set(slot(0),"enabled",1); // touch owns this slot
    send(0x90,0x1E);
    send(0x97,0x10);
    send(0x97,0x11);
    send(0x97,0x12);
    assert.equal(get(group(0),"pad_fx_held"),3);
    assert.equal(get(slot(0,2),"loaded_effect"),1);
    assert.equal(get(slot(0,3),"loaded_effect"),2);
    send(0x97,0x10,0);
    assert.equal(get(slot(0,2),"enabled"),0);
    assert.equal(get(slot(0,3),"enabled"),1);
    send(0x90,0x2D);
    assert.equal(get(slot(0,3),"enabled"),0);
    send(0x97,0x18);
    assert.equal(get(slot(0,2),"loaded_effect"),39);
    mapping.padFxTrackChanged(1,group(0));
    assert.equal(get(slot(0,2),"enabled"),0);
    assert.equal(get(group(0),"pad_fx_held"),0);
    assert.equal(get(slot(0),"enabled"),1);
    send(0x97,0x18);
    mapping.shutdown();
    assert.equal(get(slot(0,2),"enabled"),0);
    assert.equal(get(group(0),"pad_fx_held"),0);
    assert.equal(get(slot(0),"enabled"),1);
});

test("Beat Loop and Beat Jump use both banks and respond while SHIFT stays down", () => {
    const {send, get, set, led, mapping} = rig();
    for (let d = 0; d < 4; ++d) {
        const deck = 0x90 + d, pads = 0x97 + d * 2, g = group(d);
        send(deck,0x6D);
        send(pads + 1,0x66);
        assert.equal(get(g,"beatloop_size"),1);
        set(g,"loop_enabled",1);
        mapping.loopPadLights(1,g);
        assert.equal(led(pads,0x66),37);
        assert.equal(led(pads + 1,0x66),37);
        send(deck,0x32);
        assert.equal(led(pads,0x6E),0);
        set(g,"loop_enabled",0);
        send(pads + 1,0x68);
        assert.equal(get(g,"beatloop_size"),4);
        send(pads,0x6F);
        assert.equal(get(g,"beatloop_size"),512);
        send(deck,0x2A);
        send(pads,0x67);
        assert.equal(get(g,"beatloop_size"),2);
        send(deck,0x20);
        send(deck,0x2E);
        send(pads + 1,0x29);
        assert.equal(get(g,"beatjump"),16);
    }
});

test("KEY SHIFT and KEYBOARD start at the rekordbox default and can page below the root note", () => {
    const {send, get, set, led} = rig();
    send(0x90,0x6F);
    send(0x97,0x70);
    assert.equal(get(group(0),"pitch_adjust"),4);
    send(0x90,0x33);
    send(0x98,0x79);
    assert.equal(get(group(0),"pitch_adjust"),-3);
    send(0x90,0x2B);
    send(0x97,0x74);
    assert.equal(get(group(0),"pitch_adjust"),0);
    set(group(0),"hotcue_3_status",1);
    send(0x90,0x69);
    assert.ok(led(0x97,0x42)>0);
    send(0x97,0x42);
    assert.equal(get(group(0),"hotcue_focus"),3);
    send(0x97,0x42,0);
    send(0x97,0x41);
    assert.equal(get(group(0),"pitch_adjust"),5);
    send(0x90,0x30);
    send(0x97,0x48);
    assert.equal(get(group(0),"pitch_adjust"),-4);
    send(0x90,0x28);
    send(0x97,0x45);
    assert.equal(get(group(0),"pitch_adjust"),1);
});

test("a SHIFT change during a held pad cannot leave hot cues or samples down", () => {
    const {send, get, set} = rig();
    send(0x90,0x2C);
    send(0x97,0x08);
    assert.equal(get(group(0),"hotcue_9_activate"),1);
    send(0x90,0x24);
    send(0x88,0x08,64);
    assert.equal(get(group(0),"hotcue_9_activate"),0);
    assert.equal(get(group(0),"hotcue_1_clear"),0);
    set("[Sampler9]","track_loaded",1);
    send(0x90,0x2F);
    send(0x97,0x38);
    assert.ok(get("[Sampler9]","cue_gotoandplay"));
    send(0x90,0x27);
    send(0x98,0x38,0);
    assert.equal(get("[Sampler9]","cue_gotoandplay"),0);
});

test("Beat Jump PAGE state and lamps stay per deck", () => {
    const {send, get, led} = rig();
    send(0x90,0x20);
    send(0x90,0x2E);
    send(0x91,0x20);
    send(0x91,0x26);
    assert.equal(get(group(0),"pad_jump_page"),2);
    assert.equal(get(group(1),"pad_jump_page"),0);
    assert.equal(led(0x90,0x2E),0);
    assert.equal(led(0x91,0x26),0);
    send(0x90,0x26);
    assert.equal(get(group(0),"pad_jump_page"),1);
    assert.equal(get(group(0),"pad_tab"),2);
});

test("SHIFT + Sampler stops a playing sample without ejecting the paused slot", () => {
    const {send, get, set} = rig();
    set("[Sampler1]","track_loaded",1);
    set("[Sampler1]","play",1);
    send(0x98,0x30);
    assert.ok(get("[Sampler1]","cue_gotoandstop"));
    send(0x98,0x30,0);
    set("[Sampler1]","play",0);
    send(0x98,0x30);
    assert.equal(get("[Sampler1]","eject"),0);
});

test("Note Off velocity and stale mode releases cannot change a page", () => {
    const {send, get, led} = rig();
    send(0x90,0x1E);
    send(0x90,0x6B);
    send(0x80,0x1E,64);
    send(0x80,0x31,64);
    assert.equal(get(group(0),"pad_fx_bank"),2);
    assert.equal(led(0x90,0x1E),0);
    assert.equal(led(0x90,0x6B),127);
    send(0x80,0x2C,64);
    assert.equal(get(group(0),"hotcue_page"),0);
});

test("touch and hardware can hold the same pad without double loading or cutting each other off", () => {
    const {send, get, set, led, mapping} = rig();
    const g = group(0);
    const touch = value => {
        set(g,"pad_fx_touch",value);
        mapping.padFxTouch(value,g);
    };
    send(0x90,0x6B);
    send(0x90,0x31);
    for (const hardwareFirst of [true, false]) {
        if (hardwareFirst) send(0x97,0x5B);
        touch(28);
        if (!hardwareFirst) send(0x98,0x5B);
        assert.equal(get(slot(0),"loaded_effect"),35);
        assert.equal(get(slot(0),"enabled"),1);
        assert.equal(get(slot(0,2),"enabled"),0);
        assert.equal(get(g,"pad_fx_held"),8);
        if (hardwareFirst) send(0x97,0x5B,0);
        else touch(0);
        assert.equal(get(slot(0),"enabled"),1);
        assert.equal(get(g,"pad_fx_held"),8);
        assert.equal(led(0x97,0x5B),127);
        if (hardwareFirst) touch(0);
        else send(0x97,0x5B,0);
        assert.equal(get(slot(0),"enabled"),0);
        assert.equal(get(g,"pad_fx_held"),0);
    }
});

test("touching a new pad replaces the previous touch and stale touches cannot activate a different bank", () => {
    const {send, get, set, mapping} = rig();
    const g = group(2);
    const touch = value => {
        set(g,"pad_fx_touch",value);
        mapping.padFxTouch(value,g);
    };
    touch(1); // initially HOT CUE
    assert.equal(get(slot(2),"enabled"),0);
    send(0x92,0x1E);
    touch(9); // wrong page
    assert.equal(get(slot(2),"enabled"),0);
    send(0x9B,0x10);
    touch(2);
    assert.equal(get(g,"pad_fx_held"),3);
    touch(4);
    assert.equal(get(g,"pad_fx_held"),9);
    assert.equal(get(slot(2,2),"loaded_effect"),3);
    touch(0);
    assert.equal(get(g,"pad_fx_held"),1);
    assert.equal(get(slot(2),"enabled"),1);
    send(0x92,0x2D);
    assert.equal(get(g,"pad_fx_held"),0);
    touch(9);
    assert.equal(get(slot(2),"loaded_effect"),39);
    mapping.padFxTrackChanged(1,g);
    assert.equal(get(g,"pad_fx_touch"),0);
    assert.equal(get(slot(2),"enabled"),0);
    touch(9);
    send(0x92,0x22);
    assert.equal(get(g,"pad_fx_touch"),0);
    assert.equal(get(g,"pad_fx_held"),0);
    touch(9);
    assert.equal(get(slot(2),"enabled"),0);
    send(0x92,0x1E);
    touch(9);
    mapping.shutdown();
    assert.equal(get(g,"pad_fx_touch"),0);
    assert.equal(get(slot(2),"enabled"),0);
});

test("mapping initialization connects all touch controls, samples and engine-triggered resets", () => {
    const {mapping, send, get, notify} = rig();
    mapping.init();
    for (let d = 0; d < 4; ++d) {
        const g = group(d);
        assert.equal(get(g,"sampler_page"),d & 1);
        assert.equal(get(g,"pad_jump_page"),1);
        send(0x90 + d,0x6B);
        notify(g,"pad_fx_touch",17);
        assert.equal(get(slot(d),"loaded_effect"),8);
        assert.equal(get(g,"pad_fx_held"),1);
        notify(slot(d),"enabled",0);
        assert.equal(get(g,"pad_fx_touch"),0);
        assert.equal(get(g,"pad_fx_held"),0);
        notify(g,"pad_fx_touch",18);
        notify(g,"track_loaded",1);
        assert.equal(get(slot(d),"enabled"),0);
        assert.equal(get(g,"pad_fx_held"),0);
    }
});

test("releasing SHIFT on the other layer of one side clears only that physical key", () => {
    const {send, get, mapping} = rig();
    send(0x90,0x3F);
    send(0x91,0x3F);
    send(0x92,0x1E);
    assert.equal(get(group(2),"pad_tab"),5);
    send(0x92,0x3F,0);
    send(0x90,0x1E);
    assert.equal(get(group(0),"pad_tab"),1);
    assert.equal(mapping.shifted(),true);
    send(0x93,0x3F,0);
    assert.equal(mapping.shifted(),false);
});
