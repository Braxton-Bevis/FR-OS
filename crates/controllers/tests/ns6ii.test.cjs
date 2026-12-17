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

// Read each loop page's initial value from the same settings shipped to the app.
function defaultSize(variable) {
    const xml = mapping.settings.mixxx_xml.split('variable="' + variable + '"')[1].split('</option>')[0];
    return xml.match(/default="true">(-?\d+)<\/value>/)[1];
}

function rig({tablet = false} = {}) {
    const values = new Map();
    if (tablet) values.set("[Master]tablet_stems", 1);
    const messages = [];
    const writes = [];
    const timers = new Set();
    const watchers = new Map();
    let id = 0;
    const get = (group, key) => values.get(group+key) ??
        (key === "num_samplers" ? 16 : key === "volume" && group.includes("_Stem") ? 1 : 0);
    const set = (group, key, value) => {
        assert.ok(group.startsWith("[") && group.endsWith("]"), "Invalid group " + group);
        assert.ok(key && key !== "undefined" && !key.includes("NaN"), "Invalid key " + key);
        assert.ok(Number.isFinite(Number(value)), "Invalid value " + value);
        writes.push([group, key, Number(value)]);
        values.set(group+key, Number(value));
    };
    const native = {
        get, set, getParameter: get, setParameter: set, log() {},
        watch(group, key) { watchers.set(++id, [group, key]); return id; },
        unwatch(id) { watchers.delete(id); },
        softTakeover() {}, softTakeoverIgnoreNextValue() {},
        timerStart() { timers.add(++id); return id; },
        timerStop(n) { timers.delete(n); },
        send: msg => messages.push(Array.from(msg)),
        isScratching: () => false, scratchDisable() {},
    };
    const context = vm.createContext({});
    const hooks = vm.runInContext(prelude, context)(native, {
        useButtonBacklight: true, navEncoderAcceleration: 5,
        defaultLoopRootSize: defaultSize("defaultLoopRootSize"),
        defaultAutoLoopRootSize: defaultSize("defaultAutoLoopRootSize"),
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
    // Exercise the prelude's native callback path for engine/UI changes.
    function update(group, key, value) {
        set(group, key, value);
        for (const [id, [g, k]] of [...watchers]) {
            if (group === g && key === k) hooks.fire(id, value);
        }
    }
    function light(status, note) {
        return messages.findLast(m => m[0] === status && m[1] === note)?.[2];
    }
    return {context, send, tap, set, get, messages, writes, update, light,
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

test("NS6II VIEW, BROWSE, library focus and four LOAD buttons reach the tablet controls", () => {
    const {send, tap, get, writes} = rig();
    tap("9F 0E");
    assert.equal(get("[Master]", "maximize_library"), 1);
    tap("9F 0E");
    assert.equal(get("[Master]", "maximize_library"), 0);
    for (const [note, action] of [["06", "GoToItem"], ["11", "MoveFocusBackward"],
        ["0F", "MoveFocusForward"], ["1B", "AutoDjAddBottom"]]) {
        writes.length = 0;
        tap("9F " + note);
        assert.deepEqual(writes, [["[Library]", action, 1], ["[Library]", action, 0]]);
    }
    for (const [value, steps] of [[1, 1], [127, -1], [2, 2], [126, -2]]) {
        send("BF 00", value);
        assert.equal(get("[Library]", "MoveVertical"), steps);
        send("BF 01", value);
        assert.equal(get("[Library]", "MoveVertical"), 5 * steps);
    }
    for (let deck = 1; deck <= 4; deck++) {
        writes.length = 0;
        tap("9F 0" + (deck + 1));
        // The real host counts positive LoadSelectedTrack writes and ignores releases.
        assert.deepEqual(writes, [1, 0].map(value => ["[Channel" + deck + "]", "LoadSelectedTrack", value]));
    }
});

test("NS6II Shift sorts use controller_column IDs and stay shifted until both keys are up", () => {
    const {context, send, tap, get, writes, messages} = rig();
    // View, Back, Area and L. Prep. The tablet maps these to columns 2, 0, 3, 1.
    const sorts = [["13", "BPM", 15], ["12", "TITLE", 2], ["1E", "KEY", 20], ["14", "ARTIST", 1]];
    const verifySorts = () => {
        for (const [note, name, id] of sorts) {
            assert.equal(context.script.LIBRARY_COLUMNS[name], id);
            writes.length = 0;
            tap("9F " + note);
            assert.deepEqual(writes, [["[Library]", "sort_column_toggle", id]], name);
        }
    };
    // Dedicated alternate notes can arrive before a Shift status dump.
    verifySorts();
    tap("9F 0E");
    tap("9F 13");
    assert.equal(get("[Master]", "maximize_library"), 1);
    assert.deepEqual(messages.at(-1), [0x9F, 0x0E, 127], "VIEW stays lit after a BPM sort");
    tap("9F 0E");
    for (const side of [0, 1]) {
        const other = 1 - side;
        send("9" + side + " 20");
        verifySorts();
        send("9" + other + " 20");
        send("8" + side + " 20", 64);
        for (let d = 0; d < 4; d++) {
            assert.equal(context.NS6II.decks[d].isShifted, d % 2 === other);
        }
        verifySorts();
        for (let d = 0; d < 4; d++) {
            writes.length = 0;
            tap("9F 0" + (d + 2));
            assert.deepEqual(writes, [1, 0].map(v => ["[Channel" + (d + 1) + "]", "eject", v]));
        }
        send("9" + other + " 20", 0);
        assert.equal(context.NS6II.mixer.isShifted, false);
        tap("9F 0E");
        assert.equal(get("[Master]", "maximize_library"), 1);
        tap("9F 0E");
        assert.equal(get("[Master]", "maximize_library"), 0);
        send("9F 02");
        assert.equal(get("[Channel1]", "LoadSelectedTrack"), 1);
        send("8F 02", 64);
    }
});

test("NS6II strip scrubs while playing and commits only the last 14-bit position on lift", () => {
    const {send, get, set, writes, finishTimers} = rig({tablet: true});
    for (let i = 0; i < 4; i++) {
        const deck = "[Channel" + (i + 1) + "]";
        const strip = "B" + i + " ";
        const read = key => get(deck, key);
        set(deck, "play", 1);
        set(deck, "sync_enabled", 1);
        writes.length = 0;
        send(strip + "2B", 64);
        send(strip + "4B", 0);
        assert.equal(read("scrub_enable"), 1);
        assert.equal(read("scrub_position"), 0.5);
        send(strip + "2B", 32);
        send(strip + "4B", 64);
        assert.equal(read("scrub_position"), 0.25 + 64 / 16384);
        finishTimers();
        assert.equal(read("scrub_enable"), 0);
        assert.equal(read("playposition"), read("scrub_position"));
        assert.equal(read("play"), 1);
        assert.equal(read("sync_enabled"), 1);
        assert.equal(writes.filter(([,k]) => k === "playposition").length, 1);
        assert.ok(writes.every(([g,k]) => g === deck && ["playposition","scrub_enable","scrub_position"].includes(k)));
    }
});

test("NS6II strip handles paused cue and play, cancellation, handoff and shutdown", () => {
    const {send, tap, get, set, finishTimers, context} = rig();
    const deck = "[Channel1]";
    const read = key => get(deck, key);
    send("B0 2B", 64);
    send("B0 4B", 0);
    assert.equal(read("playposition"), 0.5);
    assert.equal(read("scrub_enable"), 0);
    assert.equal(read("play"), 0);
    send("90 01");
    assert.equal(read("cue_default"), 1);
    send("80 01", 64);
    assert.equal(read("cue_default"), 0);
    tap("90 00");
    assert.equal(read("play"), 1);
    send("90 20");
    send("B0 2B", 32);
    send("B0 4B", 0);
    send("80 20", 64);
    finishTimers();
    assert.equal(read("playposition"), 0.25);
    send("B0 4B", 30);
    set(deck, "scrub_enable", 0); // New track loaded.
    set(deck, "playposition", 0);
    finishTimers();
    assert.equal(read("playposition"), 0);
    send("B0 4B", 40);
    set(deck, "scrub_position", 0.8); // Another gesture now owns the deck.
    finishTimers();
    assert.equal(read("playposition"), 0);
    assert.equal(read("scrub_enable"), 1);
    set(deck, "scrub_enable", 0);
    send("B0 4B", 50);
    tap("90 00");
    send("B0 4B", 0);
    finishTimers();
    assert.equal(read("play"), 0);
    assert.equal(read("scrub_enable"), 0);
    assert.equal(read("playposition"), 0.25);
    tap("90 00");
    send("B0 4B", 60);
    context.NS6II.shutdown();
    finishTimers();
    assert.equal(read("scrub_enable"), 0);
    assert.equal(read("playposition"), 0.25);
});

test("NS6II shift, stutter and grid movement", () => {
    const {send, tap, get, set} = rig();
    const read = key => get("[Channel1]", key);
    tap("90 00");
    assert.equal(read("play"),1);
    send("90 20");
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
    assert.equal(read("stem_mode"), 0);
    tap("94 04");
    assert.equal(read("slip_enabled"), 1);
    tap("90 10");
    assert.equal(read("reverseroll"), 1);
    tap("90 10");
    assert.equal(read("reverseroll"), 0);
});

test("NS6II VIEW closes a touch-opened browser even after a lost Shift release", () => {
    const {send, tap, get, update, light} = rig();
    update("[Master]", "maximize_library", 1);
    assert.equal(light(0x9F, 0x0E), 127);
    send("90 20");
    tap("9F 0E");
    assert.equal(get("[Master]", "maximize_library"), 0);
    assert.equal(light(0x9F, 0x0E), 0);
    assert.equal(get("[Library]", "sort_column_toggle"), 0);
    send("9F 0E");
    send("9F 0E", 0);
    assert.equal(get("[Master]", "maximize_library"), 1);
    assert.equal(light(0x9F, 0x0E), 127);
});

test("NS6II plain SYNC toggles sticky sync without firing a second beat match", () => {
    const {send, tap, get, update, light, writes} = rig({tablet: true});
    for (let i = 0; i < 4; i++) {
        const deck = "[Channel" + (i + 1) + "]";
        const midi = "9" + i + " ";
        const lamp = value => {
            for (const note of [2, 3]) assert.equal(light(0x90 + i, note), value);
        };
        send(midi + "08");
        update(deck, "play", 1);
        send(midi + "02");
        assert.equal(get(deck, "sync_enabled"), 1);
        lamp(127);
        send("8" + i + " 02", 64);
        update(deck, "play", 0);
        update(deck, "jog", 0.02);
        update(deck, "jog", 0);
        lamp(127);
        const beforeOff = writes.length;
        send(midi + "02");
        assert.equal(get(deck, "sync_enabled"), 0);
        lamp(0);
        send(midi + "02", 0);
        assert.equal(get(deck, "sync_enabled"), 0);
        assert.ok(!writes.slice(beforeOff).some(([, key, v]) => key === "beatsync" && v));
        lamp(0);
        // A touchscreen change before the next MIDI press must be respected.
        update(deck, "sync_enabled", 1);
        tap(midi + "02");
        lamp(0);
        tap(midi + "03");
        assert.equal(get(deck, "sync_enabled"), 0);
        tap(midi + "02");
        lamp(127);
        tap(midi + "03");
        lamp(0);
    }
});

test("NS6II SYNC and AUTO follow engine feedback and the selected layer on all decks", () => {
    const {send, tap, get, update, light} = rig();
    for (let i = 0; i < 4; i++) {
        const deck = "[Channel" + (i + 1) + "]";
        const pad = "9" + (4 + i) + " ";
        const status = 0x94 + i;
        send("9" + i + " 08");
        tap("9" + i + " 02");
        assert.equal(get(deck, "beatsync"), 1);
        for (const note of [2, 3]) assert.equal(light(0x90 + i, note), 127);
        tap("9" + i + " 03");
        assert.equal(light(0x90 + i, 2), 0);
        update(deck, "sync_enabled", 1);
        assert.equal(light(0x90 + i, 2), 127);
        update(deck, "sync_enabled", 0);
        assert.equal(light(0x90 + i, 2), 0);

        tap(pad + "10");
        update(deck, "beatloop_4_enabled", 1);
        assert.equal(light(status, 0x1A), 12);
        assert.equal(light(status, 0x22), 12);
        update(deck, "beatloop_4_enabled", 0);
        update(deck, "beatloop_8_enabled", 1);
        assert.equal(light(status, 0x1A), 16);
        assert.equal(light(status, 0x1B), 12);
        tap(pad + "29");
        assert.equal(light(status, 0x1B), 16);
        assert.equal(light(status, 0x1A), 12);
        send(pad + "1A");
        assert.equal(get(deck, "beatloop_8_toggle"), 1);
        tap(pad + "28");
        send("8" + (4 + i) + " 1A");
        assert.equal(get(deck, "beatloop_8_toggle"), 0);
        assert.equal(light(status, 0x1B), 12);
        tap(pad + "00");
        update(deck, "beatloop_8_enabled", 0);
        assert.equal(light(status, 0x1B), 0, "hidden bank does not paint over cues");
    }
});

test("NS6II both LOOP banks and AUTO trigger 4/8 and Shift 16/32 with live pad lamps", () => {
    const {send, tap, get, update, light, writes} = rig();
    for (let i = 0; i < 4; i++) {
        const deck = "[Channel" + (i + 1) + "]";
        const pad = "9" + (4 + i) + " ";
        const side = i % 2;
        for (const mode of ["0E", "0E", "10"]) {
            tap(pad + mode);
            for (const [address, size] of [["1A",4],["1B",8],["22",16],["23",32]]) {
                const key = "beatloop_" + size;
                const note = size === 4 || size === 16 ? 0x1A : 0x1B;
                if (size >= 16) send("9" + side + " 20");
                writes.length = 0;
                send(pad + address);
                assert.deepEqual(writes, [[deck, key + "_toggle", 1]]);
                if (size >= 16) send("8" + side + " 20", 64);
                send("8" + (4 + i) + " " + address, 64);
                assert.equal(get(deck, key + "_toggle"), 0);
                update(deck, key + "_enabled", 1);
                assert.equal(light(0x94 + i, note), 12);
                assert.equal(light(0x94 + i, note + 8), 12);
                update(deck, key + "_enabled", 0);
                assert.equal(light(0x94 + i, note), mode === "10" ? 16 : 0);
            }
            // Also honor Shift on firmware that sends the unshifted note.
            send("9" + side + " 20");
            send(pad + "1A");
            assert.equal(get(deck, "beatloop_16_toggle"), 1);
            send("8" + side + " 20", 0);
            send("8" + (4 + i) + " 1A", 64);
            assert.equal(get(deck, "beatloop_16_toggle"), 0);
        }
        send(pad + "23");
        assert.equal(get(deck, "beatloop_32_toggle"), 1);
        tap(pad + "00");
        assert.equal(get(deck, "beatloop_32_toggle"), 0);
    }
});

test("NS6II LOOP keeps in/out and moves reloop/retrigger to Shift+5/6", () => {
    const {send, tap, set, get} = rig();
    const deck = "[Channel1]";
    tap("94 0E");
    send("94 21");
    assert.equal(get(deck, "saved_loop_activate"), 0, "empty boundaries are ignored");
    set(deck, "loop_start_position", 1.2);
    set(deck, "loop_end_position", 4.2);
    for (const [note, key] of [["18","loop_in"], ["19","loop_out"], ["20","reloop_toggle"], ["21","saved_loop_activate"]]) {
        send("94 " + note);
        assert.equal(get(deck, key), 1);
        send("84 " + note, 64);
        assert.equal(get(deck, key), 0);
    }
    assert.equal(get(deck, "saved_loop_start"), 1.2);
    assert.equal(get(deck, "saved_loop_end"), 4.2);
});

test("NS6II PC handoff replays the active deck lamps and VIEW without changing controls", () => {
    const {tap, send, set, light, messages, writes} = rig();
    send("92 08");
    tap("96 10");
    set("[Channel3]", "sync_enabled", 1);
    set("[Channel3]", "beatloop_4_enabled", 1);
    set("[Channel3]", "stem_count", 4);
    tap("92 1F");
    tap("9F 0E");
    messages.length = 0;
    writes.length = 0;
    tap("9F 3C");
    assert.deepEqual(writes, []);
    assert.equal(light(0x92, 0x02), 127);
    assert.equal(light(0x96, 0x1A), 12);
    assert.equal(light(0x92, 0x1F), 127);
    assert.equal(light(0x98, 0x00), 127);
    assert.equal(light(0x9F, 0x0E), 127);
    assert.equal(light(0x90, 0x02), undefined);
});

test("NS6II LOOP highlights only a matching saved loop on both banks", () => {
    const {tap, set, update, light} = rig();
    const deck = "[Channel1]";
    for (const slot of [9, 13]) {
        const prefix = "hotcue_" + slot;
        tap("94 0E");
        set(deck, prefix + "_enabled", 1);
        set(deck, prefix + "_position", 0);
        update(deck, prefix + "_endposition", -1);
        assert.equal(light(0x94, 0x14), 0);
        update(deck, prefix + "_endposition", 2);
        assert.equal(light(0x94, 0x14), 3);
        set(deck, "loop_end_position", 2);
        update(deck, "loop_enabled", 1);
        assert.equal(light(0x94, 0x14), 12);
        assert.equal(light(0x94, 0x1C), 12);
        update(deck, "loop_end_position", 4);
        assert.equal(light(0x94, 0x14), 3);
        update(deck, "loop_enabled", 0);
        assert.equal(light(0x94, 0x1A), 0);
    }
});

test("NS6II SLIP stem layer routes both FX rows, preserves FX and follows 1/3 and 2/4", () => {
    const {send, tap, update, get, context, light, finishTimers} = rig();
    for (const side of [0, 1]) {
        const deck = "[Channel" + (1 + side) + "]";
        const alt = "[Channel" + (3 + side) + "]";
        const stem = n => "[Channel" + (1 + side) + "_Stem" + n + "]";
        const unit = "[EffectRack1_EffectUnit" + (side + 1);
        const fx = "9" + (8 + side) + " ";
        const key = "9" + side + " ";
        const row = 0x98 + side;
        send("9F 59");
        send(fx + "20");
        tap(key + "1F");
        assert.equal(get(unit + "_Effect1]", "enabled"), 0, "releases Touch FX");
        assert.equal(get(deck, "stem_mode"), 1);
        assert.equal(get(deck, "prepare_stems"), 1);
        assert.equal(light(0x90 + side, 0x1F), 127);
        tap(fx + "00");
        assert.equal(get(stem(2), "mute"), 0, "no mutes before stems arrive");
        assert.equal(light(row, 0), 0);
        update(deck, "stem_count", 5);
        assert.equal(light(row, 4), 127);
        for (const [note, parts] of [[0, [1, 2, 5]], [1, [3]], [2, [4]]]) {
            assert.equal(light(row, note), 127);
            tap(fx + "0" + note);
            for (const part of parts) assert.equal(get(stem(part), "mute"), 1);
            assert.equal(light(row, note), 0);
            assert.equal(light(row, 4), 0);
        }
        assert.equal(get(stem(5), "mute"), 1);
        assert.equal(get(unit + "]", "bpm_tap"), 0);
        assert.equal(get(unit + "_Effect1]", "enabled"), 0);
        update(stem(4), "mute", 0);
        assert.equal(light(row, 2), 127);
        update(unit + "_Effect2]", "enabled", 1);
        assert.equal(light(row, 1), 0, "FX callbacks cannot overwrite stem lamps");
        send("9" + (side + 2) + " 08");
        assert.equal(get(deck, "stem_mode"), 0);
        assert.equal(get(alt, "stem_mode"), 1);
        assert.equal(get(alt, "prepare_stems"), 0);
        assert.equal(light(row, 0), 0);
        update(alt, "stem_count", 4);
        tap(fx + "00");
        assert.equal(get("[Channel" + (3 + side) + "_Stem1]", "mute"), 1);
        assert.equal(get("[Channel" + (3 + side) + "_Stem2]", "mute"), 1);
        assert.equal(get("[Channel" + (3 + side) + "_Stem5]", "mute"), 0);
        update("[Controller]", side ? "deck4" : "deck3", 0);
        assert.equal(get(deck, "stem_mode"), 1);
        assert.equal(get(alt, "stem_mode"), 0);
        tap(fx + "04");
        assert.equal(get(stem(1), "mute"), 0);
        assert.equal(get(stem(5), "mute"), 0);
        assert.equal(light(row, 4), 127);
        assert.equal(get("[Channel" + (3 + side) + "_Stem2]", "mute"), 1);
        tap(key + "1F");
        assert.equal(get(deck, "stem_mode"), 0);
        assert.equal(light(row, 1), 127);
        tap(fx + "04");
        assert.equal(get(unit + "]", "bpm_tap"), 1);
        tap(key + "1F");
    }
    send("90 20");
    tap("98 0B");
    tap("98 04");
    assert.equal(get("[EffectRack1_EffectUnit1_Effect1]", "next_effect"), 1);
    assert.equal(get("[EffectRack1_EffectUnit1]", "focused_effect"), 1);
    send("94 04");
    finishTimers();
    send("84 04", 64);
    assert.equal(get("[Channel1]", "quantize"), 1);
    assert.equal(get("[Channel1]", "slip_enabled"), 0);
    tap("94 04");
    assert.equal(get("[Channel1]", "slip_enabled"), 1);
    assert.equal(get("[Channel1]", "stem_mode"), 1);
    context.NS6II.shutdown();
    assert.equal(get("[Channel1]", "stem_mode"), 0);
    assert.equal(get("[Channel2]", "stem_mode"), 0);
});

test("NS6II tablet per-deck waveform, Quantize, Slip and grid adjustment are independent", () => {
    const {send, tap, get, update, light, finishTimers} = rig({tablet: true});
    for (let i = 0; i < 4; i++) {
        const deck = "[Channel" + (i + 1) + "]";
        const key = "9" + i + " ";
        send(key + "08");
        update(deck, "stem_ready", 1);
        update(deck, "stem_mode", 1);
        tap(key + "1F");
        assert.equal(get(deck, "stem_original"), 1);
        assert.equal(get(deck, "slip_enabled"), 0);
        assert.equal(light(0x90 + i, 0x1f), 127);
        send(key + "1F");
        send("B" + i + " 06", 4);
        send("8" + i + " 1F", 64);
        assert.ok(get(deck, "beats_translate_by") > 0);
        assert.equal(get(deck, "stem_original"), 1);
        tap("9" + (4 + i) + " 04");
        assert.equal(get(deck, "quantize"), 1);
        send("9" + (4 + i) + " 04");
        finishTimers();
        send("8" + (4 + i) + " 04", 64);
        assert.equal(get(deck, "quantize"), 1);
        assert.equal(get(deck, "slip_enabled"), 1);
        tap(key + "1F");
        assert.equal(get(deck, "stem_original"), 0);
        assert.equal(get(deck, "prepare_stems"), 0);
        update(deck, "stem_ready", 0);
        tap(key + "1F");
        assert.equal(get(deck, "prepare_stems"), 1);
        update(deck, "stem_busy", 1);
        tap(key + "1F");
        assert.equal(get(deck, "stem_original"), 1);
        assert.equal(get("[Channel" + ((i + 1) % 4 + 1) + "]", "stem_original"), i === 3 ? 1 : 0);
    }
});

test("NS6II tablet capacitive FX and direct stem buttons work at the same time", () => {
    const {send, tap, get, update, light} = rig({tablet: true});
    send("9F 59", 64);
    for (let i = 0; i < 4; i++) {
        const deck = "[Channel" + (i + 1) + "]";
        const side = i % 2;
        const row = "9" + (8 + side) + " ";
        send("9" + i + " 08");
        update(deck, "stem_count", 5);
        update(deck, "stem_ready", 1);
        for (let n = 0; n < 3; n++) {
            const slot = "[EffectRack1_EffectUnit" + (side + 1) + "_Effect" + (n + 1) + "]";
            const stem = "[Channel" + (i + 1) + "_Stem" + [2, 3, 4][n] + "]";
            send(row + "2" + n);
            assert.equal(get(slot, "enabled"), 1);
            tap(row + "0" + n);
            assert.equal(get(stem, "mute"), 1);
            assert.equal(get(slot, "enabled"), 1);
            update(slot, "enabled", 1);
            assert.equal(light(0x98 + side, n), 0);
            send("8" + (8 + side) + " 2" + n, 64);
            assert.equal(get(slot, "enabled"), 0);
            assert.equal(get(stem, "mute"), 1);
            tap(row + "04");
            assert.equal(get(stem, "mute"), 0);
            assert.equal(light(0x98 + side, n), 127);
        }
    }
});

test("NS6II tablet stem lamps follow playhead readiness and unready buttons retry without muting", () => {
    const {tap, set, get, update, light, writes} = rig({tablet: true});
    for (const side of [0, 1]) {
        const deck = "[Channel" + (side + 1) + "]";
        const alt = "[Channel" + (side + 3) + "]";
        const fx = "9" + (8 + side) + " 0";
        const row = 0x98 + side;
        const notes = [0, 1, 2, 4];
        const lights = () => notes.map(note => light(row, note));
        set(deck, "stem_count", 4); // allocated but empty
        tap(fx + 2);
        assert.equal(get(deck, "prepare_stems"), 1);
        assert.deepEqual(lights(), [0, 0, 0, 0]);
        set(deck, "prepare_stems", 0);
        set(deck, "stem_busy", 1);
        writes.length = 0;
        for (const note of notes) tap(fx + note);
        assert.deepEqual(writes, [], "no duplicate jobs or pending mute while busy");
        set(deck, "stem_busy", 0);
        for (const note of notes) {
            writes.length = 0;
            tap(fx + note);
            assert.deepEqual(writes, [[deck, "prepare_stems", 1]], "retry failed preparation");
        }
        set(deck, "stem_busy", 1); // other chunks can still be in progress
        update(deck, "stem_ready", 1);
        assert.deepEqual(lights(), [127, 127, 127, 127]);
        tap(fx + 0);
        assert.deepEqual(lights(), [0, 127, 127, 0]);
        update(deck, "stem_ready", 0); // seek ahead
        assert.deepEqual(lights(), [0, 0, 0, 0]);
        tap(fx + 0);
        update(deck, "stem_ready", 1);
        assert.deepEqual(lights(), [0, 127, 127, 0], "seek keeps the previous mix");
        update(deck, "stem_count", 0);
        assert.deepEqual(lights(), [0, 0, 0, 0]);
        update(deck, "stem_ready", 0);
        for (const n of [1, 2]) update("[Channel" + (side + 1) + "_Stem" + n + "]", "mute", 0);
        update(deck, "stem_count", 4);
        assert.deepEqual(lights(), [0, 0, 0, 0]);
        update(deck, "stem_ready", 1);
        assert.deepEqual(lights(), [127, 127, 127, 127]);
        update("[Controller]", side ? "deck4" : "deck3", 1);
        update(alt, "stem_count", 5);
        assert.deepEqual(lights(), [0, 0, 0, 0]);
        update(alt, "stem_ready", 1);
        update(deck, "stem_ready", 0);
        assert.deepEqual(lights(), [127, 127, 127, 127], "inactive deck does not repaint lamps");
    }
});

test("NS6II FX1 restores bass, drums and hats after any was muted independently", () => {
    const {tap, set, get, update, light} = rig({tablet: true});
    set("[Channel1]", "stem_count", 5);
    set("[Channel1]", "stem_ready", 1);
    assert.equal(get("[Channel1]", "prepare_stems"), 0);
    for (const part of [1, 2, 5]) {
        const stem = "[Channel1_Stem" + part + "]";
        const fx = "[QuickEffectRack1_" + stem + "]";
        set(fx, "enabled", 1);
        update(stem, "mute", 1);
        assert.equal(light(0x98, 0), 0);
        assert.equal(light(0x98, 4), 0);
        tap("98 00");
        assert.equal(get("[Channel1_Stem1]", "mute"), 0);
        assert.equal(get("[Channel1_Stem2]", "mute"), 0);
        assert.equal(get("[Channel1_Stem5]", "mute"), 0);
        assert.equal(get(fx, "enabled"), 0);
        assert.equal(light(0x98, 0), 127);
        assert.equal(light(0x98, 4), 127);
    }
});

for (const tablet of [false, true]) {
    test("NS6II " + (tablet ? "tablet" : "desktop") + " grouped FX and TAP reset across four layers", () => {
        const {tap, send, set, get, update, light, writes} = rig({tablet});
        for (let i = 0; i < 4; i++) {
            const side = i % 2;
            const key = "9" + i + " ";
            const prefix = "[Channel" + (i + 1);
            const stem = n => prefix + "_Stem" + n + "]";
            const fx = n => "[QuickEffectRack1_" + stem(n) + "]";
            const row = "9" + (8 + side) + " ";
            const lights = () => [0, 1, 2, 4].map(note => light(0x98 + side, note));
            const parts = i < 2 ? [1, 2, 3, 4] : [1, 2, 3, 4, 5];
            const muted = () => parts.filter(n => get(stem(n), "mute"));
            set(prefix + "]", "stem_count", parts.length);
            if (tablet) set(prefix + "]", "stem_ready", 1);
            send(key + "08");
            if (!tablet && i < 2) tap(key + "1F");
            for (const [note, group] of [["00", parts.filter(n => n !== 3 && n !== 4)],
                ["01", [3]], ["02", [4]]]) {
                tap(row + note);
                assert.deepEqual(muted(), group);
                assert.equal(lights()[3], 0);
                tap(row + note);
                assert.deepEqual(muted(), []);
                assert.deepEqual(lights(), [127, 127, 127, 127]);
            }
            for (const n of parts) {
                set(fx(n), "enabled", 1);
                update(stem(n), "volume", n === 1 ? 0 : n * 0.35);
                update(stem(n), "mute", n === 4 ? 1 : 0);
            }
            assert.deepEqual(lights(), [0, 127, 0, 0]);
            send("9" + side + " 20");
            writes.length = 0;
            for (const note of ["0B", "0C", "0D", "04"]) tap(row + note);
            assert.equal(writes.filter(([, key]) => key === "next_effect").length, 3);
            assert.ok(writes.some(([, key]) => key === "focused_effect"));
            assert.ok(!writes.some(([group]) => group.includes("_Stem")));
            send("8" + side + " 20", 64);
            // Reset is idempotent even when all four buttons are already lit.
            writes.length = 0;
            tap(row + "04");
            tap(row + "04");
            assert.deepEqual(lights(), [127, 127, 127, 127]);
            for (const n of parts) {
                assert.equal(get(stem(n), "volume"), 1);
                assert.equal(get(stem(n), "mute"), 0);
                assert.equal(get(fx(n), "enabled"), 0);
            }
            const allowed = new Set(parts.flatMap(n => [stem(n), fx(n)]));
            assert.ok(writes.every(([group]) => allowed.has(group)), "reset only the active deck's parts");
        }
    });
}

test("NS6II tablet restores a silent stem and preserves custom mix levels", () => {
    const {tap, set, get, update, light} = rig({tablet: true});
    set("[Channel2]", "stem_count", 5);
    set("[Channel2]", "stem_ready", 1);
    const bass = "[Channel2_Stem2]";
    const fx = "[QuickEffectRack1_" + bass + "]";
    update(bass, "volume", 0);
    assert.equal(light(0x99, 0), 0);
    tap("99 00");
    assert.equal(get(bass, "volume"), 1);
    assert.equal(get(bass, "mute"), 0);
    assert.equal(light(0x99, 0), 127);
    update(bass, "volume", 0.35);
    set(fx, "enabled", 1);
    tap("99 00");
    assert.equal(get(fx, "enabled"), 0);
    assert.equal(get(bass, "mute"), 1);
    tap("99 00");
    assert.equal(get(bass, "volume"), 0.35);
    assert.equal(get(bass, "mute"), 0);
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
