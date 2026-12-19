// MIDI and optional jog HID share only the public controller registry.
const {test} = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const vm = require("node:vm");
const read = file => fs.readFileSync(path.join(__dirname, "../../../res/controllers", file), "utf8");
const {controls} = JSON.parse(read("devices/Pioneer DDJ-FLX10.opendj-device"));
const {rows} = JSON.parse(read("Pioneer-DDJ-FLX10.opendj-mapping"));
const screens = "[DDJFLX10Screens]";
const deck = "[Channel1]";

function rig() {
    const values = new Map(), handlers = new Map(), reports = [], bytes = [], sysex = [], timers = new Map();
    let now = 1000, polls = 0;
    const set = (g, k, v) => {
        if (values.get(g+k) === v) return;
        values.set(g+k, v);
        handlers.get(g+k)?.(v, g, k);
    };
    const get = (g, k) => values.get(g+k) ?? 0;
    const timer = (ms, f) => { timers.set(ms, f); return ms; };
    const engine = {getValue:get, setValue:set, makeConnection: (g,k,f) => handlers.set(g+k, f),
        beginFastTimer:timer, beginTimer:timer, stopTimer:id => timers.delete(id),
        getWaveform: () => { polls++; return new Uint8Array(0); }, getCoverArt: () => new Uint8Array(0)};
    const midi = {sendShortMsg:(...args)=>bytes.push(args),sendSysexMsg:m=>sysex.push(Array.from(m))};
    const controller = {send:(r, length, id, fifo) => {
        assert.equal(r.length, 128);
        assert.equal(id, 0);
        assert.equal(fifo, true);
        reports.push(r);
    }};
    const ctx = {engine,midi,controller,Date:{now:()=>now}};
    vm.runInNewContext(read("Pioneer-DDJ-FLX10-screens.js"),ctx);
    vm.runInNewContext(read("Pioneer-DDJ-FLX10-script.js"),ctx);
    const S = ctx.PioneerDDJFLX10Screens, M = ctx.PioneerDDJFLX10;
    const start = () => {
        set(screens, "page", 1);
        engine.makeConnection(screens, "running", M.screensRunning);
        S.init();
    };
    const press = (ch, note) => {
        const key = "9" + ch + " " + note.toString(16).toUpperCase().padStart(2,"0");
        const found = rows.filter(r => (r.midi || controls[r.control].midi) === key);
        assert.equal(found.length, 1, key);
        const row = found[0];
        for(const v of [127, 0]) M[row.js.split(".")[1]](ch,note,v,0x90+ch,row.group);
    };
    return {S,M,start,set,get,press,reports,bytes,sysex,timers,engine,polls:()=>polls,
        tick:(ms=5)=>{ now += ms; S.tick(); }};
}

test("P13 and P14 use every pad mode's shifted PAGE notes on all four decks", () => {
    const {press,bytes,set,M} = rig();
    M.screensRunning(0);
    set(deck,"track_loaded",1);
    set(deck,"duration",120);
    set(deck,"playposition",0.25);
    for (let d=0; d<4; d++) {
        for (const n of [1,2,3,4,5,6,7,8,9,0x7a,0x7b,0x7c,0x7d,0x7e,0x7f,0]) {
            press(d,n);
            const modes = bytes.filter(([s,k])=>s===0x9f && k===0x14+d);
            assert.equal(modes.at(-1)[2], n % 2 ? 127 : 0);
            if (d===0) {
                M.jogDisplayUpdate();
                assert.equal(bytes.findLast(([s,k])=>s===0xbf && k===0x42)[2], n % 2 ? 1 : 0);
            }
        }
    }
});

test("HID session starts over MIDI, changes a global page and restores MIDI time on disconnect", () => {
    const {M,S,start,press,tick,sysex,timers,reports,get,bytes} = rig();
    start();
    assert.equal(sysex.length,8);
    assert.deepEqual(sysex[1], [0xf0,0,0x40,5,0,0,4,1,0,3,1,0xf7]);
    assert.ok(timers.has(340));
    for (const [ch,n,page] of [[0,9,2],[3,0,3],[1,6,2],[0,1,1],[2,8,5]]) {
        press(ch,n);
        tick();
        assert.equal(get(screens,"page"),page);
        assert.deepEqual(Array.from(reports.at(-1).slice(0,6)),[0,0x3d,page,0,5,0]);
    }
    S.shutdown();
    assert.equal(get(screens,"running"),0);
    assert.equal(get(screens,"gate"),0);
    assert.equal(timers.size,0);
    press(2,9);
    M.jogDisplayUpdate();
    assert.ok(bytes.some(([s,n,v])=>s===0x9f && n===0x16 && v===127));
});

test("a missing MIDI handshake suppresses stale HID output from an earlier session", () => {
    const {S,set,tick,reports} = rig();
    set(screens,"gate",3);
    S.init();
    set(deck,"track_loaded",1);
    set(deck,"duration",120);
    tick();
    assert.equal(reports.length,0);
});

test("state updates continue during analysis without copying the full waveform 200 times a second", () => {
    const {start,engine,reports,polls,tick,set} = rig();
    start();
    set(deck,"duration",10);
    set(deck,"track_loaded",1);
    for (let i=0; i<100; i++) tick();
    assert.equal(reports.filter(r=>r[1]===0x27).length,100);
    assert.ok(polls()>=1 && polls()<=6);
    engine.getWaveform=()=>new Uint8Array(4*1500);
    tick(250);
    for (let i=0; i<18; i++) tick();
    assert.ok(reports.some(r=>r[1]===0x35 && r[2]===220 && r[3]===5));
    const count=reports.filter(r=>r[1]===0x36).length;
    tick(1500);
    assert.equal(reports.filter(r=>r[1]===0x36).length, count+1);
});

test("short files retry analysis and overdue partial data gives way to the final waveform", () => {
    const {start,engine,reports,tick,set} = rig();
    start();
    set(deck,"duration",0.5);
    set(deck,"track_loaded",1);
    tick();
    assert.ok(!reports.some(r=>r[1]===0x35));
    engine.getWaveform=()=>new Uint8Array(4*75);
    tick(200);
    assert.ok(reports.some(r=>r[1]===0x35 && r[2]===75));
    set(deck,"duration",120);
    tick(31000);
    for(let i=0;i<8;i++) tick();
    engine.getWaveform=()=>new Uint8Array(4*18000);
    tick(2000);
    assert.ok(reports.some(r=>r[1]===0x35 && r[2]===80 && r[3]===70));
});

test("a late cover is framed once and replacing a track of the same duration restarts its upload", () => {
    const {start,engine,reports,tick,set} = rig();
    start();
    engine.getWaveform = () => new Uint8Array(4 * 75);
    set(deck,"duration",0.5);
    set(deck,"track_loaded",1);
    tick();
    tick();
    const image = Uint8Array.from({length:242}, (_,i)=>i);
    engine.getCoverArt = () => image;
    tick(1050);
    tick(1050);
    const cover = reports.filter(r=>r[1]===0x33);
    assert.deepEqual(cover.map(r=>[r[0],r[2],r[4]]),[[16,1,3],[16,2,3],[16,3,3]]);
    assert.equal(cover[0][6] + 256*cover[0][7],image.length);
    assert.deepEqual([...cover[0].slice(9),...cover[1].slice(6),cover[2][6]],[...image]);
    assert.equal(reports.filter(r=>r[1]===0x30).length,1);
    set(deck,"stem_revision",2);
    tick();
    assert.equal(reports.filter(r=>r[1]===0x30).length,2);
});
