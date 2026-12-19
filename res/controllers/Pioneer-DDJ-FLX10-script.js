// Pioneer-DDJ-FLX10-script.js
// ****************************************************************************
// * openDJ mapping script for the Pioneer DDJ-FLX10.
// * Built on openDJ's DDJ-FLX6 script (itself from its DDJ-FLX4 script and
// * Mixxx's DDJ-400 and DDJ-FLX4 mappings: Warker, nschloe, dj3730, jusko,
// * Robert904), written from AlphaTheta's "DDJ-FLX10 MIDI message list".
// ****************************************************************************
//
//  The FLX10 sends each deck on its own MIDI channel: decks 1 to 4 on
//  channels 1 to 4, their pads on channels 8/9, 10/11, 12/13 and 14/15
//  (the second of each pair with SHIFT held), as the FLX6 does. The DECK
//  buttons pick which deck each side plays; the mixer always has all four
//  channels.
//
//  As on the FLX4 (see its script), the pad mode buttons open the deck's
//  pad tabs and the pads play whatever page is in the tab.
//
//  BEAT FX drives openDJ's one Beat FX unit: BEAT FX SELECT picks the
//  nearest openDJ effect, CH SELECT sends it to one deck or, on MASTER, the
//  main mix, LEVEL/DEPTH is its depth, ON/OFF turns it on and off (SHIFT:
//  release) and BEAT < > halve and double its length (SHIFT: AUTO and TAP
//  tempo). The SOUND COLOR FX buttons pick what the COLOR knobs play.
//
//  ACTIVE PART mutes and unmutes a deck's drums, vocals or instruments
//  stems.
//
//  ACTIVE PART buttons are lit while their stems play and dim when muted.
//
//  The pads light in colours: hot cues in their colours, loops orange,
//  rolls purple, stems in theirs.
//
//  The jog screens show BPM, time, key and tempo from MIDI. With the
//  "Pioneer DDJ-FLX10 jog screens" HID mapping running too, they show the
//  track's waveform instead, and that mapping draws everything on them.
//
//  The jog displays show the playhead going round, the cue point, BPM,
//  time, the tempo, the key and its shift, and light MASTER, SYNC and
//  MASTER TEMPO.
//  They take no waveform over MIDI.
//
//  The jogs count 5760 ticks a turn (jogTicksPerTurn), not the FLX4's 720.
//
//  See docs/flx10-ipad.md for the tested functions and remaining gaps.
//  CALL uses the player's memory cues and saved loops. SHIFT + channel
//  CUE switches the three EQ knobs to independent part volume controls.

var PioneerDDJFLX10 = {};

// The four decks: "[ChannelN]" from 0 to 3.
PioneerDDJFLX10.decks = ["[Channel1]", "[Channel2]", "[Channel3]", "[Channel4]"];

// A deck's index (0 to 3) from its group.
PioneerDDJFLX10.deckIndex = function(group) {
    return parseInt(group.match(script.channelRegEx)[1]) - 1;
};

// The status of a deck's notes and its pads (without SHIFT; +1 with it).
PioneerDDJFLX10.deckStatus = function(group) {
    return 0x90 + PioneerDDJFLX10.deckIndex(group);
};
PioneerDDJFLX10.padStatus = function(group) {
    return 0x97 + 2 * PioneerDDJFLX10.deckIndex(group);
};

// The deck playing on each side (left decks 1 and 3, right 2 and 4), as
// the DECK buttons last set it.
PioneerDDJFLX10.sideDeck = [0, 1];

PioneerDDJFLX10.noteSide = function(deck) {
    PioneerDDJFLX10.sideDeck[deck % 2] = deck;
};

// The pad mode buttons' lights, the same notes on every deck.
PioneerDDJFLX10.padModeLights = {
    hotcueMode: 0x1B,
    keyboardMode: 0x69,
    padFX1Mode: 0x1E,
    padFX2Mode: 0x6B,
    beatJumpMode: 0x20,
    beatLoopMode: 0x6D,
    samplerMode: 0x22,
    keyShiftMode: 0x6F,
};

// Store timer IDs
PioneerDDJFLX10.timers = {};

// openDJ: the pads light in colours. A pad takes a colour number on a hue
// wheel (1 blue, 21 green, 29 yellow, 41 red, 61 purple, 127 near white;
// 0 dims it), as first charted for the FLX10 by Veezuhz.
PioneerDDJFLX10.color = {
    off: 0, blue: 1, azure: 9, cyan: 17, green: 21, yellow: 29, orange: 37,
    red: 41, pink: 53, purple: 61, white: 127,
};

// Each hot cue bank uses the same eight pad colours.
PioneerDDJFLX10.hotcueColors = [9, 21, 29, 37, 41, 53, 61, 17];

// The stems pads (see stemPads) in the colours the deck shows them in.
PioneerDDJFLX10.stemPadColors = [21, 37, 41, 127, 1, 9, 127, 127];

// Jog wheel constants
// openDJ: whether touching the top scratches follows each deck's VINYL
// switch ([ChannelN] vinyl_mode, on by default) instead of this constant.
PioneerDDJFLX10.vinylMode = function(deckNum) {
    return engine.getValue("[Channel" + deckNum + "]", "vinyl_mode") > 0;
};
PioneerDDJFLX10.alpha = 1.0/8;
PioneerDDJFLX10.beta = PioneerDDJFLX10.alpha/32;

// openDJ: the FLX10's big jogs send far more ticks a turn than the FLX4's
// and FLX6's 720 this script was built from, so a small move scratched,
// bent and searched many times too far. 5760 a turn (8 x 720), the figure
// a community Mixxx mapping for the FLX10 scratches well with on the
// hardware; everything below is scaled from it so a turn feels as it does
// on the FLX4.
PioneerDDJFLX10.jogTicksPerTurn = 5760;
// What one FLX10 tick is worth in the FLX4's 720-a-turn ticks.
PioneerDDJFLX10.jogScale = 720 / PioneerDDJFLX10.jogTicksPerTurn;

// Multiplier for fast seek through track using 4 BEAT JUMP + platter
// openDJ: half of Mixxx's 150, which searched too fast; per FLX4 tick.
PioneerDDJFLX10.fastSeekScale = 75;

PioneerDDJFLX10.tempoRanges = [0.06, 0.10, 0.16, 1.00];

PioneerDDJFLX10.shiftButtonDown = [false, false, false, false];

// Jog wheel loop adjust
PioneerDDJFLX10.loopAdjustIn = [false, false, false, false];
PioneerDDJFLX10.loopAdjustOut = [false, false, false, false];
// The deck stores loop points in seconds. One platter revolution
// corresponds to 1.8 s at 33 1/3 rpm.
PioneerDDJFLX10.loopTickSeconds = 1.8 / PioneerDDJFLX10.jogTicksPerTurn;

// The manual gives paired 1, 2, 4 and 8 beat jumps. Each side's two
// layers remember their own page. The DDJ-1000 shares this script and
// keeps its original jump sizes.
PioneerDDJFLX10.jumpPage = {};

// Stems (KEYBOARD) pads mode status for each deck, without or with SHIFT pressed
PioneerDDJFLX10.stemsPadsModesStatus = {
    "[Channel1]": [0x97, 0x98],
    "[Channel2]": [0x99, 0x9a],
    "[Channel3]": [0x9b, 0x9c],
    "[Channel4]": [0x9d, 0x9e],
};

// Stems (KEYBOARD) pad 1 control (pad control = [this value] + [pad  number] - 1)
PioneerDDJFLX10.stemMutePadsFirstControl = 0x40;

// Pitch shift (KEY SHIFT) pads mode status for each deck, without or with SHIFT pressed
PioneerDDJFLX10.pitchPadsModesStatus = PioneerDDJFLX10.stemsPadsModesStatus;

// Pitch shift (KEY SHIFT) pad 1 control (pad control = [this value] + [pad  number] - 1)
PioneerDDJFLX10.pitchPadsFirstControl = 0x70;

PioneerDDJFLX10.quickJumpSize = 16;

// Used for tempo slider
PioneerDDJFLX10.highResMSB = {
    "[Master]": {},
    "[Channel1]": {},
    "[Channel2]": {},
    "[Channel3]": {},
    "[Channel4]": {},
};

PioneerDDJFLX10.toggleLight = function(midiIn, active) {
    midi.sendShortMsg(midiIn.status, midiIn.data1, active ? 0x7F : 0);
};

//
// Init
//

PioneerDDJFLX10.init = function() {
    const decks = PioneerDDJFLX10.decks;
    decks.forEach(function(group) {
        engine.makeConnection(group, "vu_meter", PioneerDDJFLX10.vuMeterUpdate);
        midi.sendShortMsg(0xB0 + PioneerDDJFLX10.deckIndex(group), 0x02, 0);
        engine.softTakeover(group, "rate", true);
    });
    if (typeof PioneerDDJ1000 !== "undefined") {
        engine.softTakeover(PioneerDDJFLX10.beatFxSlot, "meta", true);
    } else {
        const light = PioneerDDJFLX10.beatFxLights;
        engine.makeConnection(PioneerDDJFLX10.beatFxSlot, "enabled", light);
        engine.makeConnection(PioneerDDJFLX10.beatFxUnit, "enabled", light);
        engine.makeConnection(PioneerDDJFLX10.beatFxUnit, "route", light);
        light();
    }

    const samplerCount = 16;
    if (engine.getValue("[App]", "num_samplers") < samplerCount) {
        engine.setValue("[App]", "num_samplers", samplerCount);
    }
    for (let i = 1; i <= samplerCount; ++i) {
        engine.makeConnection("[Sampler" + i + "]", "play", PioneerDDJFLX10.samplerPlayOutputCallbackFunction);
        engine.makeConnection("[Sampler" + i + "]", "track_loaded", PioneerDDJFLX10.samplerPlayOutputCallbackFunction);
    }

    decks.forEach(function(group) {
        engine.makeConnection(group, "sampler_page", PioneerDDJFLX10.samplerPlayOutputCallbackFunction);
        // The DDJ-1000 shares this base script but uses static hot cue rows.
        if (typeof PioneerDDJ1000 === "undefined") {
            engine.makeConnection(group, "hotcue_page", PioneerDDJFLX10.pageChanged);
            engine.makeConnection(group, "sampler_page", PioneerDDJFLX10.pageChanged);
            for (let cue = 1; cue <= 16; ++cue) {
                engine.makeConnection(group, "hotcue_" + cue + "_status", PioneerDDJFLX10.cueChanged);
            }
            // The rekordbox default assigns the left pads slots 1–8 and
            // the right pads 9–16. PAGE can switch either side.
            engine.setValue(group, "sampler_page", PioneerDDJFLX10.deckIndex(group) & 1);
            PioneerDDJFLX10.jumpPage[group] = 1;
            engine.setValue(group, "pad_jump_page", 1);
            PioneerDDJFLX10.pageChanged(0, group);
            engine.makeConnection(group, "track_loaded", PioneerDDJFLX10.padFxTrackChanged);
            engine.makeConnection(group, "loop_enabled", PioneerDDJFLX10.loopPadLights);
            engine.makeConnection(group, "beatloop_size", PioneerDDJFLX10.loopPadLights);
            engine.setValue(group, "pad_keyboard_select", 0);
            PioneerDDJFLX10.loopPadLights(0, group);
            engine.setValue(group, "pad_fx_bank", 0);
            engine.setValue(group, "pad_fx_touch", 0);
            engine.makeConnection(group, "pad_fx_touch", PioneerDDJFLX10.padFxTouch);
            const rack = "[EffectRack1_EffectUnit" + (PioneerDDJFLX10.deckIndex(group) + 6);
            for (let i = 1; i <= 3; ++i) {
                engine.makeConnection(rack + "_Effect" + i + "]", "enabled", function(on, slot) {
                    if (!on) PioneerDDJFLX10.padFxSlotOff(group, slot);
                });
            }
            engine.setValue(group, "pad_fx_held", 0);
            PioneerDDJFLX10.padFxLights(group, 0, 0);
            PioneerDDJFLX10.padFxLights(group, 2, 0);
        }

        PioneerDDJFLX10.setLoopButtonLights(PioneerDDJFLX10.deckStatus(group), 0x7F);

        // openDJ: the controller starts in HOT CUE mode; light its button.
        midi.sendShortMsg(PioneerDDJFLX10.deckStatus(group), PioneerDDJFLX10.padModeLights.hotcueMode, 0x7F);

        // openDJ: the pads follow the pages in the deck's pad tabs.
        for (let tab = 1; tab <= 8; ++tab) {
            engine.makeConnection(group, "pad_slot_" + tab, PioneerDDJFLX10.padSlotChanged);
        }

        engine.makeConnection(group, "loop_enabled", PioneerDDJFLX10.loopToggle);

        // Register callbacks for each deck, when a file is loaded and the number of stems is available
        engine.makeConnection(group, "stem_count", PioneerDDJFLX10.stemCountChanged);
        if (PioneerDDJFLX10.tabletStems()) {
            engine.makeConnection(group, "stem_ready", PioneerDDJFLX10.stemCountChanged);
            engine.makeConnection(group, "track_loaded", PioneerDDJFLX10.stemTrackLoaded);
        }
        engine.makeConnection(group, "stem_fx_mode", PioneerDDJFLX10.stemCountChanged);

        // Register callbacks for each stems of each decks, to change pad lights when muted/unmuted
        for (let stem = 1; stem <= 5; stem++) {
            engine.makeConnection(PioneerDDJFLX10.stemGroup(group, stem), "mute", PioneerDDJFLX10.stemMuteChanged);
        }

        // Register callbacks for each deck, when a file is loaded to reset pitch shift
        engine.makeConnection(group, "track_loaded", PioneerDDJFLX10.pitchAdjusted);

        // Register callbacks for each deck, when the pitch shift is modified
        engine.makeConnection(group, "pitch_adjust", PioneerDDJFLX10.pitchAdjusted);
        // openDJ: the KEYBOARD pads take the colour of the hot cue they play.
        engine.makeConnection(group, "hotcue_focus", PioneerDDJFLX10.pitchAdjusted);

        engine.makeConnection(group, "sync_leader", PioneerDDJFLX10.syncLeaderLight);
        PioneerDDJFLX10.routePads(group);
    });
    PioneerDDJFLX10.samplerPlayOutputCallbackFunction();

    // The jog displays: show them, light the rings, follow the decks.
    PioneerDDJFLX10.decks.forEach(function(group, i) {
        midi.sendShortMsg(0x9F, 0x5D + i, 0x00);
        midi.sendShortMsg(0xBF, 0x09 + i, 0x01);
        engine.makeConnection(group, "keylock", PioneerDDJFLX10.keylockDisplay).trigger();
        engine.makeConnection(group, "sync_leader", PioneerDDJFLX10.leaderDisplay).trigger();
        engine.makeConnection(group, "sync_enabled", PioneerDDJFLX10.syncDisplay).trigger();
        engine.makeConnection("[QuickEffectRack1_" + group + "]", "loaded_chain_preset", PioneerDDJFLX10.colorFxLights);
    });
    PioneerDDJFLX10.colorFxLights();
    PioneerDDJFLX10.jogDisplays = PioneerDDJFLX10.decks.map(function() { return [-1, -1, -1, -1, -1, -1, -1, -1]; });
    PioneerDDJFLX10.jogDisplayTimer = engine.beginTimer(40, PioneerDDJFLX10.jogDisplayUpdate);

    // openDJ: the jog screens' waveforms come over USB HID, from the
    // "Pioneer DDJ-FLX10 jog screens" mapping; it says when it runs.
    engine.makeConnection(PioneerDDJFLX10.screens, "running", PioneerDDJFLX10.screensRunning).trigger();
};

//
// Jog screens over HID (openDJ)
//

// The HID mapping sets `running` while it drives the screens; this script
// then puts the screens in HID mode with these SysEx messages, keeps them
// there, and bumps `gate` so the HID mapping sends everything again. The
// messages are those a DJ app sends to show waveforms, as found by the
// people who worked out the FLX10's screens for Mixxx (Veezuhz, Loui1979).
PioneerDDJFLX10.screens = "[DDJFLX10Screens]";
PioneerDDJFLX10.screenSysex = (function() {
    const head = [0xF0, 0x00, 0x40, 0x05, 0x00, 0x00, 0x04, 0x01, 0x00];
    const msg = function(body) { return head.concat(body, [0xF7]); };
    return {
        session: [0xF0, 0x00, 0x20, 0x7F, 0x01, 0x02, 0x01, 0x01, 0x22, 0x0F, 0x0C, 0x06, 0x08,
            0x04, 0x0A, 0x02, 0x02, 0x05, 0x00, 0x00, 0x0E, 0x0A, 0x0E, 0x03, 0x04, 0xF7],
        enter: msg([0x03, 0x01]),
        keepalive: msg([0x50, 0x31]),
        deck: function(i) { return msg([0x11 + i, 0x00, 0x00, 0x02, 0x0E, 0x0E, 0x05]); },
        globalB: msg([0x0B, 0x31, 0x00, 0x00, 0x00, 0x00, 0x00]),
        globalC: msg([0x0C, 0x00, 0x00, 0x02, 0x0E, 0x0E, 0x05, 0x00, 0x01]),
    };
})();
PioneerDDJFLX10.screenKeepalive = 0;
PioneerDDJFLX10.remaining = [false, false, false, false];

// P13–P14 send a different SHIFT+PAGE note in each pad mode. HID can
// change the global jog view. With MIDI only the documented per-deck
// ELAPSED/REMAIN format is available, so change both its flag and clock.
PioneerDDJFLX10.jogPage = function(channel, control, value, status) {
    if (!value || (status & 0xF0) === 0x80) return;
    const P = PioneerDDJFLX10;
    if (P.screenKeepalive) {
        const page = engine.getValue(P.screens, "page") || 1;
        const previous = control >= 1 && control <= 8;
        engine.setValue(P.screens, "page", 1 + (page + (previous ? 3 : 0)) % 5);
    } else {
        P.remaining[channel] = !P.remaining[channel];
        midi.sendShortMsg(0x9F, 0x14 + channel, P.remaining[channel] ? 127 : 0);
    }
};

PioneerDDJFLX10.screensRunning = function(value) {
    const sysex = PioneerDDJFLX10.screenSysex;
    const send = function(bytes) { midi.sendSysexMsg(bytes, bytes.length); };
    if (PioneerDDJFLX10.screenKeepalive) {
        engine.stopTimer(PioneerDDJFLX10.screenKeepalive);
        PioneerDDJFLX10.screenKeepalive = 0;
    }
    if (value > 0) {
        send(sysex.session);
        send(sysex.enter);
        for (let i = 0; i < 4; ++i) {
            send(sysex.deck(i));
        }
        send(sysex.globalB);
        send(sysex.globalC);
        PioneerDDJFLX10.screenKeepalive = engine.beginTimer(340, function() { send(sysex.keepalive); });
        engine.setValue(PioneerDDJFLX10.screens, "gate", engine.getValue(PioneerDDJFLX10.screens, "gate") + 1);
    } else {
        // Back to the MIDI displays: send all of them again.
        PioneerDDJFLX10.remaining.forEach(function(remain, i) {
            midi.sendShortMsg(0x9F, 0x14 + i, remain ? 127 : 0);
        });
        PioneerDDJFLX10.jogDisplays = PioneerDDJFLX10.decks.map(function() { return [-1, -1, -1, -1, -1, -1, -1, -1]; });
    }
};

//
// Waveform zoom
//

PioneerDDJFLX10.waveformZoom = function(midichan, control, value, status, group) {
    if (!value || value === 64) return;
    if (value > 64) {
        script.triggerControl(group, "waveform_zoom_up", 100);
    } else {
        script.triggerControl(group, "waveform_zoom_down", 100);
    }
};

//
// Channel level lights
//

PioneerDDJFLX10.vuMeterUpdate = function(value, group) {
    midi.sendShortMsg(0xB0 + PioneerDDJFLX10.deckIndex(group), 0x02, value * 127);
};

//
// Jog displays
//

// A 14-bit value as two CCs on the display channel (16).
PioneerDDJFLX10.sendDisplay = function(msb, value) {
    midi.sendShortMsg(0xBF, msb, (value >> 7) & 0x7F);
    midi.sendShortMsg(0xBF, msb + 0x20, value & 0x7F);
};

// Degrees (0 to 359) round a record at 33 1/3 rpm after some seconds.
PioneerDDJFLX10.degrees = function(seconds) {
    const turns = Math.max(0, seconds) * (100 / 3) / 60;
    return Math.floor((turns - Math.floor(turns)) * 360) % 360;
};

// The playhead marker, the cue point, BPM and time, sent when they change.
PioneerDDJFLX10.jogDisplayUpdate = function() {
    // While the HID mapping draws the screens it shows these too, and the
    // two fight over the same places on the screen.
    if (PioneerDDJFLX10.screenKeepalive) {
        return;
    }
    PioneerDDJFLX10.decks.forEach(function(group, i) {
        const loaded = engine.getValue(group, "track_loaded");
        const duration = engine.getValue(group, "duration");
        const seconds = engine.getValue(group, "playposition") * duration;
        let cue = 0x3FFF;
        // openDJ: cue_point is in seconds.
        const point = engine.getValue(group, "cue_point");
        if (loaded && point >= 0) {
            cue = PioneerDDJFLX10.degrees(point);
        }
        const clock = PioneerDDJFLX10.remaining[i] ? Math.ceil(duration - seconds) : Math.floor(seconds);
        const left = loaded ? Math.max(0, clock) : 0;
        const now = [
            loaded ? PioneerDDJFLX10.degrees(seconds) : 0,
            cue,
            loaded ? Math.min(9999, Math.round(engine.getValue(group, "bpm") * 10)) : 0,
            Math.min(99, Math.floor(left / 60)),
            left % 60,
            loaded ? PioneerDDJFLX10.displayKey(engine.getValue(group, "key")) : 0,
            0x0D + Math.max(-12, Math.min(12, Math.round(engine.getValue(group, "pitch_adjust")))),
            PioneerDDJFLX10.displaySpeed(group),
        ];
        const last = PioneerDDJFLX10.jogDisplays[i];
        if (now[0] !== last[0]) { PioneerDDJFLX10.sendDisplay(0x10 + i, now[0]); }
        if (now[1] !== last[1]) { PioneerDDJFLX10.sendDisplay(0x1C + i, now[1]); }
        if (now[2] !== last[2]) { PioneerDDJFLX10.sendDisplay(0x14 + i, now[2]); }
        if (now[3] !== last[3]) { midi.sendShortMsg(0xBF, 0x42 + 2 * i, now[3]); }
        if (now[4] !== last[4]) { midi.sendShortMsg(0xBF, 0x43 + 2 * i, now[4]); }
        if (now[5] !== last[5]) { midi.sendShortMsg(0xB0 + i, 0x49, now[5]); }
        if (now[6] !== last[6]) { midi.sendShortMsg(0xB0 + i, 0x4A, now[6]); }
        if (now[7] !== last[7]) { PioneerDDJFLX10.sendDisplay(0x18 + i, now[7]); }
        PioneerDDJFLX10.jogDisplays[i] = now;
    });
};

// openDJ: the jog display's number for a key (the deck's `key`, numbered as
// in Mixxx: 1-12 C to B major, 13-24 C to B minor), 0 for none. The
// display goes up the majors a semitone at a time, each followed by its
// relative minor: 1 C, 2 Am, 3 Db, 4 Bbm... 24 Abm.
PioneerDDJFLX10.displayKey = function(key) {
    key = Math.round(key);
    if (key >= 1 && key <= 12) {
        return (key - 1) * 2 + 1;
    }
    if (key >= 13 && key <= 24) {
        // A minor key's relative major is a minor third above it.
        return ((key - 13 + 3) % 12) * 2 + 2;
    }
    return 0;
};

// openDJ: the tempo for the jog display, -100.0% to +100.0% sent as tenths
// of a percent above -100% (0 to 2000), as the community FLX10 mapping does.
PioneerDDJFLX10.displaySpeed = function(group) {
    const dir = engine.getValue(group, "rate_dir") < 0 ? -1 : 1;
    const percent = engine.getValue(group, "rate") * engine.getValue(group, "rateRange") * dir * 100;
    return Math.round((Math.max(-100, Math.min(100, percent)) + 100) * 10);
};

// MASTER TEMPO, MASTER and SYNC on the jog displays.
PioneerDDJFLX10.displayLight = function(first) {
    return function(value, group) {
        midi.sendShortMsg(0x9F, first + PioneerDDJFLX10.deckIndex(group), value > 0 ? 0x7F : 0x00);
    };
};
PioneerDDJFLX10.keylockDisplay = PioneerDDJFLX10.displayLight(0x20);
PioneerDDJFLX10.leaderDisplay = PioneerDDJFLX10.displayLight(0x18);
PioneerDDJFLX10.syncDisplay = PioneerDDJFLX10.displayLight(0x1C);

//
// DDJ-FLX10 MIDI list M2, D8 and M9. Channel fader-start messages
// request a state, so a second PLAY must not stop a running track.
PioneerDDJFLX10.channelStart = function(_channel, control, value, _status, group) {
    if (control === 0x52) {
        engine.setValue(group, "cue_gotoandstop", value ? 1 : 0);
    } else if (value) {
        engine.setValue(group, control === 0x66 ? "play" : "sync_enabled", 1);
    }
};

// openDJ has a continuous cue/master blend, not a separate master PFL.
// Use MASTER CUE for master-only and return to the previous balance.
// Moving the physical knob away from master always wins.
PioneerDDJFLX10.previousMix = -1;
PioneerDDJFLX10.masterCue = function(_channel, _control, value) {
    if (!value) return;
    const mix = engine.getValue("[Master]", "headMix");
    if (mix >= 1) {
        engine.setValue("[Master]", "headMix", PioneerDDJFLX10.previousMix);
    } else {
        PioneerDDJFLX10.previousMix = mix;
        engine.setValue("[Master]", "headMix", 1);
    }
};

// Sync leader (MASTER)
//

// MASTER makes the deck the one the others sync to, and again lets the
// app choose.
PioneerDDJFLX10.masterPressed = function(_channel, _control, value, _status, group) {
    if (value) {
        engine.setValue(group, "sync_leader", engine.getValue(group, "sync_leader") === 2 ? 0 : 2);
    }
};

PioneerDDJFLX10.syncLeaderLight = function(value, group) {
    midi.sendShortMsg(PioneerDDJFLX10.deckStatus(group), 0x5C, value > 0 ? 0x7F : 0x00);
};

//
// Effects
//

// openDJ: the BEAT FX section drives openDJ's Beat FX unit, one effect
// sent to deck 1, deck 2 or both, as in rekordbox:
//   FX SELECT sends one note per physical detent,
//   BEAT < > halve and double its length (SHIFT: AUTO tempo, TAP tempo),
//   LEVEL/DEPTH is the effect's depth (its meta knob),
//   ON/OFF turns it on and off (SHIFT: release, letting the tail ring out).
PioneerDDJFLX10.beatFxUnit = "[EffectRack1_EffectUnit5]";
PioneerDDJFLX10.beatFxSlot = "[EffectRack1_EffectUnit5_Effect1]";

PioneerDDJFLX10.shifted = function() {
    return PioneerDDJFLX10.shiftButtonDown.some(function(down) { return down; });
};

// F15. The FLX10 sends a 14-bit absolute position. The DDJ-1000's
// separate mapping supplies only the coarse byte to this shared handler.
PioneerDDJFLX10.beatFxLevelDepthRotate = function(_channel, control, value) {
    if (typeof PioneerDDJ1000 !== "undefined") {
        engine.setParameter(PioneerDDJFLX10.beatFxSlot, "meta", value / 127);
        return;
    }
    const full = PioneerDDJFLX10.pair("[Master]", control, value);
    if (full !== undefined) engine.setParameter(PioneerDDJFLX10.beatFxSlot, "meta", full / 16383);
};

// F13. Use the engine's stable loaded_effect IDs (not menu indices).
// Shepard is an endless filter sweep. It approximates the rising/falling
// effects, but cannot generate the two Mobius waveforms on silence.
PioneerDDJFLX10.beatFxEffects = {
    0x20: 18, // LOW CUT ECHO → Filter Echo
    0x21: 1, // ECHO
    0x22: 27, // MT DELAY → Multi Tap
    0x23: 12, // SPIRAL
    0x24: 2, // REVERB
    0x25: 7, // TRANS
    0x26: 25, // ENIGMA JET → Shepard
    0x27: 4, // FLANGER
    0x28: 6, // PHASER
    0x29: 24, // STRETCH
    0x2A: 36, // SLIP ROLL
    0x2B: 8, // ROLL
    0x2C: 25, // MOBIUS SAW → Shepard
    0x2D: 25, // MOBIUS TRI → Shepard
};

PioneerDDJFLX10.beatFxSelect = function(_channel, control, value) {
    if (value === 0) { return; }
    const slot = PioneerDDJFLX10.beatFxSlot;
    const id = PioneerDDJFLX10.beatFxEffects[control];
    engine.setValue(slot, "loaded_effect", id);
    // The tablet starts in Ping Pong, another preset of Echo. Turning
    // SELECT to ECHO must also restore straight stereo feedback.
    if (id === 1) engine.setValue(slot, "parameter3", 0);
};

// Halves (-1) or doubles (+1) the effect's length, within the effect's
// own limits; effects without a length stay as they are.
PioneerDDJFLX10.changeBeatFxBeats = function(direction) {
    const slot = PioneerDDJFLX10.beatFxSlot;
    // Reverb has no beat period. F11/F12 adjust its size (decay).
    if (engine.getValue(slot, "loaded_effect") === 2 && typeof PioneerDDJ1000 === "undefined") {
        const size = engine.getValue(slot, "parameter1");
        engine.setValue(slot, "parameter1", Math.max(0.01, Math.min(1, size + direction * 0.05)));
        return;
    }
    const key = direction > 0 ? "beats_double" : "beats_halve";
    engine.setValue(PioneerDDJFLX10.beatFxSlot, key, 1);
    engine.setValue(PioneerDDJFLX10.beatFxSlot, key, 0);
};

PioneerDDJFLX10.pushBeatFxUnit = function(key) {
    engine.setValue(PioneerDDJFLX10.beatFxUnit, key, 1);
    engine.setValue(PioneerDDJFLX10.beatFxUnit, key, 0);
};

PioneerDDJFLX10.beatFxLeftPressed = function(_channel, _control, value) {
    if (value === 0) { return; }

    if (_control === 0x66 || PioneerDDJFLX10.shifted()) {
        PioneerDDJFLX10.pushBeatFxUnit("bpm_auto");
    } else {
        PioneerDDJFLX10.changeBeatFxBeats(-1);
    }
};

PioneerDDJFLX10.beatFxRightPressed = function(_channel, _control, value) {
    if (value === 0) { return; }

    if (_control === 0x6B || PioneerDDJFLX10.shifted()) {
        PioneerDDJFLX10.pushBeatFxUnit("bpm_tap");
    } else {
        PioneerDDJFLX10.changeBeatFxBeats(1);
    }
};

// F16 sends a momentary press on 94 47. Some units also report absolute
// state on 94 46. Keep this separate from the release effect (94 43).
PioneerDDJFLX10.beatFxLights = function() {
    const unit = PioneerDDJFLX10.beatFxUnit;
    const on = engine.getValue(unit, "route") && engine.getValue(unit, "enabled") &&
        engine.getValue(PioneerDDJFLX10.beatFxSlot, "enabled");
    midi.sendShortMsg(0x94, 0x47, on ? 127 : 0);
};

PioneerDDJFLX10.beatFxOnOffPressed = function(_channel, control, value, status) {
    const unit = PioneerDDJFLX10.beatFxUnit;
    const slot = PioneerDDJFLX10.beatFxSlot;
    const pressed = value && (status & 0xF0) !== 0x80;
    if (control === 0x47 && !pressed) return;
    const wasOn = engine.getValue(unit, "enabled") && engine.getValue(slot, "enabled");
    const on = engine.getValue(unit, "route") && (control === 0x46 ? pressed : !wasOn);
    if (on) engine.setValue(unit, "enabled", 1);
    engine.setValue(slot, "enabled", on ? 1 : 0);
};

PioneerDDJFLX10.beatFxOnOffShiftPressed = function(_channel, _control, value, status) {
    const pressed = value && (status & 0xF0) !== 0x80;
    if (typeof PioneerDDJ1000 === "undefined") {
        midi.sendShortMsg(0x94, 0x43, pressed ? 127 : 0);
    }
    if (pressed) PioneerDDJFLX10.pushBeatFxUnit("release");
};

// CH SELECT sends the position it lands on: CH1 to CH4 (notes 0x10 to
// 0x13), the Beat FX unit's route 1 to 4, MASTER (0x14), the main mix
// (route 6), or MIC and SAMPLER (0x15, 0x16), which send it nowhere (0).
PioneerDDJFLX10.beatFxChannelSelect = function(_channel, control, value) {
    if (value === 0) { return; }

    const route = control === 0x14 ? 6 : control >= 0x10 && control <= 0x13 ? control - 0x10 + 1 : 0;
    engine.setValue(PioneerDDJFLX10.beatFxUnit, "route", route);
    // The engine cannot send Unit 5 to these buses. Don't leave it armed
    // for the next time the selector passes through a live channel.
    if (!route && typeof PioneerDDJ1000 === "undefined") {
        engine.setValue(PioneerDDJFLX10.beatFxSlot, "enabled", 0);
    }
};

// DECK 1/3 and 2/4: the FLX10 says which deck a side now plays with note 0x3C
// on that deck's channel ("control on"). The app follows: the side's deck
// number lights in 4-Deck (`[Controller],deck3` and `deck4`), and choosing
// deck 3 or 4 from another layout opens 4-Deck, where those decks show.
PioneerDDJFLX10.fourDeckLayout = 2;
PioneerDDJFLX10.deckSelected = function(channel, _control, value) {
    if (value !== 0x7F) {
        return;
    }
    PioneerDDJFLX10.noteSide(channel);
    const upper = channel >= 2;
    if (upper && engine.getValue("[Skin]", "layout") !== PioneerDDJFLX10.fourDeckLayout) {
        engine.setValue("[Skin]", "layout", PioneerDDJFLX10.fourDeckLayout);
    }
    engine.setValue("[Controller]", channel % 2 === 0 ? "deck3" : "deck4", upper ? 1 : 0);
};

// VIEW shares the live, touch-synchronised browser flag. A press and its
// release can arrive between two display frames, so only the press toggles.
PioneerDDJFLX10.viewPressed = function(_channel, control, value) {
    if (!value) return;
    if (control === 0x68 || control === 0x66) {
        engine.setValue("[Library]", control === 0x68 ? "RelatedTracks" : "PlaylistPalette", 1);
    } else {
        const key = "maximize_library";
        engine.setValue("[Master]", key, engine.getValue("[Master]", key) ? 0 : 1);
    }
};

// The shifted encoder push has no assigned rekordbox load action. It can
// move from the folder tree into a list, but must never replace a deck.
PioneerDDJFLX10.enterPressed = function(_channel, _control, value) {
    if (value && engine.getValue("[Library]", "focused_widget") < 2.5) {
        engine.setValue("[Library]", "GoToItem", 1);
    }
};

// BROWSE press: the FLX10 sends it as LOAD for the deck the side plays
// (notes 0x46 to 0x49). As in rekordbox, it opens the folder or playlist
// picked in the folders pane, and loads the track picked in the list.
PioneerDDJFLX10.browsePressed = function(_channel, _control, value, _status, group) {
    if (!value) {
        return;
    }
    if (engine.getValue("[Library]", "focused_widget") < 2.5) {
        engine.setValue("[Library]", "GoToItem", 1);
    } else {
        engine.setValue(group, "LoadSelectedTrack", 1);
    }
};

//
// openDJ: the FLX10's own buttons
//

// F1. COLOR knobs are dedicated to their channels. Apply each complete
// hardware position immediately, with the center detent exactly dry.
PioneerDDJFLX10.colorRotate = function(_channel, control, value, _status, group) {
    const full = PioneerDDJFLX10.pair(group, control, value);
    if (full === undefined) return;
    const p = full === 8192 ? 0.5 : full / 16383;
    engine.setParameter("[QuickEffectRack1_" + group + "]", "super1", p);
};

// F2–F7. Pressing the selected effect again cancels it across all four
// decks. Preset 0 is bypass. FILTER is a real effect (preset 1).
PioneerDDJFLX10.colorFxButtons = {0x00: 2, 0x01: 3, 0x02: 5, 0x03: 6, 0x04: 4, 0x05: 1};

PioneerDDJFLX10.colorFxPressed = function(_channel, control, value, status) {
    if (!value || (status & 0xF0) === 0x80) return;
    const preset = PioneerDDJFLX10.colorFxButtons[control & 7];
    const current = engine.getValue("[QuickEffectRack1_[Channel1]]", "loaded_chain_preset");
    const legacy = typeof PioneerDDJ1000 !== "undefined";
    const next = current === preset ? (legacy ? 1 : 0) : preset;
    PioneerDDJFLX10.decks.forEach(function(group) {
        const rack = "[QuickEffectRack1_" + group + "]";
        engine.setValue(rack, "loaded_chain_preset", next);
        if (!legacy && next) engine.setValue(rack, "enabled", 1);
    });
};

PioneerDDJFLX10.colorFxLights = function() {
    const current = engine.getValue("[QuickEffectRack1_[Channel1]]", "loaded_chain_preset");
    const legacy = typeof PioneerDDJ1000 !== "undefined";
    Object.keys(PioneerDDJFLX10.colorFxButtons).forEach(function(control) {
        const preset = PioneerDDJFLX10.colorFxButtons[control];
        const value = preset === current && !(legacy && preset === 1) ? 127 : 0;
        midi.sendShortMsg(0x96, Number(control), value);
        if (!legacy) midi.sendShortMsg(0x96, Number(control) + 8, value);
    });
};

// CROSSFADER ASSIGN sends 0x7F on the note of the side it moves to: A
// (0x16), THRU (0x1D) or B (0x18).
PioneerDDJFLX10.crossfaderSides = {0x16: 0, 0x1D: 1, 0x18: 2};
PioneerDDJFLX10.crossfaderAssign = function(_channel, control, value, _status, group) {
    if (value === 0x7F) {
        engine.setValue(group, "orientation", PioneerDDJFLX10.crossfaderSides[control]);
    }
};

// M7. The ordinary EQ rows keep pickup and follow the mixer mode.
// Part ISO overrides just these knobs, only while stems are available.
PioneerDDJFLX10.togglePartIso = function(_channel, control, value, status, group) {
    if (!value) return;
    const on = !engine.getValue(group, "flx10_part_iso");
    if (on) PioneerDDJFLX10.prepareStems(group);
    engine.setValue(group, "flx10_part_iso", on ? 1 : 0);
    midi.sendShortMsg(status, control, on ? 127 : 0);
};

// M4–M6, M20, F1 and F15. The mapping forwards individual CC bytes for
// scripted rows. Pair them by deck and knob before applying a value.
PioneerDDJFLX10.pair = function(group, control, value) {
    const key = control & 31;
    const msb = PioneerDDJFLX10.highResMSB[group];
    if (control < 32) {
        msb[key] = value;
        return;
    }
    if (msb[key] === undefined) return;
    const full = (msb[key] << 7) | value;
    delete msb[key];
    return full;
};

PioneerDDJFLX10.partIsoKnob = function(_channel, control, value, _status, group) {
    const full = PioneerDDJFLX10.pair(group, control, value);
    if (full === undefined || !PioneerDDJFLX10.prepareStems(group)) return;
    const count = engine.getValue(group, "stem_count");
    const parts = {7: [2, 3], 11: [4], 15: [1, 5]}; // HI instruments, MID vocals, LOW drums
    parts[control & 31].forEach(function(stem) {
        if (stem <= count) {
            engine.setValue(PioneerDDJFLX10.stemGroup(group, stem), "volume",
                full === 16383 ? 2 : full / 8192);
        }
    });
};

PioneerDDJFLX10.samplerVolume = function(_channel, control, value, _status, group) {
    const full = PioneerDDJFLX10.pair(group, control, value);
    if (full === undefined) return;
    // Slot pregain stays independent of the SAMPLER VOL knob.
    for (let slot = 1; slot <= 16; ++slot) {
        engine.setValue("[Sampler" + slot + "]", "volume", full / 16383);
    }
};

// ACTIVE PART: DRUMS (kick and hi-hats), VOCAL and INST (bass and
// instruments) mute and unmute those stems ([ChannelN_StemM]: 1 kick,
// 2 bass, 3 instruments, 4 vocals, 5 hi-hats).
PioneerDDJFLX10.activeParts = {0x0D: [1, 5], 0x0E: [4], 0x0F: [2, 3]};
PioneerDDJFLX10.partAudible = function(group, stems) {
    // The renderer links the upper drum band to the whole kit's mute.
    // INST is audible if either its bass or its other instruments play.
    const on = function(stem) {
        return engine.getValue(PioneerDDJFLX10.stemGroup(group, stem), "mute") <= 0.5;
    };
    return stems[0] === 1 ? on(1) : stems.some(on);
};
PioneerDDJFLX10.activePartPressed = function(_channel, control, value, _status, group) {
    if (!value || !PioneerDDJFLX10.prepareStems(group)) {
        // openDJ: the button lights itself while held; put back its light.
        PioneerDDJFLX10.activePartLights(group);
        return;
    }
    const stems = PioneerDDJFLX10.activeParts[control];
    const muted = PioneerDDJFLX10.partAudible(group, stems) ? 1 : 0;
    const count = engine.getValue(group, "stem_count");
    stems.forEach(function(stem) {
        if (count && stem > count) return;
        engine.setValue(PioneerDDJFLX10.stemGroup(group, stem), "mute", muted);
        if (!muted) engine.setValue(PioneerDDJFLX10.stemFxGroup(group, stem), "enabled", 0);
    });
    PioneerDDJFLX10.activePartLights(group);
};

// openDJ: each ACTIVE PART button is lit while its stems play and dims
// once they are muted, as in rekordbox; all three are dark when the track
// has no stems.
PioneerDDJFLX10.activePartLights = function(group) {
    const channel = group.match(/\[Channel\d+/)[0] + "]";
    const count = PioneerDDJFLX10.availableStems(channel);
    Object.keys(PioneerDDJFLX10.activeParts).forEach(function(control) {
        const stems = PioneerDDJFLX10.activeParts[control];
        const playing = count >= 4 && PioneerDDJFLX10.partAudible(channel, stems);
        midi.sendShortMsg(PioneerDDJFLX10.deckStatus(channel), Number(control), playing ? 0x7F : 0x00);
    });
};

// D20. Only momentary SLIP REVERSE has the eight-beat limit.
// Use the deck's playing BPM at press time. Without a grid, release
// still ends the roll. The shifted REVERSE latch stays independent.
PioneerDDJFLX10.reverseTimers = {};
PioneerDDJFLX10.slipReverse = function(_channel, _control, value, _status, group) {
    const timers = PioneerDDJFLX10.reverseTimers;
    if (timers[group] !== undefined) {
        engine.stopTimer(timers[group]);
        delete timers[group];
    }
    engine.setValue(group, "reverseroll", value ? 1 : 0);
    const bpm = engine.getValue(group, "bpm");
    if (value && bpm > 0) {
        timers[group] = engine.beginTimer(8 * 60000 / bpm, function() {
            delete timers[group];
            engine.setValue(group, "reverseroll", 0);
        }, true);
    }
};

// 4 BEAT JUMP < >.
PioneerDDJFLX10.beatJump = function(beats) {
    return function(_channel, _control, value, _status, group) {
        if (value) {
            engine.setValue(group, "beatjump", beats);
        }
    };
};
PioneerDDJFLX10.beatJumpBack = PioneerDDJFLX10.beatJump(-4);
PioneerDDJFLX10.beatJumpForward = PioneerDDJFLX10.beatJump(4);

// 4 BEAT JUMP < > held: the FLX10 sends notes of their own (0x70, 0x71)
// once the press turns long, and their release; the deck searches back or
// forward at this speed while they're held, as in rekordbox.
PioneerDDJFLX10.searchSpeed = 4;
PioneerDDJFLX10.search = function(direction) {
    return function(_channel, _control, value, _status, group) {
        engine.setValue(group, "rateSearch", value ? direction * PioneerDDJFLX10.searchSpeed : 0);
    };
};
PioneerDDJFLX10.searchBack = PioneerDDJFLX10.search(-1);
PioneerDDJFLX10.searchForward = PioneerDDJFLX10.search(1);

// SLIP.
PioneerDDJFLX10.toggleSlip = function(_channel, _control, value, _status, group) {
    if (value) {
        script.toggleControl(group, "slip_enabled");
    }
};

//
// Loop IN/OUT ADJUST
//

// LOOP IN・1/2X and LOOP OUT・2X: while a loop plays they halve and double
// it, as their labels say; otherwise they set the loop's start and end.
// The FLX10 may also send 1/2X and 2X as notes of their own (0x12, 0x13),
// as rekordbox's mapping lists; those always halve and double.
PioneerDDJFLX10.fourBeatExit = function(_channel, _control, value, _status, group) {
    if (value && !engine.getValue(group, "loop_enabled")) {
        engine.setValue(group, "beatloop_size", 4);
    }
    engine.setValue(group, "beatloop_activate", value ? 1 : 0);
};
PioneerDDJFLX10.loopInPressed = function(channel, control, value, status, group) {
    PioneerDDJFLX10.loopOrSize(group, value, "loop_in", "loop_halve");
};
PioneerDDJFLX10.loopOutPressed = function(channel, control, value, status, group) {
    PioneerDDJFLX10.loopOrSize(group, value, "loop_out", "loop_double");
};
// Which of the two a press started, so its release goes to the same one.
PioneerDDJFLX10.loopHeld = {};
PioneerDDJFLX10.loopOrSize = function(group, value, point, size) {
    const id = group + point;
    if (value) {
        PioneerDDJFLX10.loopHeld[id] = engine.getValue(group, "loop_enabled") > 0 ? size : point;
    }
    const key = PioneerDDJFLX10.loopHeld[id] || point;
    engine.setValue(group, key, value ? 1 : 0);
};
PioneerDDJFLX10.loopHalvePressed = function(_channel, _control, value, _status, group) {
    engine.setValue(group, "loop_halve", value ? 1 : 0);
};
PioneerDDJFLX10.loopDoublePressed = function(_channel, _control, value, _status, group) {
    engine.setValue(group, "loop_double", value ? 1 : 0);
};

PioneerDDJFLX10.toggleLoopAdjustIn = function(channel, _control, value, _status, group) {
    if (value === 0 || engine.getValue(group, "loop_enabled") === 0) {
        return;
    }
    PioneerDDJFLX10.loopAdjustIn[channel] = !PioneerDDJFLX10.loopAdjustIn[channel];
    PioneerDDJFLX10.loopAdjustOut[channel] = false;
};

PioneerDDJFLX10.shiftOut = function(channel, control, value, status, group) {
    // D15. Always release RELOOP, even if the engine enabled the loop
    // between the two MIDI packets. Trimming starts on a fresh press.
    if (!value) {
        engine.setValue(group, "reloop_toggle", 0);
    } else if (engine.getValue(group, "loop_enabled")) {
        PioneerDDJFLX10.toggleLoopAdjustOut(channel, control, value, status, group);
    } else if (engine.getValue(group, "loop_end_position") > engine.getValue(group, "loop_start_position")) {
        engine.setValue(group, "reloop_toggle", 1);
    }
};

PioneerDDJFLX10.toggleLoopAdjustOut = function(channel, _control, value, _status, group) {
    if (value === 0 || engine.getValue(group, "loop_enabled") === 0) {
        return;
    }
    PioneerDDJFLX10.loopAdjustOut[channel] = !PioneerDDJFLX10.loopAdjustOut[channel];
    PioneerDDJFLX10.loopAdjustIn[channel] = false;
};

// The FLX10's shifted light follows Active Loop separately in the mapping.
PioneerDDJFLX10.setReloopLight = function(status, value) {
    midi.sendShortMsg(status, 0x14, value);
    if (typeof PioneerDDJ1000 !== "undefined") midi.sendShortMsg(status, 0x50, value);
};


PioneerDDJFLX10.setLoopButtonLights = function(status, value) {
    [0x10, 0x11, 0x4D, 0x4C].forEach(function(control) {
        midi.sendShortMsg(status, control, value);
    });
};

PioneerDDJFLX10.startLoopLightsBlink = function(channel, control, status, group) {
    let blink = 0x7F;

    PioneerDDJFLX10.stopLoopLightsBlink(group, control, status);

    PioneerDDJFLX10.timers[group][control] = engine.beginTimer(500, () => {
        blink = 0x7F - blink;

        // When adjusting the loop out position, turn the loop in light off
        if (PioneerDDJFLX10.loopAdjustOut[channel]) {
            midi.sendShortMsg(status, 0x10, 0x00);
            midi.sendShortMsg(status, 0x4C, 0x00);
        } else {
            midi.sendShortMsg(status, 0x10, blink);
            midi.sendShortMsg(status, 0x4C, blink);
        }

        // When adjusting the loop in position, turn the loop out light off
        if (PioneerDDJFLX10.loopAdjustIn[channel]) {
            midi.sendShortMsg(status, 0x11, 0x00);
            midi.sendShortMsg(status, 0x4D, 0x00);
        } else {
            midi.sendShortMsg(status, 0x11, blink);
            midi.sendShortMsg(status, 0x4D, blink);
        }
    });

};

PioneerDDJFLX10.stopLoopLightsBlink = function(group, control, status) {
    PioneerDDJFLX10.timers[group] = PioneerDDJFLX10.timers[group] || {};

    if (PioneerDDJFLX10.timers[group][control] !== undefined) {
        engine.stopTimer(PioneerDDJFLX10.timers[group][control]);
    }
    PioneerDDJFLX10.timers[group][control] = undefined;
    PioneerDDJFLX10.setLoopButtonLights(status, 0x7F);
};

PioneerDDJFLX10.loopToggle = function(value, group, control) {
    const status = PioneerDDJFLX10.deckStatus(group),
        channel = PioneerDDJFLX10.deckIndex(group);

    PioneerDDJFLX10.setReloopLight(status, value ? 0x7F : 0x00);

    if (value) {
        PioneerDDJFLX10.startLoopLightsBlink(channel, control, status, group);
    } else {
        PioneerDDJFLX10.stopLoopLightsBlink(group, control, status);
        PioneerDDJFLX10.loopAdjustIn[channel] = false;
        PioneerDDJFLX10.loopAdjustOut[channel] = false;
    }
};

//
// CUE/LOOP CALL
//

PioneerDDJFLX10.cueLoopCallLeft = function(_channel, _control, value, _status, group) {
    // openDJ: loop_halve rather than loop_scale, so the loop size box on
    // screen follows, and sets the next loop's size when none is on.
    engine.setValue(group, "loop_halve", value ? 1 : 0);
};

PioneerDDJFLX10.cueLoopCallRight = function(_channel, _control, value, _status, group) {
    // openDJ: loop_double rather than loop_scale, so the loop size box on
    // screen follows, and sets the next loop's size when none is on.
    engine.setValue(group, "loop_double", value ? 1 : 0);
};

//
// BEAT SYNC (D6). Only the ordinary button press toggles. Treat the
// separate long-press notification and either kind of release as feedback,
// so holding the key cannot re-enable a deck that was just switched off.
PioneerDDJFLX10.syncPressed = function(_channel, control, value, status, group) {
    if (control === 0x58 && (status & 0xF0) === 0x90 && value > 0) {
        const enabled = engine.getValue(group, "sync_enabled") > 0;
        engine.setValue(group, "sync_enabled", enabled ? 0 : 1);
    }
    // Keep the key and jog display in step immediately. Mapping outputs
    // and syncDisplay's connection handle subsequent touchscreen changes.
    const sync = engine.getValue(group, "sync_enabled");
    midi.sendShortMsg(PioneerDDJFLX10.deckStatus(group), 0x58, sync > 0 ? 0x7F : 0);
    PioneerDDJFLX10.syncDisplay(sync, group);
};

PioneerDDJFLX10.cycleTempoRange = function(_channel, _control, value, _status, group) {
    if (value === 0) { return; } // ignore release

    // Queue a range change for the audio engine. It rescales the fader
    // position so changing the range alone keeps the current speed.
    const ranges = typeof PioneerDDJ1000 === "undefined"
        ? PioneerDDJFLX10.tempoRanges : [0.06, 0.10, 0.16, 0.25];
    const current = engine.getValue(group, "rateRange");
    const next = (ranges.indexOf(current) + 1) % ranges.length;
    engine.setValue(group, "rate_range_set", ranges[next]);
};

//
// Jog wheels
//

PioneerDDJFLX10.jogTurn = function(channel, control, value, _status, group) {
    const deckNum = channel + 1;
    // wheel center at 64; <64 rew >64 fwd
    let newVal = value - 64;
    const ticks = newVal;
    // openDJ: in the FLX4's ticks, for the loop points and the bend.
    newVal *= PioneerDDJFLX10.jogScale;

    // The published loop positions are read-only mirrors. Send the
    // adjusted pair to the audio engine without changing play state.
    const adjustIn = PioneerDDJFLX10.loopAdjustIn[channel];
    if ((adjustIn || PioneerDDJFLX10.loopAdjustOut[channel]) && engine.getValue(group, "loop_enabled")) {
        let start = engine.getValue(group, "loop_start_position");
        let end = engine.getValue(group, "loop_end_position");
        const duration = engine.getValue(group, "duration");
        const step = ticks * PioneerDDJFLX10.loopTickSeconds;
        if (end <= start || duration <= 0) return;
        if (adjustIn) {
            start = Math.max(0, Math.min(end - 0.01, start + step));
        } else {
            end = Math.min(duration, Math.max(start + 0.01, end + step));
        }
        engine.setValue(group, "saved_loop_start", start);
        engine.setValue(group, "saved_loop_end", end);
        engine.setValue(group, "saved_loop_prepare", 1);
        engine.setValue(group, "saved_loop_prepare", 0);
        return;
    }

    // openDJ: the rim (0x21) always bends, even while the deck is still
    // easing back from a scratch, so twisting it never scratches.
    if (control !== 0x21 && engine.isScratching(deckNum)) {
        // Scratching counts the jog's own ticks (jogTicksPerTurn a turn).
        engine.scratchTick(deckNum, ticks);
    } else {
        // openDJ: the rim (and the platter when not touched) bends the
        // speed while it turns, faster clockwise and slower
        // counterclockwise, as in rekordbox. jog_bend takes rim ticks.
        engine.setValue(group, "jog_bend", newVal);
    }
};


// D3. The FLX10 sends distinct messages for shifted top and rim, even
// when the SHIFT key itself arrives later. Accumulate motion until the
// engine consumes the request. Edit the grid's original BPM at any tempo.
PioneerDDJFLX10.gridTurn = function(_channel, control, value, _status, group) {
    const ticks = value - 64;
    if (!ticks || !engine.getValue(group, "track_loaded") || engine.getValue(group, "bpmlock")) return;
    if (control === 0x26) {
        const pending = engine.getValue(group, "beats_translate_by");
        engine.setValue(group, "beats_translate_by", pending + ticks * PioneerDDJFLX10.loopTickSeconds);
    } else if (control === 0x1F) {
        const speed = engine.getValue(group, "speed");
        if (!(speed > 0)) return;
        const bpm = engine.getValue(group, "beats_set_bpm") || engine.getValue(group, "bpm") / speed;
        if (bpm >= 20 && bpm <= 300) {
            engine.setValue(group, "beats_set_bpm", Math.max(20, Math.min(300, bpm + ticks * 0.001)));
        }
    }
};

PioneerDDJFLX10.gridTouch = function(channel) {
    // A normal touch may have preceded SHIFT. End that scratch, and
    // never start a new one from a shifted touch or release.
    if (engine.isScratching(channel + 1)) engine.scratchDisable(channel + 1);
};

PioneerDDJFLX10.jogSearch = function(_channel, _control, value, _status, group) {
    const newVal = (value - 64) * PioneerDDJFLX10.jogScale * PioneerDDJFLX10.fastSeekScale;
    engine.setValue(group, "jog_search", newVal);
};

PioneerDDJFLX10.jogTouch = function(channel, _control, value) {
    const deckNum = channel + 1;
    PioneerDDJFLX10.noteSide(channel);

    // skip while adjusting the loop points
    if (PioneerDDJFLX10.loopAdjustIn[channel] || PioneerDDJFLX10.loopAdjustOut[channel]) {
        return;
    }

    if (value !== 0 && PioneerDDJFLX10.vinylMode(deckNum)) {
        engine.scratchEnable(deckNum, PioneerDDJFLX10.jogTicksPerTurn, 33+1/3, this.alpha, this.beta);
    } else {
        engine.scratchDisable(deckNum);
    }
};

//
// Shift button
//

PioneerDDJFLX10.shiftPressed = function(channel, _control, value, _status, _group) {
    const wasShifted = PioneerDDJFLX10.shifted();
    // One SHIFT key per side. DECK SELECT can change the channel
    // between that physical key's press and release.
    const held = value > 0 && (_status & 0xF0) !== 0x80;
    PioneerDDJFLX10.shiftButtonDown[channel] = held;
    if (typeof PioneerDDJ1000 === "undefined") PioneerDDJFLX10.shiftButtonDown[channel ^ 2] = held;
    if (wasShifted !== PioneerDDJFLX10.shifted()) {
        PioneerDDJFLX10.crossStarts = {};
        PioneerDDJFLX10.crossPosition = engine.getValue("[Master]", "crossfader");
    }
};

// M1. Observe the ordinary crossfader binding after pickup. Software
// automation alone must never start a deck. Returning to the muted edge
// can only back-cue a deck started by this same SHIFT gesture.
PioneerDDJFLX10.crossStarts = {};
PioneerDDJFLX10.crossPosition = 0;
PioneerDDJFLX10.crossfaderMoved = function(_channel, control) {
    if (control !== 0x3F || !PioneerDDJFLX10.shifted()) return;
    const before = PioneerDDJFLX10.crossPosition;
    const now = engine.getValue("[Master]", "crossfader");
    PioneerDDJFLX10.crossPosition = now;
    const starts = PioneerDDJFLX10.crossStarts;
    if (!engine.getValue("[Mixer]", "crossfader_enabled") || engine.getValue("[AutoDJ]", "enabled")) {
        PioneerDDJFLX10.crossStarts = {};
        return;
    }
    const reverse = engine.getValue("[Mixer Profile]", "xFaderReverse");
    PioneerDDJFLX10.sideDeck.forEach(function(index) {
        const group = PioneerDDJFLX10.decks[index];
        const assign = engine.getValue(group, "orientation");
        const edge = (1 - assign) * (reverse ? -1 : 1);
        if (assign === 1 || !engine.getValue(group, "track_loaded")) {
            delete starts[group];
        } else if (before === edge && now !== edge && !engine.getValue(group, "play")) {
            engine.setValue(group, "play", 1);
            starts[group] = edge;
        } else if (now === edge && starts[group] === edge) {
            delete starts[group];
            if (engine.getValue(group, "play")) {
                script.triggerControl(group, "cue_gotoandstop", 80);
            }
        }
    });
};


//
// Tempo sliders
//
// The tempo option in Mixxx's deck preferences determine whether down/up
// increases/decreases the rate. Therefore it must be inverted here so that the
// UI and the control sliders always move in the same direction.
//

PioneerDDJFLX10.tempoSliderMSB = function(channel, control, value, status, group) {
    PioneerDDJFLX10.highResMSB[group].tempoSlider = value;
};

PioneerDDJFLX10.tempoSliderLSB = function(channel, control, value, status, group) {
    const fullValue = (PioneerDDJFLX10.highResMSB[group].tempoSlider << 7) + value;

    engine.setValue(
        group,
        "rate",
        1 - (fullValue / 0x2000)
    );
};

//
// Beat Jump mode
//
PioneerDDJFLX10.jumpUnit = function(group) {
    return PioneerDDJFLX10.jumpPage[group] || (typeof PioneerDDJ1000 === "undefined" ? 1 : 4);
};

PioneerDDJFLX10.beatjumpPadPressed = function(_channel, control, value, _status, group) {
    if (!value || (_status & 0xF0) === 0x80) return;
    const size = PioneerDDJFLX10.jumpUnit(group) * (1 << ((control & 7) >> 1));
    engine.setValue(group, "beatjump_size", size);
    engine.setValue(group, "beatjump", (control & 1) ? size : -size);
};

PioneerDDJFLX10.changeJumpPage = function(factor) {
    return function(_channel, _control, value, _status, group) {
        if (!value || (_status & 0xF0) === 0x80) return;
        if (PioneerDDJFLX10.padFallback[group] === 2) {
            PioneerDDJFLX10.secondaryPage(_channel, factor > 1 ? 0x32 : 0x2A, value, _status, group);
            return;
        }
        const size = PioneerDDJFLX10.jumpUnit(group) * factor;
        if (size < 1 / 16 || size > 16) return;
        PioneerDDJFLX10.jumpPage[group] = size;
        engine.setValue(group, "beatjump_size", size);
        if (typeof PioneerDDJ1000 === "undefined") {
            engine.setValue(group, "pad_jump_page", size < 1 ? 0 : size > 1 ? 2 : 1);
            engine.setValue(group, "pad_tab", 2);
            PioneerDDJFLX10.jumpLights(group);
        }
    };
};
PioneerDDJFLX10.jumpLights = function(group) {
    const size = PioneerDDJFLX10.jumpUnit(group);
    const status = PioneerDDJFLX10.deckStatus(group);
    midi.sendShortMsg(status, 0x26, size > 1 / 16 ? 127 : 0);
    midi.sendShortMsg(status, 0x2E, size < 16 ? 127 : 0);
};
PioneerDDJFLX10.increaseBeatjumpSizes = PioneerDDJFLX10.changeJumpPage(16);
PioneerDDJFLX10.decreaseBeatjumpSizes = PioneerDDJFLX10.changeJumpPage(1 / 16);

//
// Sampler mode
//

// openDJ: each deck's sampler pads play the 8 slots of its sampler page
// (`sampler_page`: 0 slots 1-8, 1 slots 9-16), the same 8 the screen shows.
// The mapping names the rekordbox layout (left pads 1-4 and 9-12, right
// pads 5-8 and 13-16), which only says which pad was pressed; the status
// says which deck.
PioneerDDJFLX10.samplerSlot = function(group, status) {
    const n = parseInt(group.match(script.samplerRegEx)[1]) - 1;
    const pad = n % 4 + (n >= 8 ? 4 : 0);
    const deck = PioneerDDJFLX10.decks[Math.floor(((status & 0x0F) - 7) / 2)];
    const page = engine.getValue(deck, "sampler_page");
    return "[Sampler" + (page * 8 + pad + 1) + "]";
};

// Lights a deck's sampler pads: on for a slot with a sample, blinking while
// it plays.
PioneerDDJFLX10.samplerLights = function(deck) {
    const channel = PioneerDDJFLX10.padStatus(deck);
    const page = engine.getValue(deck, "sampler_page");
    for (let pad = 0; pad < 8; ++pad) {
        const group = "[Sampler" + (page * 8 + pad + 1) + "]";
        PioneerDDJFLX10.stopSamplerBlink(channel, 0x30 + pad);
        if (engine.getValue(group, "play") === 1) {
            PioneerDDJFLX10.startSamplerBlink(channel, 0x30 + pad, group);
        } else {
            const on = engine.getValue(group, "track_loaded") ? 0x7F : 0x00;
            midi.sendShortMsg(channel, 0x30 + pad, on);
            midi.sendShortMsg(channel + 1, 0x30 + pad, on);
        }
    }
};

PioneerDDJFLX10.samplerPlayOutputCallbackFunction = function(_value, _group, _control) {
    PioneerDDJFLX10.decks.forEach(PioneerDDJFLX10.samplerLights);
};

// DDJ-FLX10 MIDI list P13/P14. Page selection belongs to each deck.
PioneerDDJFLX10.page = function(_channel, control, value, _status, group) {
    if (!value || (_status & 0xF0) === 0x80) return;
    const sampler = control === 0x27 || control === 0x2F;
    if (PioneerDDJFLX10.padFallback[group] === (sampler ? 3 : 0)) {
        PioneerDDJFLX10.secondaryPage(_channel, control + 4, value, _status, group);
        return;
    }
    engine.setValue(group, sampler ? "sampler_page" : "hotcue_page", control >= 0x2C ? 1 : 0);
    engine.setValue(group, "pad_tab", sampler ? 3 : 0);
    PioneerDDJFLX10.pageChanged(0, group);
};

PioneerDDJFLX10.cueChanged = function(_value, group) {
    const base = engine.getValue(group, "hotcue_page") ? 8 : 0;
    const status = PioneerDDJFLX10.padStatus(group);
    for (let pad = 0; pad < 8; ++pad) {
        const on = engine.getValue(group, "hotcue_" + (base + pad + 1) + "_status") > 0;
        const light = on ? PioneerDDJFLX10.hotcueColors[pad] : 0;
        midi.sendShortMsg(status, pad, light);
        midi.sendShortMsg(status + 1, pad, light);
    }
};

PioneerDDJFLX10.pageChanged = function(_value, group) {
    const status = PioneerDDJFLX10.deckStatus(group);
    const cues = engine.getValue(group, "hotcue_page");
    const samples = engine.getValue(group, "sampler_page");
    midi.sendShortMsg(status, 0x24, cues ? 127 : 0);
    midi.sendShortMsg(status, 0x2C, cues ? 0 : 127);
    midi.sendShortMsg(status, 0x27, samples ? 127 : 0);
    midi.sendShortMsg(status, 0x2F, samples ? 0 : 127);
    // Explicit page-two pad notes and the original bank of eight both
    // target this deck's selected bank. Keep the internal slicer routing
    // on 08..0F separate from these physical hot-cue inputs.
    PioneerDDJFLX10.routeBankNotes(group);
    PioneerDDJFLX10.cueChanged(0, group);
};

PioneerDDJFLX10.routeBankNotes = function(group) {
    const first = PioneerDDJFLX10.padStatus(group) & 0x0F;
    const cues = engine.getValue(group, "hotcue_page");
    const samples = engine.getValue(group, "sampler_page");
    for (let pad = 0; pad < 8; ++pad) {
        for (let ch = first; ch <= first + 1; ++ch) {
            const id = group + ":" + pad;
            midi.routeNote(ch, 0x08 + pad, cues || PioneerDDJFLX10.heldCues[id] ? pad : 0x08 + pad);
            midi.routeNote(ch, 0x38 + pad, samples || PioneerDDJFLX10.heldSamples[id] ? 0x30 + pad : 0x38 + pad);
        }
    }
};

// Release the original slot even if PAGE changed while the pad was down.
PioneerDDJFLX10.heldCues = {};
PioneerDDJFLX10.heldSamples = {};
PioneerDDJFLX10.hotCue = function(_channel, control, value, status, group) {
    const pad = control & 7;
    const id = group + ":" + pad;
    if ((status & 0xF0) === 0x80) value = 0;
    if (value) {
        if (PioneerDDJFLX10.heldCues[id]) return;
        const n = (engine.getValue(group, "hotcue_page") ? 8 : 0) + pad + 1;
        PioneerDDJFLX10.heldCues[id] = "hotcue_" + n + ((status & 1) ? "_activate" : "_clear");
    }
    const key = PioneerDDJFLX10.heldCues[id];
    if (key) engine.setValue(group, key, value ? 1 : 0);
    if (!value) {
        delete PioneerDDJFLX10.heldCues[id];
        PioneerDDJFLX10.routeBankNotes(group);
    }
};

// openDJ: the pad tab each pad mode button opens on the deck's screen (see
// the deck's `pad_tab` control): tabs 1-4 for the four buttons, 5-8 for the
// same buttons with SHIFT, whatever page is in the tab.
PioneerDDJFLX10.padTabForMode = {
    0x1B: 0, // HOT CUE
    0x1E: 1, // PAD FX1
    0x20: 2, // BEAT JUMP
    0x22: 3, // SAMPLER
    0x69: 4, // KEYBOARD (SHIFT + HOT CUE)
    0x6B: 5, // PAD FX2 (SHIFT + PAD FX1)
    0x6D: 6, // BEAT LOOP (SHIFT + BEAT JUMP)
    0x6F: 7, // KEY SHIFT (SHIFT + SAMPLER)
};

// openDJ: the first pad note of each pad mode, in tab order.
PioneerDDJFLX10.padModeNotes = [0x00, 0x10, 0x20, 0x30, 0x40, 0x50, 0x60, 0x70];

// openDJ: the pad notes that play each pad panel (numbers as for the deck's
// `pad_panel`): its own pad mode's, or for loop rolls notes of their own
// (see the LOOP ROLL controls). Stems share KEYBOARD's notes (keyboardStems).
PioneerDDJFLX10.panelNotes = [0x00, 0x10, 0x20, 0x30, 0x40, 0x60, 0x50, 0x40, 0x70, 0x78, 0x08, 0x18];

// openDJ: the pads follow the screen. Each pad mode's pads play the panel in
// its tab (the deck's `pad_slot_N`), with that panel's lights, whatever it
// is: put STEMS in tab 4 and the SAMPLER button gives stems pads.
PioneerDDJFLX10.routePads = function(group) {
    const first = PioneerDDJFLX10.padStatus(group) & 0x0F;
    const channels = [first, first + 1];
    for (let tab = 0; tab < 8; ++tab) {
        const target = PioneerDDJFLX10.padFallback[group] === tab ? tab + 4 : tab;
        const panel = engine.getValue(group, "pad_slot_" + (target + 1));
        const to = PioneerDDJFLX10.panelNotes[panel];
        for (let pad = 0; pad < 8; ++pad) {
            const from = PioneerDDJFLX10.padModeNotes[tab] + pad;
            channels.forEach(function(channel) {
                const dest = to === undefined ? from : to + pad;
                midi.routeNote(channel, from, dest);
                // P1–P8 add 8 on the second hardware page. Route once to the
                // panel's canonical note so PAGE 2 never hits FREEZE or ROLL.
                // HOT CUE and SAMPLER have their own held-note routing.
                if (typeof PioneerDDJ1000 === "undefined" && tab !== 0 && tab !== 3) {
                    midi.routeNote(channel, from + 8, dest);
                }
            });
        }
    }
    // KEYBOARD's notes play stems while the open tab shows them.
    const open = PioneerDDJFLX10.padTabForMode[PioneerDDJFLX10.padMode[group]];
    const stems = engine.getValue(group, "pad_slot_" + (open + 1)) === 4;
    if (stems !== PioneerDDJFLX10.keyboardStems[group]) {
        PioneerDDJFLX10.keyboardStems[group] = stems;
        if (stems) PioneerDDJFLX10.prepareStems(group);
        PioneerDDJFLX10.keyboardLights(group);
    }
};

PioneerDDJFLX10.padSlotChanged = function(_value, group, _control) {
    PioneerDDJFLX10.routePads(group);
};

// openDJ: the pad mode button last pressed on each deck.
PioneerDDJFLX10.padMode = {"[Channel1]": 0x1B, "[Channel2]": 0x1B, "[Channel3]": 0x1B, "[Channel4]": 0x1B};

// openDJ: KEYBOARD plays the last hot cue pressed at eight pitches, as in
// rekordbox. Pressing KEYBOARD again turns its pads into the stems pads
// (see stemPads), and back.
PioneerDDJFLX10.keyboardStems = {"[Channel1]": false, "[Channel2]": false, "[Channel3]": false, "[Channel4]": false};

// The FLX10's P13/P14 keys send distinct notes in each mode. Keyboard
// and Key Shift expose the two pages around the root note. FR-AZ's
// pitch range is ±6, and the loop engine bottoms out at 1/32 beat.
PioneerDDJFLX10.loopPadBeats = [
    [1/32, 1/32, 1/16, 1/8, 1/4, 1/2, 1, 2],
    [4, 8, 16, 32, 64, 128, 256, 512],
];
PioneerDDJFLX10.pitchPages = [
    [4, 5, 6, 6, 0, 1, 2, 3],
    [-4, -3, -2, -1, -6, -6, -6, -5],
];
PioneerDDJFLX10.pageControl = {4: "pad_keyboard_page", 6: "pad_loop_page", 7: "pad_key_page"};
PioneerDDJFLX10.secondaryPage = function(_channel, control, value, status, group) {
    if (!value || (status & 0xF0) === 0x80) return;
    const tab = (control - 0x24) & 7;
    engine.setValue(group, PioneerDDJFLX10.pageControl[tab], control >= 0x2C ? 1 : 0);
    engine.setValue(group, "pad_tab", tab);
    PioneerDDJFLX10.secondaryLights(group, tab);
};

PioneerDDJFLX10.secondaryLights = function(group, tab) {
    const page = engine.getValue(group, PioneerDDJFLX10.pageControl[tab]);
    const deck = PioneerDDJFLX10.deckStatus(group);
    midi.sendShortMsg(deck, 0x24 + tab, page ? 127 : 0);
    midi.sendShortMsg(deck, 0x2C + tab, page ? 0 : 127);
    if (tab === 6) PioneerDDJFLX10.loopPadLights(0, group);
    else if (tab === 4) PioneerDDJFLX10.keyboardLights(group);
    else PioneerDDJFLX10.keyPadLights(group, false);
};

PioneerDDJFLX10.loopPadLights = function(_value, group) {
    const size = engine.getValue(group, "loop_enabled") ? engine.getValue(group, "beatloop_size") : 0;
    const page = engine.getValue(group, "pad_loop_page");
    const pads = PioneerDDJFLX10.padStatus(group);
    PioneerDDJFLX10.loopPadBeats[page].forEach(function(beats, i) {
        const light = beats === size ? PioneerDDJFLX10.color.orange : 0;
        midi.sendShortMsg(pads, 0x60 + i, light);
        midi.sendShortMsg(pads + 1, 0x60 + i, light);
    });
};

// The audio engine counts both edges even when MIDI arrives faster
// than one audio block. A held pad can't leave an action stuck on.
PioneerDDJFLX10.padTrigger = function(group, key) {
    engine.setValue(group, key, 1);
    engine.setValue(group, key, 0);
};

PioneerDDJFLX10.loopPadPressed = function(_channel, control, value, status, group) {
    if (!value || (status & 0xF0) === 0x80) return;
    const page = engine.getValue(group, "pad_loop_page");
    const beats = PioneerDDJFLX10.loopPadBeats[page][control & 7];
    const current = engine.getValue(group, "beatloop_size");
    if (!engine.getValue(group, "loop_enabled") || current === beats) {
        engine.setValue(group, "beatloop_size", beats);
        PioneerDDJFLX10.padTrigger(group, "beatloop_activate");
    } else if (beats >= 1/16 && beats <= 64) {
        PioneerDDJFLX10.padTrigger(group, "beatloop_" + beats + "_toggle");
    } else {
        // Sizes outside the fixed beatloop_N controls still need to
        // preserve the playing loop's start when switching lengths.
        const halve = beats < 1/16;
        engine.setValue(group, "beatloop_size", halve ? beats * 2 : beats / 2);
        PioneerDDJFLX10.padTrigger(group, halve ? "loop_halve" : "loop_double");
    }
};

PioneerDDJFLX10.keyPadLights = function(group, keyboard) {
    const status = PioneerDDJFLX10.padStatus(group);
    const page = engine.getValue(group, keyboard ? "pad_keyboard_page" : "pad_key_page");
    const select = keyboard && engine.getValue(group, "pad_keyboard_select");
    const focus = engine.getValue(group, "hotcue_focus");
    const pitch = engine.getValue(group, "pitch_adjust");
    const start = keyboard ? 0x40 : 0x70;
    const base = engine.getValue(group, "hotcue_page") ? 8 : 0;
    const colour = keyboard && focus > 0 ? PioneerDDJFLX10.hotcueColors[(focus - 1) & 7] : 127;
    PioneerDDJFLX10.pitchPages[page].forEach(function(shift, i) {
        let light = Math.abs(shift - pitch) < 0.01 ? colour : 0;
        if (select) {
            light = engine.getValue(group, "hotcue_" + (base + i + 1) + "_status")
                ? PioneerDDJFLX10.hotcueColors[i] : 0;
        }
        midi.sendShortMsg(status, start + i, light);
        midi.sendShortMsg(status + 1, start + i, light);
    });
};

PioneerDDJFLX10.keyPad = function(group, pad, keyboard) {
    if (keyboard && engine.getValue(group, "pad_keyboard_select")) {
        const cue = (engine.getValue(group, "hotcue_page") ? 8 : 0) + pad + 1;
        if (!engine.getValue(group, "hotcue_" + cue + "_status")) {
            PioneerDDJFLX10.padTrigger(group, "hotcue_" + cue + "_activate");
        }
        engine.setValue(group, "hotcue_focus", cue);
        engine.setValue(group, "pad_keyboard_select", 0);
        PioneerDDJFLX10.keyPadLights(group, true);
        return;
    }
    const page = engine.getValue(group, keyboard ? "pad_keyboard_page" : "pad_key_page");
    engine.setValue(group, "pitch_adjust", PioneerDDJFLX10.pitchPages[page][pad]);
    if (keyboard) {
        const cue = engine.getValue(group, "hotcue_focus");
        const key = cue > 0 && engine.getValue(group, "hotcue_" + cue + "_status")
            ? "hotcue_" + cue + "_gotoandplay" : "cue_gotoandplay";
        PioneerDDJFLX10.padTrigger(group, key);
    }
};

PioneerDDJFLX10.padFallback = {};
PioneerDDJFLX10.padModeKeyPressed = function(channel, control, value, messageStatus, _group) {
    if (!value || (messageStatus & 0xF0) === 0x80) return;
    const group = PioneerDDJFLX10.decks[channel];
    const status = 0x90 + channel;
    const flx = typeof PioneerDDJ1000 === "undefined";
    const ordinary = PioneerDDJFLX10.padTabForMode[control];
    if (ordinary === undefined) return;
    // The FLX10 normally sends dedicated shifted mode notes. Some MIDI
    // paths forward SHIFT + the ordinary key instead. Only that side's
    // SHIFT may cause the fallback; explicit shifted notes work on their own.
    const fallback = flx && ordinary < 4 && PioneerDDJFLX10.shiftButtonDown[channel];
    PioneerDDJFLX10.padFallback[group] = fallback ? ordinary : -1;
    if (fallback) control = [0x69, 0x6B, 0x6D, 0x6F][ordinary];
    const again = PioneerDDJFLX10.padMode[group] === control;
    const tab = PioneerDDJFLX10.padTabForMode[control];
    if (flx && !again) PioneerDDJFLX10.padFxReset(group);
    PioneerDDJFLX10.padMode[group] = control;
    if (flx && (tab === 1 || tab === 5)) PioneerDDJFLX10.showPadFx(group, tab === 5);
    engine.setValue(group, "pad_tab", tab);
    // KEYBOARD again swaps its tab between keyboard and stems.
    const slot = "pad_slot_" + (tab + 1);
    const panel = engine.getValue(group, slot);
    if (control === 0x69 && again && (panel === 7 || panel === 4)) {
        engine.setValue(group, slot, panel === 7 ? 4 : 7);
    }
    PioneerDDJFLX10.routePads(group);
    if (flx) {
        const select = tab === 4 && !PioneerDDJFLX10.keyboardStems[group];
        engine.setValue(group, "pad_keyboard_select", select ? 1 : 0);
        if (tab in PioneerDDJFLX10.pageControl) PioneerDDJFLX10.secondaryLights(group, tab);
        if (tab === 2) PioneerDDJFLX10.jumpLights(group);
    }
    // P9–P12 use the same notes for MIDI-IN and MIDI-OUT on the FLX10.
    // A delayed release from the previous mode must not relight that key.
    Object.keys(PioneerDDJFLX10.padModeLights).forEach(function(mode) {
        midi.sendShortMsg(status, PioneerDDJFLX10.padModeLights[mode], 0);
    });
    if (!flx && (control === 0x6B || control === 0x6F)) control ^= 4;
    midi.sendShortMsg(status, control, 127);
};

//
// openDJ: KEYBOARD mode
//

// The engine's KEYBOARD_SEMITONES, pad by pad (keyboard_N_activate).
PioneerDDJFLX10.keyboardSemitones = [0, 1, 2, 3, -4, -3, -2, -1];

PioneerDDJFLX10.keyboardPadPressed = function(channel, control, value, status, group) {
    if (PioneerDDJFLX10.keyboardStems[group]) {
        PioneerDDJFLX10.stemMutePadPressed(channel, control, value, status, group);
        return;
    }
    if (typeof PioneerDDJ1000 === "undefined") {
        if (value && (status & 0xF0) !== 0x80) PioneerDDJFLX10.keyPad(group, control & 7, true);
        return;
    }
    const pad = control - PioneerDDJFLX10.stemMutePadsFirstControl + 1;
    engine.setValue(group, "keyboard_" + pad + "_activate", value === 0x7F ? 1 : 0);
};

PioneerDDJFLX10.keyboardPadShiftPressed = function(channel, control, value, status, group) {
    if (PioneerDDJFLX10.keyboardStems[group]) {
        PioneerDDJFLX10.stemMutePadShiftPressed(channel, control, value, status, group);
        return;
    }
    // SHIFT + pad plays its pitch too.
    PioneerDDJFLX10.keyboardPadPressed(channel, control, value, status, group);
};

// Lights the KEYBOARD pads: the stems in stems mode, else the pad of the key
// shift playing.
PioneerDDJFLX10.keyboardLights = function(group) {
    if (PioneerDDJFLX10.keyboardStems[group]) {
        PioneerDDJFLX10.stemCountChanged(0, group, "keyboard");
        return;
    }
    if (typeof PioneerDDJ1000 === "undefined") return PioneerDDJFLX10.keyPadLights(group, true);
    const pitch = engine.getValue(group, "pitch_adjust");
    // openDJ: in the colour of the hot cue the keys play, as on screen.
    const focus = engine.getValue(group, "hotcue_focus");
    const colour = focus >= 1 && focus <= 8
        ? PioneerDDJFLX10.hotcueColors[focus - 1] : PioneerDDJFLX10.color.white;
    for (let i = 0; i < 8; i++) {
        const lit = Math.abs(PioneerDDJFLX10.keyboardSemitones[i] - pitch) < 0.01;
        PioneerDDJFLX10.stemsPadsModesStatus[group].forEach(function(status) {
            midi.sendShortMsg(status, PioneerDDJFLX10.stemMutePadsFirstControl + i, lit ? colour : 0x00);
        });
    }
};

//
// openDJ: PAD FX1 and PAD FX2
//

// P9–P14 in the FLX10 MIDI list. The controller has two hardware pages
// per FX mode. The actual effects are FR-AZ presets, ordered by pad.
PioneerDDJFLX10.padFxBanks = [
    [[1, .6], [2, .7], [3, .2], [3, .8], [4, .7], [6, .7], [5, .7], [1, 1]],
    [[39, .72], [14, .65], [18, .6], [19, .65], [13, .45], [16, .7], [27, .6], [34, .8]],
    [[8, .5], [7, .5], [9, .6], [10, .5], [11, .7], [12, .7], [7, .9], [2, 1]],
    [[36, .5], [17, .6], [26, .6], [35, .65], [38, .55], [37, .6], [30, .7], [31, .7]],
];
PioneerDDJFLX10.padFxPages = {};
PioneerDDJFLX10.padFxHolds = {};
PioneerDDJFLX10.padFxBank = function(group, second) {
    return (second ? 2 : 0) + (PioneerDDJFLX10.padFxPages[group + (second ? 2 : 1)] || 0);
};

// Colour both MIDI channels so the lights stay on across SHIFT changes.
// The host mirrors these notes to their PAGE 2 counterparts via routeNote.
PioneerDDJFLX10.padFxLights = function(group, bank, mask) {
    const status = PioneerDDJFLX10.padStatus(group);
    const start = bank < 2 ? 0x10 : 0x50;
    const colour = [9, 21, 61, 37][bank];
    for (let i = 0; i < 8; ++i) {
        const light = (mask & (1 << i)) ? 127 : colour;
        midi.sendShortMsg(status, start + i, light);
        midi.sendShortMsg(status + 1, start + i, light);
    }
};

PioneerDDJFLX10.padFxReset = function(group) {
    const holds = PioneerDDJFLX10.padFxHolds[group] || [];
    PioneerDDJFLX10.padFxHolds[group] = [];
    holds.forEach(function(hold) {
        if (hold) engine.setValue(hold.slot, "enabled", 0);
    });
    engine.setValue(group, "pad_fx_touch", 0);
    engine.setValue(group, "pad_fx_held", 0);
    if (holds.length) {
        PioneerDDJFLX10.padFxLights(group, engine.getValue(group, "pad_fx_bank"), 0);
    }
};

PioneerDDJFLX10.padFxTrackChanged = function(_value, group) {
    PioneerDDJFLX10.padFxReset(group);
};

PioneerDDJFLX10.showPadFx = function(group, second) {
    const bank = PioneerDDJFLX10.padFxBank(group, second);
    const prev = second ? 0x29 : 0x25;
    const status = PioneerDDJFLX10.deckStatus(group);
    if (bank !== engine.getValue(group, "pad_fx_bank")) {
        PioneerDDJFLX10.padFxReset(group);
        engine.setValue(group, "pad_fx_bank", bank);
    }
    midi.sendShortMsg(status, prev, (bank & 1) ? 127 : 0);
    midi.sendShortMsg(status, prev + 8, (bank & 1) ? 0 : 127);
    PioneerDDJFLX10.padFxLights(group, bank, engine.getValue(group, "pad_fx_held"));
};

PioneerDDJFLX10.padFxPage = function(channel, control, value, status, group) {
    if (!value || (status & 0xF0) === 0x80) return;
    const second = control === 0x29 || control === 0x31 || PioneerDDJFLX10.padFallback[group] === 1;
    PioneerDDJFLX10.padFxPages[group + (second ? 2 : 1)] = control >= 0x2C ? 1 : 0;
    const mode = second ? 0x6B : 0x1E;
    if (PioneerDDJFLX10.padMode[group] !== mode) {
        PioneerDDJFLX10.padModeKeyPressed(channel, mode, value, status, group);
    } else {
        PioneerDDJFLX10.showPadFx(group, second);
        engine.setValue(group, "pad_tab", second ? 5 : 1);
    }
};

PioneerDDJFLX10.publishPadFx = function(group) {
    const holds = PioneerDDJFLX10.padFxHolds[group] || [];
    let mask = 0;
    holds.forEach(function(hold, i) { if (hold) mask |= 1 << i; });
    engine.setValue(group, "pad_fx_held", mask);
    PioneerDDJFLX10.padFxLights(group, engine.getValue(group, "pad_fx_bank"), mask);
};

// Loading a new track can disable all slots without changing track_loaded.
PioneerDDJFLX10.padFxSlotOff = function(group, slot) {
    const holds = PioneerDDJFLX10.padFxHolds[group] || [];
    holds.forEach(function(hold, i) {
        if (!hold || hold.slot !== slot || engine.getValue(slot, "enabled")) return;
        holds[i] = null;
        if (hold.touch) engine.setValue(group, "pad_fx_touch", 0);
        PioneerDDJFLX10.publishPadFx(group);
    });
};

// The phone sends one held pad at a time, encoded 1–32, or 0 on release.
// MIDI and touch share the same effect if both hold one physical pad.
PioneerDDJFLX10.padFxTouch = function(value, group) {
    const bank = engine.getValue(group, "pad_fx_bank");
    const start = bank < 2 ? 0x10 : 0x50;
    const active = PioneerDDJFLX10.padMode[group] === (bank < 2 ? 0x1E : 0x6B);
    const code = value - 1;
    const valid = active && value >= 1 && value <= 32 && (code >> 3) === bank;
    const holds = PioneerDDJFLX10.padFxHolds[group] || [];
    holds.forEach(function(hold, pad) {
        if (hold && hold.touch && (!valid || (code & 7) !== pad)) {
            PioneerDDJFLX10.padFxPressed(0, start + pad, 0, 0x90, group, true);
        }
    });
    if (valid) {
        PioneerDDJFLX10.padFxPressed(0, start + (code & 7), 127, 0x90, group, true);
    } else if (value) {
        engine.setValue(group, "pad_fx_touch", 0);
    }
};

// Each occupied pad owns one of three slots until its last holder lets go,
// even when SHIFT changes the incoming MIDI channel.
PioneerDDJFLX10.padFxPressed = function(_channel, control, value, status, group, touch) {
    const pad = control & 7;
    const second = control >= 0x50;
    const bank = PioneerDDJFLX10.padFxBank(group, second);
    const pressed = value > 0 && (status & 0xF0) !== 0x80;
    const deck = PioneerDDJFLX10.deckIndex(group) + 1;
    const rack = "[EffectRack1_EffectUnit" + (deck + 5);
    const unit = rack + "]";
    const ddj1000 = typeof PioneerDDJ1000 !== "undefined";
    if (!ddj1000 && bank !== engine.getValue(group, "pad_fx_bank")) {
        if (!pressed) return;
        PioneerDDJFLX10.showPadFx(group, second);
        engine.setValue(group, "pad_tab", second ? 5 : 1);
    }
    const holds = PioneerDDJFLX10.padFxHolds[group] || [];
    const owner = touch ? "touch" : "midi";
    if (pressed) {
        if (holds[pad]) {
            holds[pad][owner] = true;
            return;
        }
        let slot;
        for (let i = 1; i <= 3; ++i) {
            const candidate = rack + "_Effect" + i + "]";
            if (!engine.getValue(candidate, "enabled") &&
                    !holds.some(function(h) { return h && h.slot === candidate; })) {
                slot = candidate;
                break;
            }
        }
        if (!slot) return;
        holds[pad] = {slot: slot, midi: !touch, touch: !!touch};
        PioneerDDJFLX10.padFxHolds[group] = holds;
        const fx = PioneerDDJFLX10.padFxBanks[bank][pad];
        engine.setValue(slot, "loaded_effect", fx[0]);
        engine.setValue(slot, "meta", fx[1]);
        engine.setValue(unit, "mix", 1);
        engine.setValue(unit, "enabled", 1);
        engine.setValue(unit, "group_" + group + "_enable", 1);
        engine.setValue(slot, "enabled", 1);
    } else {
        const hold = holds[pad];
        if (!hold || !hold[owner]) return;
        hold[owner] = false;
        if (hold.midi || hold.touch) return;
        holds[pad] = null;
        engine.setValue(hold.slot, "enabled", 0);
    }
    if (ddj1000) {
        midi.sendShortMsg(status, control, pressed ? 127 : 0);
        return;
    }
    PioneerDDJFLX10.publishPadFx(group);
};

PioneerDDJFLX10.samplerPadPressed = function(_channel, control, value, status, mapped) {
    const deck = PioneerDDJFLX10.decks[Math.floor(((status & 15) - 7) / 2)];
    const id = deck + ":" + (control & 7);
    if ((status & 0xF0) === 0x80) value = 0;
    if (value) {
        if (PioneerDDJFLX10.heldSamples[id]) return;
        const group = PioneerDDJFLX10.samplerSlot(mapped, status);
        const loaded = engine.getValue(group, "track_loaded");
        const key = (status & 1)
            ? (loaded ? "cue_gotoandplay" : "LoadSelectedTrack")
            : (engine.getValue(group, "play") ? "cue_gotoandstop" : null);
        if (key) PioneerDDJFLX10.heldSamples[id] = {group: group, key: key};
    }
    const held = PioneerDDJFLX10.heldSamples[id];
    if (held) engine.setValue(held.group, held.key, value);
    if (!value) {
        delete PioneerDDJFLX10.heldSamples[id];
        if (typeof PioneerDDJ1000 === "undefined") PioneerDDJFLX10.routeBankNotes(deck);
    }
};
PioneerDDJFLX10.samplerPadShiftPressed = PioneerDDJFLX10.samplerPadPressed;

PioneerDDJFLX10.startSamplerBlink = function(channel, control, group) {
    let val = 0x7f;

    PioneerDDJFLX10.stopSamplerBlink(channel, control);
    PioneerDDJFLX10.timers[channel][control] = engine.beginTimer(250, () => {
        val = 0x7f - val;

        // blink the appropriate pad
        midi.sendShortMsg(channel, control, val);
        // also blink the pad while SHIFT is pressed
        midi.sendShortMsg((channel+1), control, val);

        const isPlaying = engine.getValue(group, "play") === 1;

        if (!isPlaying) {
            // kill timer
            PioneerDDJFLX10.stopSamplerBlink(channel, control);
            // set the pad LED to ON
            midi.sendShortMsg(channel, control, 0x7f);
            // set the pad LED to ON while SHIFT is pressed
            midi.sendShortMsg((channel+1), control, 0x7f);
        }
    });
};

PioneerDDJFLX10.stopSamplerBlink = function(channel, control) {
    PioneerDDJFLX10.timers[channel] = PioneerDDJFLX10.timers[channel] || {};

    if (PioneerDDJFLX10.timers[channel][control] !== undefined) {
        engine.stopTimer(PioneerDDJFLX10.timers[channel][control]);
        PioneerDDJFLX10.timers[channel][control] = undefined;
    }
};


PioneerDDJFLX10.toggleQuantize = function(_channel, _control, value, _status, group) {
    if (value) {
        script.toggleControl(group, "quantize");
    }
};

PioneerDDJFLX10.quickJumpForward = function(_channel, _control, value, _status, group) {
    if (value) {
        engine.setValue(group, "beatjump", (typeof PioneerDDJ1000 === "undefined" ? PioneerDDJFLX10.quickJumpSize : 32));
    }
};

PioneerDDJFLX10.quickJumpBack = function(_channel, _control, value, _status, group) {
    if (value) {
        engine.setValue(group, "beatjump", -(typeof PioneerDDJ1000 === "undefined" ? PioneerDDJFLX10.quickJumpSize : 32));
    }
};

//
// Stems mode
//

// On the tablet stem_count describes the allocated channels. Only
// stem_ready says whether the current playhead has usable samples.
PioneerDDJFLX10.tabletStems = function() {
    return engine.getValue("[Master]", "tablet_stems") > 0;
};
PioneerDDJFLX10.availableStems = function(group) {
    if (PioneerDDJFLX10.tabletStems() && !engine.getValue(group, "stem_ready")) return 0;
    return engine.getValue(group, "stem_count");
};
PioneerDDJFLX10.prepareStems = function(group, trackChanged) {
    if (!PioneerDDJFLX10.tabletStems() || PioneerDDJFLX10.availableStems(group) >= 4) return true;
    // A busy flag can still refer to the outgoing track until the next UI tick.
    if ((trackChanged || !engine.getValue(group, "stem_busy")) && !engine.getValue(group, "prepare_stems")) {
        engine.setValue(group, "prepare_stems", 1);
    }
    return false;
};
PioneerDDJFLX10.stemTrackLoaded = function(loaded, group) {
    if (loaded && (PioneerDDJFLX10.keyboardStems[group] || engine.getValue(group, "flx10_part_iso"))) {
        PioneerDDJFLX10.prepareStems(group, true);
    }
};

// openDJ: the stems pads, laid out as on screen (VirtualDJ's): Vocal,
// Instru, Bass, Acapella on top; Drums, HiHat, Stems FX, Instrumental below.
// A number from 1 is the stem ([ChannelN_StemM]: 1 kick, 2 bass, 3
// instruments, 4 vocals, 5 hi-hats); 0 is Acapella, -1 Instrumental and -2
// Stems FX. Match the FLX4 mapping and the tablet's Stems FX layer.
PioneerDDJFLX10.stemPads = [4, 3, 2, 0, 1, 5, -2, -1];

PioneerDDJFLX10.stemGroup = function(group, stem) {
    return `[${group.substring(1, group.length-1)}_Stem${stem}]`;
};

// Whether each of the deck's stems plays (index 1 to 5); a stem the track
// doesn't have counts as playing.
PioneerDDJFLX10.stemsOn = function(group) {
    const count = engine.getValue(group, "stem_count");
    const on = [false];
    for (let stem = 1; stem <= 5; stem++) {
        on.push(stem > count || engine.getValue(PioneerDDJFLX10.stemGroup(group, stem), "mute") <= 0.5);
    }
    if (count >= 5 && !on[1]) on[5] = false;
    return on;
};

// Whether the pad for `kind` (see stemPads) is lit.
PioneerDDJFLX10.stemPadLit = function(group, kind) {
    const count = PioneerDDJFLX10.availableStems(group);
    if (count < 4) {
        return false;
    }
    const on = PioneerDDJFLX10.stemsOn(group);
    const others = [1, 2, 3, 5].filter(function(s) { return s <= count; });
    if (kind > 0) {
        return kind <= count && on[kind];
    } else if (kind === 0) {
        return on[4] && others.every(function(s) { return !on[s]; });
    } else if (kind === -1) {
        return !on[4] && others.every(function(s) { return on[s]; });
    } else if (kind === -2) {
        return engine.getValue(group, "stem_fx_mode") > 0;
    }
    return false;
};

PioneerDDJFLX10.stemFxGroup = function(group, stem) {
    return `[QuickEffectRack1_[${group.substring(1, group.length-1)}_Stem${stem}]]`;
};

// Echoes a stem out (sent into the stem effect and muted) or, with `out`
// false, brings it back dry. A stem already silent stays as it is.
PioneerDDJFLX10.echoStem = function(group, stem, out) {
    const stemGroup = PioneerDDJFLX10.stemGroup(group, stem);
    const fxGroup = PioneerDDJFLX10.stemFxGroup(group, stem);
    if (!out) {
        engine.setValue(stemGroup, "mute", 0);
        engine.setValue(fxGroup, "enabled", 0);
    } else if (engine.getValue(stemGroup, "mute") <= 0.5) {
        engine.setValue(fxGroup, "enabled", 1);
        engine.setValue(stemGroup, "mute", 1);
    }
};

// Outside the Stems FX layer the pads cut and bring back stems dry.
PioneerDDJFLX10.clearStemFx = function(group) {
    for (let stem = 1; stem <= 5; stem++) {
        engine.setValue(PioneerDDJFLX10.stemFxGroup(group, stem), "enabled", 0);
    }
};

// Mutes or unmutes the vocals and the rest.
PioneerDDJFLX10.setStems = function(group, vocals, rest) {
    const echo = engine.getValue(group, "stem_fx_mode") > 0;
    const count = engine.getValue(group, "stem_count");
    for (let stem = 1; stem <= 5; stem++) {
        const on = stem === 4 ? vocals : rest;
        if (echo) {
            if (stem <= count) {
                PioneerDDJFLX10.echoStem(group, stem, !on);
            }
        } else {
            engine.setValue(PioneerDDJFLX10.stemGroup(group, stem), "mute", on ? 0 : 1);
        }
    }
    if (!echo) {
        PioneerDDJFLX10.clearStemFx(group);
    }
};

PioneerDDJFLX10.stemMutePadPressed = function(_channel, control, value, _status, group) {
    if (value !== 0x7f || !PioneerDDJFLX10.prepareStems(group)) {
        return;
    }
    let kind = PioneerDDJFLX10.stemPads[control - PioneerDDJFLX10.stemMutePadsFirstControl];
    const count = engine.getValue(group, "stem_count");
    if (count < 4 || kind === undefined || kind > count) {
        return;
    }
    if (kind > 0) {
        // Restore the kit before adjusting its upper band. Otherwise
        // toggling the hi-hat pad under a drum mute is inaudible.
        if (kind === 5 && !PioneerDDJFLX10.stemPadLit(group, 1)) kind = 1;
        const stemGroup = PioneerDDJFLX10.stemGroup(group, kind);
        const playing = engine.getValue(stemGroup, "mute") <= 0.5;
        if (kind === 1 && !playing && count >= 5) {
            PioneerDDJFLX10.echoStem(group, 5, false);
        }
        if (engine.getValue(group, "stem_fx_mode") > 0) {
            PioneerDDJFLX10.echoStem(group, kind, playing);
        } else {
            engine.setValue(stemGroup, "mute", playing ? 1 : 0);
            engine.setValue(PioneerDDJFLX10.stemFxGroup(group, kind), "enabled", 0);
        }
    } else if (kind === -2) {
        engine.setValue(group, "stem_fx_mode", engine.getValue(group, "stem_fx_mode") > 0 ? 0 : 1);
    } else if (kind === 0) {
        PioneerDDJFLX10.setStems(group, true, PioneerDDJFLX10.stemPadLit(group, 0));
    } else if (kind === -1) {
        PioneerDDJFLX10.setStems(group, PioneerDDJFLX10.stemPadLit(group, -1), true);
    }
};

// SHIFT + a stem's pad plays that stem alone.
PioneerDDJFLX10.stemMutePadShiftPressed = function(_channel, control, value, _status, group) {
    if (value !== 0x7f || !PioneerDDJFLX10.prepareStems(group)) {
        return;
    }
    const kind = PioneerDDJFLX10.stemPads[control - PioneerDDJFLX10.stemMutePadsFirstControl];
    const count = engine.getValue(group, "stem_count");
    if (count < 4 || kind === undefined || kind <= 0 || kind > count) {
        PioneerDDJFLX10.stemMutePadPressed(_channel, control, value, _status, group);
        return;
    }
    // Both drum pads solo the kit on iPad. Muting stem 1 would also
    // silence stem 5, leaving no sound for SHIFT + HiHat.
    const kit = (kind === 1 && PioneerDDJFLX10.tabletStems()) || kind === 5;
    for (let stem = 1; stem <= count; stem++) {
        const solo = kit ? (stem === 1 || stem === 5) : stem === kind;
        engine.setValue(PioneerDDJFLX10.stemGroup(group, stem), "mute", solo ? 0 : 1);
        engine.setValue(PioneerDDJFLX10.stemFxGroup(group, stem), "enabled", 0);
    }
};

PioneerDDJFLX10.stemCountChanged = function(_value, group, _control) {
    const channel = group.match(/\[Channel\d+/)[0] + "]";
    if (_control === "stem_count" && !_value && PioneerDDJFLX10.tabletStems()) {
        PioneerDDJFLX10.stemTrackLoaded(engine.getValue(channel, "track_loaded"), channel);
    }
    PioneerDDJFLX10.activePartLights(channel);
    if (!PioneerDDJFLX10.keyboardStems[channel]) {
        return;
    }
    for (let pad = 0; pad < 8; pad++) {
        const lit = PioneerDDJFLX10.stemPadLit(channel, PioneerDDJFLX10.stemPads[pad]);
        const colour = PioneerDDJFLX10.stemPadColors[pad];
        PioneerDDJFLX10.stemsPadsModesStatus[channel].forEach(function(status) {
            midi.sendShortMsg(status, PioneerDDJFLX10.stemMutePadsFirstControl + pad, lit ? colour : 0x00);
        });
    }
};

PioneerDDJFLX10.stemMuteChanged = PioneerDDJFLX10.stemCountChanged;

//
// Pitch Shift mode
//

PioneerDDJFLX10.pitchAdjusted = function(_value, group, _control) {
    // openDJ: the KEYBOARD pads show the key shift too.
    PioneerDDJFLX10.keyboardLights(group);
    if (typeof PioneerDDJ1000 === "undefined") return PioneerDDJFLX10.keyPadLights(group, false);
    const pitchAdjust = Math.round(engine.getValue(group, "pitch_adjust"));
    let lights = 0b00000000;

    if (pitchAdjust === 0) {
        lights = 0b10000001;
    } else if (pitchAdjust === 1) {
        lights = 0b01000000;
    } else if (pitchAdjust === 2) {
        lights = 0b00100000;
    } else if (pitchAdjust === 3) {
        lights = 0b00010000;
    } else if (pitchAdjust === 4) {
        lights = 0b10010000;
    } else if (pitchAdjust === 5) {
        lights = 0b01010000;
    } else if (pitchAdjust === 6) {
        lights = 0b00110000;
    } else if (pitchAdjust === 7) {
        lights = 0b10110000;
    } else if (pitchAdjust === 8) {
        lights = 0b01110000;
    } else if (pitchAdjust > 8) {
        lights = 0b11110000;
    } else if (pitchAdjust === -1) {
        lights = 0b00000010;
    } else if (pitchAdjust === -2) {
        lights = 0b00000100;
    } else if (pitchAdjust === -3) {
        lights = 0b00001000;
    } else if (pitchAdjust === -4) {
        lights = 0b00001001;
    } else if (pitchAdjust === -5) {
        lights = 0b00001010;
    } else if (pitchAdjust === -6) {
        lights = 0b00001100;
    } else if (pitchAdjust === -7) {
        lights = 0b00001101;
    } else if (pitchAdjust === -8) {
        lights = 0b00001110;
    } else if (pitchAdjust < -8) {
        lights = 0b00001111;
    } else {
        lights = 0b11111111;
    }

    for (let i=0; i<8; i++) {
        let code = 0x00;
        const pad = 0b10000000 >>> i;

        if (lights & pad) {
            code = 0x7f;
        } else {
            code = 0x00;
        }

        PioneerDDJFLX10.pitchPadsModesStatus[group].forEach(
            (padMode) => midi.sendShortMsg(
                padMode,
                PioneerDDJFLX10.pitchPadsFirstControl + i,
                code,
            )
        );
    }
};

PioneerDDJFLX10.pitchPadPressed = function(_channel, control, value, _status, group) {
    if (typeof PioneerDDJ1000 === "undefined") {
        if (value && (_status & 0xF0) !== 0x80) PioneerDDJFLX10.keyPad(group, control & 7, false);
        return;
    }
    if (value !== 0x7f) {
        return;
    }

    const pad = control - this.pitchPadsFirstControl;
    let pitch = 0;

    if (pad === 0) {
        pitch = 0;
    } else if (pad === 1) {
        pitch = 1;
    } else if (pad === 2) {
        pitch = 2;
    } else if (pad === 3) {
        pitch = 3;
    } else if (pad === 4) {
        pitch = -3;
    } else if (pad === 5) {
        pitch = -2;
    } else if (pad === 6) {
        pitch = -1;
    } else if (pad === 7) {
        pitch = 0;
    }

    engine.setValue(group, "pitch_adjust", pitch);
};

PioneerDDJFLX10.pitchPadShiftPressed = function(_channel, control, value, _status, group) {
    if (typeof PioneerDDJ1000 === "undefined") {
        if (value && (_status & 0xF0) !== 0x80) PioneerDDJFLX10.keyPad(group, control & 7, false);
        return;
    }
    if (value !== 0x7f) {
        return;
    }

    const pad = control - this.pitchPadsFirstControl;

    let currentPitch = engine.getValue(group, "pitch_adjust");

    if (pad === 0) {
        currentPitch += 1;
    } else if (pad === 1) {
        currentPitch += 2;
    } else if (pad === 2) {
        currentPitch += 3;
    } else if (pad === 3) {
        currentPitch += 4;
    } else if (pad === 4) {
        currentPitch += -4;
    } else if (pad === 5) {
        currentPitch += -3;
    } else if (pad === 6) {
        currentPitch += -2;
    } else if (pad === 7) {
        currentPitch += -1;
    }

    engine.setValue(group, "pitch_adjust", currentPitch);
};


//
// Shutdown
//

PioneerDDJFLX10.shutdown = function() {
    engine.stopTimer(PioneerDDJFLX10.jogDisplayTimer);
    if (PioneerDDJFLX10.screenKeepalive) {
        engine.stopTimer(PioneerDDJFLX10.screenKeepalive);
        PioneerDDJFLX10.screenKeepalive = 0;
        engine.setValue(PioneerDDJFLX10.screens, "gate", 0);
    }

    PioneerDDJFLX10.decks.forEach(function(group, i) {
        const status = PioneerDDJFLX10.deckStatus(group);
        const pads = PioneerDDJFLX10.padStatus(group);

        if (typeof PioneerDDJ1000 === "undefined") {
            PioneerDDJFLX10.slipReverse(i, 0x15, 0, status, group);
            PioneerDDJFLX10.padFxReset(group);
            engine.setValue(group, "flx10_part_iso", 0);
            midi.sendShortMsg(status, 0x39, 0);
            midi.sendShortMsg(status, 0x26, 0);
            midi.sendShortMsg(status, 0x2E, 0);
        }
        // reset vumeter and jog display
        midi.sendShortMsg(0xB0 + i, 0x02, 0x00);
        midi.sendShortMsg(0xBF, 0x09 + i, 0x00);
        midi.sendShortMsg(0x9F, 0x5D + i, 0x7F);

        // turn off all pad LEDs
        for (let pad = 0; pad <= 0x7F; ++pad) {
            midi.sendShortMsg(pads, pad, 0x00);
            midi.sendShortMsg(pads + 1, pad, 0x00);
        }

        // turn off loop in and out lights and reloop lights
        PioneerDDJFLX10.setLoopButtonLights(status, 0x00);
        PioneerDDJFLX10.setReloopLight(status, 0x00);
    });
    midi.sendShortMsg(0x96, 0x00, 0x00);
};
