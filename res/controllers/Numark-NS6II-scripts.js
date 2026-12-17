/*

TODO:
Maybe indicate current loop-/jumpsize by coloring the pads in a gradient?

Reverse Engineering notes (likely interesting for other Numark Mixtrack-like controllers):
  Platter: 1000 steps/revolution
  14bit-precision elements: search strips, pitch
  (CC: 0x06 setup display controls)
  CC: 0x0E set fine pitch of display
  CC: Ox3F set track duration leds
  CC: 0x06 set platter pos led
  CC: 0x75 (val: 0 turn off all leds, !0 turn all on) (LEDs surface)
  CC: 0x7F (val: 0 turn all of, val: !0 turn all elements on) (Display)
  on: 0x09 pitch up led (0: off, 1: dimm, 2: full);
  on: 0x0A pitch down led (sam vals as pitch up);
  on: 0x51 pitch led 0;
  on: 0x0D KeyLock display;
  on: 0x0E pitch range value;
  CC: 0x1F channel VuMeter: 1: off, 1: 1, 21: 2, 41: 3, 61: 4, 81: 5 (clipping)
  CC: 0x7E individual setting of some display elements (solo element)?
  ON: channel=0xF control=0x3C left PC1/PC2 val: 0x00 (lost control), 0x7F, (gained control)
  ON: channel=0xF control=0x3D right PC1/PC2 val: 0x00 (lost control), 0x7F, (gained control)

  Master VUMeters: is set by controller
  PAD_COLORS: color channels (r,g,b) encoded in two bits each to form velocity value (0b0rrbbgg)
  BPM Display:
    Absolute BPM Syx: 0x00,0x20,0x7f,0x01,0x01,0x00,0x00,0x00,0x00,0x00,0x00,0x00
    Least-significant-Nibble of Last 5 bytes are responsible for the display value
    Pitch_percentage_change syx: 0x00,0x20,0x7f,0x01,0x02,0x00,0x00,0x00,0x00,0x00,0x00,0x00
    Pitch_change_ratio: 0.1bpm=10 offset 5 => 100*bpm (so it hits right in the middle)
    Pitch_percentage_change 0%: 0x00,0x20,0x7f,,0xf,0xf,0xf,0xf,0xd,0x5
    set pitch percentage by
    get 2's complement of d: (~d + 1 >>> 0)

  pitch range:
    midi: ["note_on", note=0x0E, velocity=|bpm|] (abs(bpm) = 100bpm=100velocity)
  Time Display:
    Set Current Time Syx: 0x00,0x20,0x7f,0x01,0x04,0x08,0x00,0x00,0x00,0x00,0x00,0x00
    Set Track duration syx: 0x00,0x20,0x7f,0x01,0x03,0x08,0x00,0x00,0x00,0x00,0x00,0x00
    Set Track duration syx: 0x00,0x20,0x7f,0x01,0x03,0x08,0x00,0x04,0x0a,0x07,0x03,0x07
    syx[3] = channel (1-based)
    switch time display: ["note_on",control=0x46,velocity] only 0x00 || 0x7F (0x00 display elapsed)
    Least-significant-Nibble of Last 5 bytes are responsible for the display value
    6bit value increase in sysex = 1ms timer increase on display
*/

// eslint-disable-next-line no-var
var NS6II = {};

// UserSettings
// available rateRanges to cycle through using the Pitch Bend +/- Buttons.
NS6II.RATE_RANGES = [0.04, 0.08, 0.10, 0.16, 0.24, 0.50, 0.90, 1.00,];

// Globals

NS6II.SCRATCH_SETTINGS = Object.freeze({
    alpha: 1/8,
    beta: 0.125/32,
});

NS6II.PAD_COLORS = Object.freeze({
    OFF: 0,
    RED: {FULL: 48, DIMM: 32, DIMMER: 16},
    YELLOW: {FULL: 60, DIMM: 40},
    GREEN: {FULL: 12, DIMM: 8},
    CELESTE: {FULL: 15, DIMM: 10},
    BLUE: {FULL: 3, DIMM: 2},
    PURPLE: {FULL: 59, DIMM: 34},
    PINK: {FULL: 58, DIMM: 37},
    ORANGE: {FULL: 56, DIMM: 36},
    WHITE: {FULL: 63, DIMM: 42},
});


NS6II.SERATO_SYX_PREFIX = [0x00, 0x20, 0x7f];

components.Button.prototype.off = engine.getSetting("useButtonBacklight") ? 0x01 : 0x00;

// Note Off may carry nonzero release velocity; it is never a new press.
components.Button.prototype.isPress = function(_channel, _control, value, status) {
    return (status & 0xF0) !== 0x80 && value > 0;
};

NS6II.physicalSliderPositions = {
    left: 0.5,
    right: 0.5,
};

NS6II.RingBufferView = class {
    constructor(indexable, startIndex = 0) {
        this.indexable = indexable;
        this.index = startIndex;
    }
    advanceBy(n) {
        this.index = script.posMod(this.index + n, this.indexable.length);
        return this.current();
    }
    next() {
        return this.advanceBy(1);
    }
    previous() {
        return this.advanceBy(-1);
    }
    current() {
        return this.indexable[this.index];
    }
};

NS6II.createFilteredSend = function(filter, send) {
    return function(value) {
        if (filter.call(this, value)) {
            send.call(this, value);
        }
    };
};

NS6II.createIdempotentSend = function(send) {
    return NS6II.createFilteredSend(function(value) {
        const v = this._value !== value;
        if (v) {
            this._value = value;
        }
        return v;
    }, send);
};

/**
 * creates an this.isPress guarded input handler
 * @param {(value: number) => void} func callback that is called on ButtonDown
 * @returns {MidiInputHandler} a MIDI handler suitable to be called via a XML <key> binding
 */
NS6II.makeButtonDownInputHandler = function(func) {
    return function(channel, control, value, status, _group) {
        const isPress = this.isPress(channel, control, value, status);
        this.output(isPress);
        if (!isPress) {
            return;
        }
        func.call(this, value);
    };
};


NS6II.Deck = function(channelOffset) {
    const theDeck = this;
    const deckNumber = channelOffset + 1;
    this.group = `[Channel${deckNumber}]`;

    const lr = channelOffset % 2 === 0 ? "left" : "right";
    const sliderPosAccessors = {
        set: function(pos) {
            NS6II.physicalSliderPositions[lr] = pos;
        },
        get: function() {
            return NS6II.physicalSliderPositions[lr];
        }
    };

    // iOS keeps stems on the three buttons and FX on the touch knobs.
    // SLIP selects the waveform, never a modifier for stem mutes.
    const tablet = engine.getValue("[Master]", "tablet_stems") === 1;
    const toggle = key => engine.setValue(theDeck.group, key, !engine.getValue(theDeck.group, key));
    this.slip = new components.Button({
        midi: [0x90 + channelOffset, 0x1F],
        outKey: "stem_mode",
        off: 0,
        input: function(channel, control, value, status) {
            if (this.isPress(channel, control, value, status)) {
                if (this.held || this.timer) {
                    return;
                }
                if (control === 0x04) {
                    this.timer = engine.beginTimer(550, () => {
                        this.timer = undefined;
                        toggle(tablet ? "slip_enabled" : "quantize");
                    }, true);
                } else {
                    this.held = true;
                    this.moved = false;
                }
            } else if (this.timer) {
                engine.stopTimer(this.timer);
                this.timer = undefined;
                toggle(tablet ? "quantize" : "slip_enabled");
            } else if (this.held) {
                this.held = false;
                if (!this.moved) {
                    if (!tablet) {
                        NS6II.EffectUnits[1 + channelOffset % 2].toggleStems(channelOffset);
                    } else if (engine.getValue(theDeck.group, "stem_ready") ||
                               engine.getValue(theDeck.group, "stem_busy")) {
                        toggle("stem_original");
                    } else {
                        engine.setValue(theDeck.group, "stem_original", 0);
                        engine.setValue(theDeck.group, "prepare_stems", 1);
                    }
                    // A dedicated gesture lets the tablet show this deck's
                    // stem controls without opening them on every FX press.
                    if (tablet) {
                        engine.setValue(theDeck.group, "stem_slip", 1);
                    }
                }
            }
        },
        shutdown: function() {
            if (this.timer) {
                engine.stopTimer(this.timer);
            }
            this.send(0);
        },
    });

    // also known as "censor"
    this.bleep = new components.Button({
        midi: [0x90 + channelOffset, 0x10],
        // shift: [0x90+channelOffset,0x0D]
        unshift: function() {
            this.inKey = "reverseroll";
            this.outKey = this.inKey;
            this.type = components.Button.prototype.types.toggle;
        },
        shift: function() {
            this.inKey = "keylock";
            this.outKey = this.inKey;
            this.type = components.Button.prototype.types.toggle;
        },
    });

    const takeoverLEDValues = Object.freeze({
        OFF: 0,
        DIMM: 1,
        FULL: 2,
    });
    const takeoverLEDControls = Object.freeze({
        up: 0x09,
        center: 0x51,
        down: 0x0A,
    });

    const takeoverDistance2Brightness = distance => {
        // src/controllers/softtakeover.cpp
        // SoftTakeover::kDefaultTakeoverThreshold = 3.0 / 128;
        const takeoverThreshold = 3 / 128;
        if (distance > takeoverThreshold && distance < 0.10) {
            return takeoverLEDValues.DIMM;
        } else if (distance >= 0.10) {
            return takeoverLEDValues.FULL;
        } else {
            return takeoverLEDValues.OFF;
        }
    };

    const directionOutValueScale = function(softwareSliderPosition) {
        const normalizedPhysicalSliderPosition = sliderPosAccessors.get()*2 - 1;

        if ((this.midi[1] !== takeoverLEDControls.up) !== (normalizedPhysicalSliderPosition > softwareSliderPosition)) {
            return takeoverLEDValues.OFF;
        }

        const distance = Math.abs(normalizedPhysicalSliderPosition - softwareSliderPosition);
        return takeoverDistance2Brightness(distance);
    };


    this.takeoverLeds = new components.ComponentContainer({
        trigger: function() {
            this.up.trigger();
            this.down.trigger();
        },
        center: new components.Component({
            midi: [0x90 + channelOffset, takeoverLEDControls.center],
            outKey: "rate",
            off: 0x00,
            send: NS6II.createIdempotentSend(components.Component.prototype.send),
            outValueScale: function(value) {
                const distance = Math.abs(value);
                if (distance === 0) {
                    return takeoverLEDValues.FULL;
                } else if (distance < 0.10) {
                    return takeoverLEDValues.DIMM;
                } else {
                    return takeoverLEDValues.OFF;
                }
            }
        }),
        up: new components.Component({
            midi: [0x90 + channelOffset, takeoverLEDControls.up],
            outKey: "rate",
            off: 0x00,
            send: NS6II.createIdempotentSend(components.Component.prototype.send),
            outValueScale: directionOutValueScale,
        }),
        down: new components.Component({
            midi: [0x90 + channelOffset, takeoverLEDControls.down],
            outKey: "rate",
            off: 0x00,
            send: NS6II.createIdempotentSend(components.Component.prototype.send),
            outValueScale: directionOutValueScale,
        }),
    });

    // features 14-bit precision
    this.pitch = new components.Pot({
        midi: [0xB0 + channelOffset, 0x9],
        // LSB: [0x90+channelOffset,0x29]
        group: theDeck.group,
        inKey: "rate",
        invert: true,
        inSetParameter: function(value) {
            sliderPosAccessors.set(value);
            components.Pot.prototype.inSetParameter.call(this, value);
            theDeck.takeoverLeds.trigger();
        },
    });
    // Start from the live range, which the screen can also change. Have the
    // engine adjust the slider to preserve play speed across range changes.
    const stepRange = direction => NS6II.makeButtonDownInputHandler(function() {
        const current = engine.getValue(theDeck.group, "rate_range_set")
            || engine.getValue(theDeck.group, "rateRange");
        const choices = direction > 0 ? NS6II.RATE_RANGES : NS6II.RATE_RANGES.slice().reverse();
        const next = choices.find(range => direction * (range - current) > 0.00001);
        engine.setValue(theDeck.group, "rate_range_set", next || choices[0]);
    });
    this.pitchBendPlus = new components.Button({
        midi: [0x90 + channelOffset, 0x0B],
        // shift: [0x90+channelOffset,0x2B]
        unshift: function() {
            this.inKey = "rate_temp_up";
            this.input = components.Button.prototype.input;
        },
        shift: function() {
            this.input = stepRange(1);
        },
        outConnect: false,
    });
    this.pitchBendMinus = new components.Button({
        midi: [0x90 + channelOffset, 0x0C],
        // shift: [0x90+channelOffset,0x2C]
        unshift: function() {
            this.inKey = "rate_temp_down";
            this.input = components.Button.prototype.input;
        },
        shift: function() {
            this.input = stepRange(-1);
        },
        outConnect: false,
    });
    this.shiftButton = new components.Button({
        midi: [0x90 + channelOffset, 0x20],
        input: function(channelmidi, control, value, status, _group) {
            // Each physical key fans out to two deck layers. Shift its FX
            // unit once, and unshift the shared mixer only on the last release.
            const side = channelOffset % 2;
            const down = this.isPress(channelmidi, control, value, status);
            const action = down ? "shift" : "unshift";
            if (NS6II.shiftHeld[side] !== down) {
                NS6II.shiftHeld[side] = down;
                if (!NS6II.shiftHeld[1 - side]) {
                    NS6II.mixer[action]();
                }
                NS6II.EffectUnits[side + 1][action]();
            }
            theDeck[action]();
        },
    });

    this.sync = new components.Button({
        midi: [0x90 + channelOffset, 0x02],
        outKey: "sync_enabled",
        off: 0,
        sendShifted: true,
        shiftControl: true,
        shiftOffset: 1,
        input: function(channel, control, value, status) {
            if (this.isPress(channel, control, value, status)) {
                // Pause and jog can temporarily suspend phase correction while
                // the deck remains synced. Toggle that live latch, not playback.
                const shifted = control === 0x03 || NS6II.shiftHeld[channelOffset % 2];
                const enable = !shifted && !engine.getValue(theDeck.group, "sync_enabled");
                if (enable) {
                    engine.setValue(theDeck.group, "beatsync", 1);
                }
                engine.setValue(theDeck.group, "sync_enabled", enable ? 1 : 0);
            }
            // Mirror both lamps on press and release, even for Shift + SYNC
            // when the deck was already off.
            this.trigger();
        },
    });

    this.play = new components.PlayButton({
        midi: [0x90 + channelOffset, 0x00],
        unshift: function() {
            this.type = this.types.toggle;
            this.inKey = "play";
        },
        shift: function() {
            this.type = this.types.push;
            this.inKey = "cue_gotoandplay";
        },
    });
    this.cue = new components.CueButton({
        midi: [0x90 + channelOffset, 0x01],
        // shift: [0x90+channelOffset,0x05]
    });

    // midi: [0xB0 + channelOffset, 0x06],
    this.jog = new components.JogWheelBasic({
        deck: deckNumber,
        wheelResolution: 1000, // inherited estimate, needs calibration on the controller
        isPress: components.Button.prototype.isPress,
        alpha: NS6II.SCRATCH_SETTINGS.alpha,
        beta: NS6II.SCRATCH_SETTINGS.beta,
        inputTouch: function(channel, control, value, status, group) {
            if ((theDeck.slip.held || theDeck.isShifted) && this.isPress(channel, control, value, status)) {
                return;
            }
            components.JogWheelBasic.prototype.inputTouch.call(this, channel, control, value, status, group);
        },
        inputWheel: function(channel, control, value, status, group) {
            const steps = this.inValueScale(value);
            if (theDeck.slip.held) {
                theDeck.slip.moved = true;
                if (!engine.getValue(theDeck.group, "bpmlock")) {
                    // Accumulate high-rate ticks until the next engine buffer.
                    const pending = engine.getValue(theDeck.group, "beats_translate_by");
                    engine.setValue(theDeck.group, "beats_translate_by", pending + steps * 1.8 / this.wheelResolution);
                }
            } else if (theDeck.isShifted) {
                engine.setValue(theDeck.group, "jog_search", steps);
            } else {
                components.JogWheelBasic.prototype.inputWheel.call(this, channel, control, value, status, group);
            }
        },
    });

    this.stripSearch = new components.Pot({
        midi: [0xB0 + channelOffset, 0x2B], // input LSB at 0x4B
        softTakeover: false, // A touch strip has no physical fader to pick up.
        group: theDeck.group,
        inKey: "playposition",
        // The strip sends position CC pairs without a touch-up note. A
        // short idle gap ends the gesture. While moving, use the engine's
        // waveform glide and let sync_relock resume phase correction on lift.
        inSetParameter: function(value) {
            if (!engine.getValue(this.group, "play")) {
                this.finish(false);
                engine.setParameter(this.group, this.inKey, value);
                return;
            }
            if (this.timer) {
                engine.stopTimer(this.timer);
            }
            this.target = value;
            engine.setValue(this.group, "scrub_position", value);
            engine.setValue(this.group, "scrub_enable", 1);
            this.timer = engine.beginTimer(100, () => this.finish(true), true);
        },
        finish: function(commit) {
            if (!this.timer) {
                return;
            }
            engine.stopTimer(this.timer);
            this.timer = undefined;
            // A new load clears scrub_enable. Another source may also
            // have replaced our target while the timer was pending.
            if (engine.getValue(this.group, "scrub_enable") &&
                    Math.abs(engine.getValue(this.group, "scrub_position") - this.target) < 1e-6) {
                if (commit && engine.getValue(this.group, "play")) {
                    engine.setParameter(this.group, this.inKey, this.target);
                }
                engine.setValue(this.group, "scrub_enable", 0);
            }
        },
    });
    this.scratch = new components.Button({
        midi: [0x90 + channelOffset, 0x07],
        // shift: [0x90+channelOffset,0x46]
        timerMode: false,
        unshift: function() {
            this.input = function(channelmidi, control, value, status, _group) {
                if (this.isPress(channelmidi, control, value, status)) {
                    theDeck.jog.vinylMode = !theDeck.jog.vinylMode;
                    engine.setValue(theDeck.group, "vinyl_mode", theDeck.jog.vinylMode);
                    this.output(theDeck.jog.vinylMode);
                }
            };
            this.output(theDeck.jog.vinylMode);
        },
        shift: function() {
            this.input = function(channelmidi, control, value, status, _group) {
                if (this.isPress(channelmidi, control, value, status)) {
                    // toggle between time_elapsed/_remaining display mode
                    this.timerMode = !this.timerMode;
                    midi.sendShortMsg(0x90 + channelOffset, 0x46, this.timerMode ? 0x7F : 0x00);
                }
            };
        },
    });

    this.display = new NS6II.Display(channelOffset, this);

    this.padUnit = new NS6II.PadModeContainers.ModeSelector(channelOffset+4, this.group);

    this.reconnectComponents(function(c) {
        if (c.group === undefined) {
            c.group = theDeck.group;
        }
    });
};

NS6II.Deck.prototype = Object.create(components.Deck.prototype);
NS6II.Deck.prototype.constructor = NS6II.Deck;

NS6II.MixerContainer = function() {
    this.channels = [];
    for (let i = 0; i < 4; i++) {
        this.channels[i] = new NS6II.Channel(i);
    }
    this.crossfader = new components.Pot({
        midi: [0xBF, 0x08],
        group: "[Master]",
        inKey: "crossfader",
    });
    this.splitCue = new components.Button({
        // Keep the upstream workaround for inverted split-cue reports
        // during the firmware 1.0.4 status dump after a PC1/PC2 handoff.
        invertNext: function() {
            this._invertNext = true;
            this._timerHandle = engine.beginTimer(200, () => {
                this._invertNext = false;
            }, true);
        },
        _invertNext: false,
        midi: [0x9F, 0x1C],
        group: "[Master]",
        inKey: "headSplit",
        isPress: function(channelmidi, control, value, status) {
            const pressed = components.Button.prototype.isPress.call(this, channelmidi, control, value, status);
            const inverted = this._invertNext;
            this._invertNext = false;
            return inverted ? !pressed : pressed;
        }
    });
    this.crossfaderContour = new components.Pot({
        midi: [0xBF, 0x09],
        input: function(_channelMidi, _control, value, _status, _group) {
            // Smooth, linear, then progressively shorter scratch cut-in.
            const shape = value < 43 ? 0 : value < 85 ? 1 : 2;
            if (shape === 2) {
                engine.setValue("[Mixer Profile]", "xFaderCutIn", 0.001 + (127 - value) * 0.003);
            }
            engine.setValue("[Mixer Profile]", "xFaderShape", shape);
        },
    });
    this.extInputChannel3 = new components.Button({
        midi: [0x9F, 0x57],
        group: "[Channel3]",
        max: 2,
        inKey: "mute"
    });
    this.extInputChannel4 = new components.Button({
        midi: [0x9F, 0x60],
        group: "[Channel4]",
        max: 2,
        inKey: "mute"
    });

    this.browseSection = new NS6II.BrowseSection();
};

NS6II.MixerContainer.prototype = new components.ComponentContainer();

/**
 * Serialize a Number into the controller compatible format used in sysex messages
 * @param {number} number input Integer to be converted
 * @param {boolean} signed specify if the value can be negative.
 * @param {number} precision how many nibbles the resulting buffer should have (depends on the message)
 * @returns {Array<number>} array of length that can be used to build sysex payloads
 */
NS6II.numberToSysex = function(number, signed, precision) {
    const out = Array(precision).fill(0);
    // build 2's complement in case number is negative
    if (number < 0) {
        number = ((~Math.abs(number|0) + 1) >>> 0);
    }
    // split nibbles of number into array
    for (let i = out.length; i; i--) {
        out[i-1] = number & 0xF;
        number = number >> 4;
    }
    // set signed bit in sysex payload
    if (signed) {
        out[0] = (number < 0) ? 0b0111 : 0b1000;
    }
    return out;
};
NS6II.sendSysexMessage = function(channel, location, payload) {
    const msg = [0xF0].concat(NS6II.SERATO_SYX_PREFIX, channel, location, payload, 0xF7);
    midi.sendSysexMsg(msg, msg.length);
};


NS6II.DisplayElement = function(options) {
    components.Component.call(this, options);
};

NS6II.DisplayElement.prototype = new components.Component({
    send: function(payload) {
        if (this.loc !== undefined && this.loc.deck !== undefined && this.loc.control !== undefined) {
            NS6II.sendSysexMessage(this.loc.deck, this.loc.control, payload);
        } else {
            components.Component.prototype.send.call(this, payload);
        }
    },
    shutdown: function() {
        this.output(this.off);
    },
});


NS6II.Display = function(channelOffset) {
    const channel = (channelOffset + 1);
    const deck = `[Channel${channel}]`;

    // optimization so frequently updated controls don't have to poll seldom
    // updated controls each time.
    const deckInfoCache = {
        // seconds
        duration: 0,
        // stored as 1% = 100
        rate: 0,
        rateDir: 1, // 1 or -1 (like the CO)
        trackLoaded: false,
        // stored as rotations per second instead of rpm.
        vinylControlSpeedTypeRatio: 0,
    };

    const vinylControlSpeedTypeConnection = engine.makeConnection(deck, "vinylcontrol_speed_type", function(value) {
        // The engine has no vinylcontrol_speed_type. Default to 33 1/3 RPM.
        deckInfoCache.vinylControlSpeedTypeRatio = (value || 100/3)/60;
    });
    vinylControlSpeedTypeConnection.trigger();

    const rateDirConnection = engine.makeConnection(deck, "rate_dir", function(value) {
        deckInfoCache.rateDir = value;
    });
    rateDirConnection.trigger();

    this.keylockUI = new NS6II.DisplayElement({
        midi: [0x90 + channelOffset, 0x0D],
        outKey: "keylock",
        off: 0x00,
        on: 0x7F,
    });

    this.rateRangeUI = new NS6II.DisplayElement({
        midi: [0x90 + channelOffset, 0x0E],
        outKey: "rateRange",
        off: 0,
        outValueScale: function(value) {
            deckInfoCache.rate = value * 10000;
            return Math.round(value * 100);
        }
    });

    this.bpmUI = new NS6II.DisplayElement({
        loc: {deck: channel, control: 0x01},
        outKey: "bpm",
        off: 0,
        outValueScale: function(value) {
            return NS6II.numberToSysex(value * 100, false, 6);
        },
    });

    this.rateChangePercentageUI = new NS6II.DisplayElement({
        loc: {deck: channel, control: 0x02},
        outKey: "rate",
        outValueScale: function(value) {
            return NS6II.numberToSysex(
                value * deckInfoCache.rate * deckInfoCache.rateDir,
                true,
                6
            );
        },
    });

    this.durationUI = new NS6II.DisplayElement({
        loc: {deck: channel, control: 0x3},
        outKey: "duration",
        outValueScale: function(value) {
            deckInfoCache.duration = value;
            return NS6II.numberToSysex(value*62.5, true, 7);
        },
    });

    this.timeElapsedUI = new NS6II.DisplayElement({
        loc: {deck: channel, control: 0x04},
        outKey: "playposition",
        outValueScale: function(playpos) {
            const elapsedTime = deckInfoCache.duration * playpos;
            return NS6II.numberToSysex(
                elapsedTime*62.5, // arbitrary controller specific scaling factor
                true, // signed int
                7
            );
        },
    });

    this.playPositionRingUI = new NS6II.DisplayElement({
        midi: [0xB0 + channelOffset, 0x3F],
        outKey: "playposition",
        max: 0x7F,
        off: 0x00,
        outValueScale: function(playpos) {
            // check if track is loaded because playpos value is 0.5 when there isn't a track loaded.
            return deckInfoCache.trackLoaded ?
                Math.round(playpos * this.max) :
                this.off;
        },
        send: NS6II.createIdempotentSend(NS6II.DisplayElement.prototype.send),
    });

    this.vinylStickerPositionUI = new NS6II.DisplayElement({
        midi: [0xB0 + channelOffset, 0x06],
        outKey: "playposition",
        max: 0x7F,
        off: 0x00,
        outValueScale: function(playpos) {
            const elapsedTime = deckInfoCache.duration * playpos;
            return script.posMod(elapsedTime * deckInfoCache.vinylControlSpeedTypeRatio, 1) * this.max;
        },
        send: NS6II.createIdempotentSend(NS6II.DisplayElement.prototype.send),
    });

    this.deckLoadedConnection = engine.makeConnection(deck, "track_loaded", function(value) {
        deckInfoCache.trackLoaded = value;
    });
    this.deckLoadedConnection.trigger();

};

NS6II.Display.prototype = new components.ComponentContainer();

NS6II.PadMode = function(channelOffset) {
    components.ComponentContainer.call(this, {});

    this.constructPads = constructPad => {
        this.pads = this.pads.map((_, padIndex) => constructPad(padIndex));
    };
    const makeParameterPressHandler = (control, onButtonDown) =>
        new components.Button({
            midi: [0x90 + channelOffset, control],
            // never outconnect, as these buttons don't have LEDs
            outConnect: false,
            input: function(channelmidi, control, value, status, group) {
                if (this.isPress(channelmidi, control, value, status)) {
                    onButtonDown(channelmidi, control, value, status, group);
                }
            },
        });
    this.assignParameterPressHandlerLeft = onButtonDown => {
        this.parameterLeft = makeParameterPressHandler(0x28, onButtonDown);
    };
    this.assignParameterPressHandlerRight = onButtonDown => {
        this.parameterRight = makeParameterPressHandler(0x29, onButtonDown);
    };
    // this is a workaround for components, forEachComponent only iterates
    // over ownProperties, so these have to constructed by the constructor here
    // instead of being merged by the ComponentContainer constructor
    this.pads = Array(8).fill(undefined);
    const doNothing = () => {};
    this.assignParameterPressHandlerLeft(doNothing);
    this.assignParameterPressHandlerRight(doNothing);
};

NS6II.PadMode.prototype = new components.ComponentContainer();

NS6II.Pad = function(options) {
    components.Button.call(this, options);
};
NS6II.Pad.prototype = new components.Button({
    // grey could be an alternative as well as a backlight color.
    off: engine.getSetting("useButtonBacklight") ? NS6II.PAD_COLORS.RED.DIMMER : NS6II.PAD_COLORS.OFF,
    outConnect: false,
    sendShifted: true,
    shiftControl: true,
    shiftOffset: 8,
});

NS6II.PadModeContainers = {};

NS6II.PadModeContainers.Hotcues = function(channelOffset, group, bank, autoLoop) {
    NS6II.PadMode.call(this, channelOffset);
    this.enter = () => engine.setValue(group, "hotcue_page", bank);
    this.constructPads(i => {
        const cue = "hotcue_" + (1 + i + 8 * bank);
        return new NS6II.Pad({
            midi: [0x90 + channelOffset, 0x14 + i],
            outKey: cue + "_status",
            // A missing hotcue_N_color reads as black. Keep set cues visible.
            on: autoLoop ? NS6II.PAD_COLORS.ORANGE.FULL : NS6II.PAD_COLORS.RED.FULL,
            off: NS6II.PAD_COLORS.OFF,
            input: function(channel, control, value, status) {
                if (!this.isPress(channel, control, value, status)) {
                    if (this.held) {
                        engine.setValue(group, this.held, 0);
                        this.held = undefined;
                    }
                    return;
                }
                const clear = control >= 0x1C;
                const set = engine.getValue(group, cue + "_enabled");
                this.held = cue + (clear ? "_clear" : autoLoop && set ? "_gotoandplay" : "_activate");
                engine.setValue(group, this.held, 1);
                if (autoLoop && !clear) {
                    // Cue handling runs before loop actions in a buffer. A
                    // gotoandplay seek is immediate even with sync enabled.
                    engine.setValue(group, "loop_enabled", 0);
                    engine.setValue(group, "beatloop_activate", 1);
                }
            },
        });
    });
    this.leave = () => this.pads.forEach(pad => pad.input(0, 0, 0, 0x80));
    this.assignParameterPressHandlerLeft(() => {
        engine.setValue(group, this.isShifted ? "pitch_down" : "loop_halve", 1);
    });
    this.assignParameterPressHandlerRight(() => {
        engine.setValue(group, this.isShifted ? "pitch_up" : "loop_double", 1);
    });
};
NS6II.PadModeContainers.Hotcues.prototype = new NS6II.PadMode();

// Release the exact key that was pressed, even if Shift or the active
// pad bank changes before the Note Off arrives.
NS6II.loopInput = (mode, keyFor) => function(channel, control, value, status) {
    if (this.isPress(channel, control, value, status)) {
        if (!this.held) {
            this.held = keyFor.call(this, mode.isShifted || control >= 0x1C);
            if (this.held) {
                engine.setValue(this.group, this.held, 1);
            }
        }
    } else if (this.held) {
        engine.setValue(this.group, this.held, 0);
        this.held = undefined;
    }
};

NS6II.beatLoopPad = (mode, midi, size, shiftedSize, off) => new NS6II.Pad({
    midi: midi,
    size: size,
    shiftedSize: shiftedSize,
    off: off,
    input: NS6II.loopInput(mode, function(shifted) {
        return "beatloop_" + (shifted && this.shiftedSize || this.size) + "_toggle";
    }),
    connect: function() {
        const sizes = this.shiftedSize ? [this.size, this.shiftedSize] : [this.size];
        this.connections = sizes.map(beats =>
            engine.makeConnection(this.group, "beatloop_" + beats + "_enabled", () => this.trigger()));
    },
    // Keep the active length lit on both hardware pages after releasing
    // Shift, including loops resized or started from the screen.
    trigger: function() {
        const active = beats => engine.getValue(this.group, "beatloop_" + beats + "_enabled");
        this.send(active(this.size) || (this.shiftedSize && active(this.shiftedSize)) ?
            NS6II.PAD_COLORS.GREEN.FULL : this.off);
    },
});

NS6II.PadModeContainers.LoopAuto = function(channelOffset) {
    NS6II.PadMode.call(this, channelOffset);
    // AUTO starts at 1/16; keep the ROLL and JUMP preferences independent.
    this.currentBaseLoopSize = _.clamp(Number(engine.getSetting("defaultAutoLoopRootSize")) || -4, -4, -1);
    const size = i => Math.pow(2, this.currentBaseLoopSize + i);
    const shiftedSize = i => i >= 6 && this.currentBaseLoopSize === -4 ? size(i + 2) : undefined;
    this.constructPads(i => NS6II.beatLoopPad(this, [0x90 + channelOffset, 0x14 + i],
        size(i), shiftedSize(i), NS6II.PAD_COLORS.RED.DIMMER));
    this.leave = () => this.pads.forEach(pad => pad.input(0, 0, 0, 0x80));
    const adjust = direction => {
        if (this.isShifted) {
            engine.setValue(this.pads[0].group, "loop_move_loops", direction);
        } else {
            this.currentBaseLoopSize = _.clamp(this.currentBaseLoopSize + direction, -4, -1);
            this.pads.forEach((pad, i) => {
                pad.disconnect();
                pad.size = size(i);
                pad.shiftedSize = shiftedSize(i);
                pad.connect();
                pad.trigger();
            });
        }
    };
    this.assignParameterPressHandlerLeft(() => adjust(-1));
    this.assignParameterPressHandlerRight(() => adjust(1));
};

NS6II.PadModeContainers.LoopAuto.prototype = new NS6II.PadMode();


NS6II.PadModeContainers.BeatJump = function(channelOffset) {

    NS6II.PadMode.call(this, channelOffset);

    const theContainer = this;
    this.currentBaseJumpExponent = Number(engine.getSetting("defaultLoopRootSize")) || 0;

    const changeLoopSize = function(loopSize) {
        theContainer.currentBaseJumpExponent = _.clamp(loopSize, 0, 2);

        const applyToComponent = function(component, key) {
            if (!(component instanceof components.Component)) {
                return;
            }
            component.disconnect();
            component.inKey = key;
            component.outKey = component.inKey;
            component.connect();
            component.trigger();
        };
        for (let i = 0; i < 4; i++) {
            const size = Math.pow(2, theContainer.currentBaseJumpExponent + i);
            applyToComponent(theContainer.pads[i], `beatjump_${size}_forward`);
            applyToComponent(theContainer.pads[i+4], `beatjump_${size}_backward`);
        }
    };

    this.constructPads(i =>
        new NS6II.Pad({
            midi: [0x90 + channelOffset, 0x14 + i],
            on: NS6II.PAD_COLORS.GREEN.FULL,
            off: NS6II.PAD_COLORS.GREEN.DIMM,
            // key is set by changeLoopSize()
        })
    );

    this.assignParameterPressHandlerLeft(() => changeLoopSize(theContainer.currentBaseJumpExponent - 1));
    this.assignParameterPressHandlerRight(() => changeLoopSize(theContainer.currentBaseJumpExponent + 1));
    changeLoopSize(Number(engine.getSetting("defaultLoopRootSize")) || 0);
};

NS6II.PadModeContainers.BeatJump.prototype = new NS6II.PadMode();

NS6II.PadModeContainers.LoopRoll = function(channelOffset) {
    NS6II.PadMode.call(this, channelOffset);
    const theContainer = this;
    this.currentBaseLoopSize = Number(engine.getSetting("defaultLoopRootSize")) || 0;

    const changeLoopSize = function(loopSize) {
        // Keep all eight pads within the engine's 1/16–64 beat range.
        theContainer.pads.forEach(pad => {
            if (pad.inKey && pad.group) {
                pad.inSetValue(0);
            }
        });
        theContainer.currentBaseLoopSize = _.clamp(loopSize, -4, -1);
        let i = 0;
        theContainer.pads.forEach(c => {
            if (c instanceof components.Component) {
                c.disconnect();
                c.inKey = `beatlooproll_${Math.pow(2, theContainer.currentBaseLoopSize + (i++))}_activate`;
                c.outKey = c.inKey;
                c.connect();
                c.trigger();
            }
        });
    };

    this.constructPads(i =>
        new NS6II.Pad({
            midi: [0x90 + channelOffset, 0x14 + i],
            on: NS6II.PAD_COLORS.GREEN.FULL,
            off: NS6II.PAD_COLORS.GREEN.DIMM,
            type: components.Button.prototype.types.push,
            // key is set by changeLoopSize()
        })
    );

    const adjust = direction => {
        if (this.isShifted) {
            engine.setValue(this.pads[0].group, "loop_move_loops", direction);
        } else {
            changeLoopSize(theContainer.currentBaseLoopSize + direction);
        }
    };
    this.assignParameterPressHandlerLeft(() => adjust(-1));
    this.assignParameterPressHandlerRight(() => adjust(1));
    this.leave = () => this.pads.forEach(pad => pad.inSetValue(0));
    changeLoopSize(Number(engine.getSetting("defaultLoopRootSize")) || 0);
};

NS6II.PadModeContainers.LoopRoll.prototype = new NS6II.PadMode();

// Moving slicer and Slicer Loop share the engine's beat grid, transport
// and LEDs. Disengage the held slice when switching pad pages.
NS6II.PadModeContainers.Slicer = function(channelOffset, group, looping) {
    NS6II.PadMode.call(this, channelOffset);
    this.constructPads(i => new NS6II.Pad({
        midi: [0x90 + channelOffset, 0x14 + i],
        inKey: "slicer_" + (i + 1) + "_activate",
        outKey: "slicer_" + (i + 1) + "_status",
        on: NS6II.PAD_COLORS.WHITE.FULL,
        off: looping ? NS6II.PAD_COLORS.PURPLE.DIMM : NS6II.PAD_COLORS.CELESTE.DIMM,
    }));
    this.enter = () => {
        engine.setValue(group, "slicer_loop", looping);
        engine.setValue(group, "slicer_enabled", 1);
    };
    this.leave = () => {
        this.pads.forEach(pad => pad.inSetValue(0));
        engine.setValue(group, "slicer_enabled", 0);
    };
    const adjust = direction => {
        if (this.isShifted) {
            engine.setValue(group, "slicer_beats", direction > 0 ? 8 : 4);
        } else {
            const size = engine.getValue(group, "slicer_repeat");
            engine.setValue(group, "slicer_repeat", _.clamp(size * Math.pow(2, direction), 0.125, 1));
        }
    };
    this.assignParameterPressHandlerLeft(() => adjust(-1));
    this.assignParameterPressHandlerRight(() => adjust(1));
};
NS6II.PadModeContainers.Slicer.prototype = new NS6II.PadMode();

// Slots 9–16 are shared with the second hot cue bank so the existing cue
// store persists saved loops. Never clear or overwrite an ordinary cue here.
NS6II.PadModeContainers.SavedLoops = function(channelOffset, group, bank) {
    NS6II.PadMode.call(this, channelOffset);
    this.constructPads(i => {
        const midi = [0x90 + channelOffset, 0x14 + i];
        if (i >= 6) {
            return NS6II.beatLoopPad(this, midi, i === 6 ? 4 : 8, i === 6 ? 16 : 32,
                NS6II.PAD_COLORS.OFF);
        }
        if (i >= 4) {
            return new NS6II.Pad({
                midi: midi,
                outKey: i === 4 ? "loop_in_pending" : "loop_enabled",
                on: NS6II.PAD_COLORS.GREEN.FULL,
                off: NS6II.PAD_COLORS.OFF,
                input: NS6II.loopInput(this, shifted => {
                    if (!shifted) {
                        return i === 4 ? "loop_in" : "loop_out";
                    }
                    if (i === 4) {
                        return "reloop_toggle";
                    }
                    const start = engine.getValue(group, "loop_start_position");
                    const end = engine.getValue(group, "loop_end_position");
                    if (start < 0 || end <= start) {
                        return;
                    }
                    engine.setValue(group, "saved_loop_start", start);
                    engine.setValue(group, "saved_loop_end", end);
                    return "saved_loop_activate";
                }),
            });
        }
        const prefix = "hotcue_" + (9 + bank * 4 + i);
        return new NS6II.Pad({
            midi: midi,
            // A matching saved loop glows green. Follow both boundaries
            // so resizing or moving a running loop clears its highlight.
            connect: function() {
                this.connections = [prefix + "_enabled", prefix + "_position", prefix + "_endposition",
                    "loop_enabled", "loop_start_position", "loop_end_position"].map(key =>
                    engine.makeConnection(group, key, () => this.trigger()));
            },
            trigger: function() {
                const read = key => engine.getValue(group, key);
                const start = read(prefix + "_position");
                const end = read(prefix + "_endposition");
                const saved = read(prefix + "_enabled") && end > start;
                const active = saved && read("loop_enabled") &&
                    Math.abs(read("loop_start_position") - start) < 0.001 &&
                    Math.abs(read("loop_end_position") - end) < 0.001;
                this.send(active ? NS6II.PAD_COLORS.GREEN.FULL :
                    saved ? NS6II.PAD_COLORS.BLUE.FULL : NS6II.PAD_COLORS.OFF);
            },
            input: function(channel, control, value, status) {
                if (!this.isPress(channel, control, value, status)) {
                    if (this.held) {
                        engine.setValue(group, this.held, 0);
                        this.held = undefined;
                    }
                    return;
                }
                const used = engine.getValue(group, prefix + "_enabled");
                const clear = control >= 0x1C;
                if (used && engine.getValue(group, prefix + "_endposition") <= 0) {
                    return;
                }
                if (!used && (clear || !engine.getValue(group, "loop_enabled"))) {
                    return;
                }
                if (!used) {
                    // The engine would otherwise place a plain cue if the
                    // same loop was already saved in another slot.
                    const start = engine.getValue(group, "loop_start_position");
                    const end = engine.getValue(group, "loop_end_position");
                    for (let slot = 1; slot <= 16; slot++) {
                        const key = "hotcue_" + slot;
                        if (engine.getValue(group, key + "_enabled") &&
                            Math.abs(engine.getValue(group, key + "_position") - start) < 0.001 &&
                            Math.abs(engine.getValue(group, key + "_endposition") - end) < 0.001) {
                            return;
                        }
                    }
                }
                this.held = prefix + (clear ? "_clear" : "_activate");
                engine.setValue(group, this.held, 1);
            },
        });
    });
    this.leave = () => this.pads.forEach(pad => pad.input(0, 0, 0, 0x80));
    this.assignParameterPressHandlerLeft(() => {
        engine.setValue(group, this.isShifted ? "loop_move_loops" : "loop_halve", this.isShifted ? -1 : 1);
    });
    this.assignParameterPressHandlerRight(() => {
        engine.setValue(group, this.isShifted ? "loop_move_loops" : "loop_double", 1);
    });
};
NS6II.PadModeContainers.SavedLoops.prototype = new NS6II.PadMode();

NS6II.PadModeContainers.KeyControl = function(channelOffset) {
    NS6II.PadMode.call(this, channelOffset);
    this.pads[0] = new NS6II.Pad({
        midi: [0x90 + channelOffset, 0x14],
        key: "sync_key",
        on: NS6II.PAD_COLORS.GREEN.FULL,
        off: NS6II.PAD_COLORS.GREEN.DIMM,
    });
    this.pads[1] = new NS6II.Pad({
        midi: [0x90 + channelOffset, 0x15],
        key: "pitch_down",
        on: NS6II.PAD_COLORS.BLUE.FULL,
        off: NS6II.PAD_COLORS.BLUE.DIMM,
    });
    this.pads[2] = new NS6II.Pad({
        midi: [0x90 + channelOffset, 0x16],
        key: "pitch_up",
        on: NS6II.PAD_COLORS.BLUE.FULL,
        off: NS6II.PAD_COLORS.BLUE.DIMM,
    });
    this.pads[3] = new NS6II.Pad({
        midi: [0x90 + channelOffset, 0x17],
        inKey: "reset_key",
        outKey: "pitch_adjust",
        outValueScale: function(pitchAdjust) {
            // reset_key sometimes sets the key to some small non-zero value sometimes (probably floating point rounding errors)
            // so we check with tolerance here.
            const epsilon = 0.001;
            return Math.abs(pitchAdjust) > epsilon ? this.on : this.off;
        },
        on: NS6II.PAD_COLORS.RED.FULL,
        off: NS6II.PAD_COLORS.RED.DIMM,
    });
    for (let i = 4; i < this.pads.length; i++) {
        const target = [-2, -1, 1, 2][i - 4];
        this.pads[i] = new NS6II.Pad({
            midi: [0x90 + channelOffset, 0x14 + i],
            key: "pitch",
            input: NS6II.makeButtonDownInputHandler(function() {
                this.inSetValue(target);
            }),
            outValueScale: function(value) {
                return value === target ? NS6II.PAD_COLORS.BLUE.FULL : NS6II.PAD_COLORS.BLUE.DIMM;
            },
        });
    }
};

NS6II.PadModeContainers.KeyControl.prototype = new NS6II.PadMode();

NS6II.PadModeContainers.Sampler = function(channelOffset, velocity) {
    NS6II.PadMode.call(this, channelOffset);
    const color = velocity ? NS6II.PAD_COLORS.PINK : NS6II.PAD_COLORS.WHITE;
    this.constructPads(i => new NS6II.Pad({
        midi: [0x90 + channelOffset, 0x14 + i],
        group: "[Sampler" + (i + 1) + "]",
        outKey: "play_indicator",
        on: color.FULL,
        off: color.DIMM,
        input: function(channel, control, value, status) {
            const pressed = this.isPress(channel, control, value, status);
            if (!pressed) {
                engine.setValue(this.group, "cue_gotoandplay", 0);
            } else if (control >= 0x1C) {
                engine.setValue(this.group, "cue_gotoandstop", 1);
            } else {
                engine.setParameter(this.group, "volume", velocity ? value / 127 : 1);
                engine.setValue(this.group, "cue_gotoandplay", 1);
            }
        },
    }));
    this.leave = () => this.pads.forEach(pad => engine.setValue(pad.group, "cue_gotoandplay", 0));
};
NS6II.PadModeContainers.Sampler.prototype = new NS6II.PadMode();

NS6II.PadModeContainers.BeatgridSettings = function(channelOffset) {

    NS6II.PadMode.call(this, channelOffset);

    // Same layout as waveform customization in LateNight
    // except pads[4] (bottom left button)

    this.pads[0] = new NS6II.Pad({
        midi: [0x90 + channelOffset, 0x14],
        key: "beats_translate_curpos",
        on: NS6II.PAD_COLORS.RED.FULL,
        off: NS6II.PAD_COLORS.RED.DIMM,
    });
    this.pads[1] = new NS6II.Pad({
        midi: [0x90 + channelOffset, 0x15],
        key: "beats_translate_earlier",
        on: NS6II.PAD_COLORS.ORANGE.FULL,
        off: NS6II.PAD_COLORS.ORANGE.DIMM,
    });
    this.pads[2] = new NS6II.Pad({
        midi: [0x90 + channelOffset, 0x16],
        key: "beats_translate_later",
        on: NS6II.PAD_COLORS.ORANGE.FULL,
        off: NS6II.PAD_COLORS.ORANGE.DIMM,
    });
    this.pads[3] = new NS6II.Pad({
        midi: [0x90 + channelOffset, 0x17],
        key: "beats_downbeat_here",
        on: NS6II.PAD_COLORS.BLUE.FULL,
        off: NS6II.PAD_COLORS.BLUE.DIMM,
    });
    this.pads[4] = new NS6II.Pad({
        midi: [0x90 + channelOffset, 0x18],
        key: "bpm_tap",
        on: NS6II.PAD_COLORS.GREEN.FULL,
        off: NS6II.PAD_COLORS.GREEN.DIMM,
    });
    this.pads[5] = new NS6II.Pad({
        midi: [0x90 + channelOffset, 0x19],
        key: "beats_adjust_faster",
        on: NS6II.PAD_COLORS.YELLOW.FULL,
        off: NS6II.PAD_COLORS.YELLOW.DIMM,
    });
    this.pads[6] = new NS6II.Pad({
        midi: [0x90 + channelOffset, 0x1A],
        key: "beats_adjust_slower",
        on: NS6II.PAD_COLORS.YELLOW.FULL,
        off: NS6II.PAD_COLORS.YELLOW.DIMM,
    });
    this.pads[7] = new NS6II.Pad({
        midi: [0x90 + channelOffset, 0x1B],
        key: "beats_undo_adjustment",
        on: NS6II.PAD_COLORS.BLUE.FULL,
        off: NS6II.PAD_COLORS.BLUE.DIMM,
    });
};

NS6II.PadModeContainers.BeatgridSettings.prototype = new NS6II.PadMode();


NS6II.PadModeContainers.ModeSelector = function(channelOffset, group) {
    const theSelector = this;

    const updateSelectorLeds = () => {
        theSelector.forEachComponent(c => c.trigger());
    };

    const setPads = padInstance => {
        if (padInstance === theSelector.padsContainer) {
            return;
        }
        if (theSelector.padsContainer.leave) {
            theSelector.padsContainer.leave();
        }
        theSelector.padsContainer.forEachComponent(function(component) {
            component.disconnect();
        });
        theSelector.padsContainer = padInstance;
        if (theSelector.isShifted) {
            padInstance.shift();
        } else {
            padInstance.unshift();
        }
        if (padInstance.enter) {
            padInstance.enter();
        }
        updateSelectorLeds();
        theSelector.padsContainer.reconnectComponents(function(c) {
            if (c.group === undefined) {
                c.group = group;
            }
        });
    };

    const makeModeSelectorInputHandler = (control, padInstances) =>
        new components.Button({
            midi: [0x90 + channelOffset, control],
            padInstances: new NS6II.RingBufferView(padInstances),
            input: function(channelmidi, control, value, status, _group) {
                if (!this.isPress(channelmidi, control, value, status)) {
                    return;
                }
                if (this.padInstances.current() === theSelector.padsContainer) {
                    setPads(this.padInstances.next());
                } else {
                    this.padInstances.index = 0;
                    setPads(this.padInstances.current());
                }
            },
            outValueScale: function(active) {
                if (!active) {
                    return this.off;
                }
                switch (this.padInstances.index) {
                case 0: return 0x04; // solid on
                case 1: return 0x02; // blink on/off
                case 2: return 0x03; // blink 3x
                default: return 0x04;
                }
            },
            trigger: function() {
                this.output(this.padInstances.indexable.indexOf(theSelector.padsContainer) !== -1);
            },
        });

    const modes = NS6II.PadModeContainers;
    const startupModeInstance = new modes.Hotcues(channelOffset, group, 0, false);
    this.modeSelectors = new components.ComponentContainer({
        cues: makeModeSelectorInputHandler(0x00, [
            startupModeInstance,
            new modes.Hotcues(channelOffset, group, 0, true),
            new modes.Hotcues(channelOffset, group, 1, false),
        ]),
        auto: makeModeSelectorInputHandler(0x10, [
            new modes.LoopAuto(channelOffset),
            new modes.LoopRoll(channelOffset),
        ]),
        loop: makeModeSelectorInputHandler(0x0E, [
            new modes.SavedLoops(channelOffset, group, 0),
            new modes.SavedLoops(channelOffset, group, 1),
            new modes.KeyControl(channelOffset),
        ]),
        sampler: makeModeSelectorInputHandler(0x0B, [
            new modes.Sampler(channelOffset, false),
            new modes.Sampler(channelOffset, true),
        ]),
        slider: makeModeSelectorInputHandler(0x09, [
            new modes.Slicer(channelOffset, group, false),
            new modes.Slicer(channelOffset, group, true),
            new modes.BeatJump(channelOffset),
            new modes.BeatgridSettings(channelOffset),
        ]),
    });

    this.padsContainer = new NS6II.PadMode(channelOffset);
    setPads(startupModeInstance);
};

NS6II.PadModeContainers.ModeSelector.prototype = new components.ComponentContainer();

NS6II.Channel = function(channelOffset) {
    const theChannel = this;
    const deck = `[Channel${channelOffset+1}]`;
    this.loadTrackIntoDeck = new components.Button({
        midi: [0x9F, 0x02 + channelOffset],
        // midi: [0x90 + channelOffset, 0x17],
        group: deck,
        shift: function() {
            this.inKey = "eject";
            this.outKey = this.inKey;
        },
        unshift: function() {
            this.inKey = "LoadSelectedTrack";
            this.outKey = this.inKey;
        },
    });
    // used to determine whether vumeter on the controller would change
    // so messages get only when that is the case.
    let lastVuLevel = 0;
    this.vuMeterLevelConnection = engine.makeConnection(deck, "vu_meter", value => {
        // check if channel is peaking and increase value so that the peaking led gets lit as well
        // (the vumeter and the peak led are driven by the same control) (values > 81 light up the peakLED as well)

        // convert high res value to 5 LED resolution
        value = Math.floor(value*4) + engine.getValue(deck, "PeakIndicator");
        if (value === lastVuLevel) {
            // return early if vumeter has not changed (on the controller)
            return;
        } else {
            lastVuLevel = value;
        }
        midi.sendShortMsg(0xB0 + channelOffset, 0x1F, value * 20);
    });
    this.preGain = new components.Pot({
        midi: [0xB0 + channelOffset, 0x16],
        softTakeover: false,
        group: deck,
        inKey: "pregain"
    });
    const eqIndices = [0, 1, 2];
    this.eqKnobs = eqIndices.map(i =>
        new components.Pot({
            midi: [0xB0 + channelOffset, 0x17 + i],
            softTakeover: false,
            group: `[EqualizerRack1_${deck}_Effect1]`,
            inKey: `parameter${3-i}`,
        })
    );
    this.eqCaps = eqIndices.map(i =>
        NS6II.Touch([0x90 + channelOffset, 0x17 + i], "[EqualizerRack1_" + deck + "_Effect1]",
            "button_parameter" + (3 - i), () => NS6II.knobCapBehavior.state > 1)
    );
    // Roll length contracts symmetrically toward either filter extreme.
    // Use the specific roll pushes, so this does not change beatloop_size.
    let filterRoll;
    this.stopFilterRoll = () => {
        if (filterRoll) {
            engine.setValue(deck, filterRoll, 0);
            filterRoll = undefined;
        }
    };
    this.filter = new components.Pot({
        midi: [0xB0 + channelOffset, 0x1A],
        softTakeover: false,
        group: `[QuickEffectRack1_${deck}]`,
        inKey: "super1",
        inSetParameter: function(value) {
            components.Pot.prototype.inSetParameter.call(this, value);
            const distance = Math.abs(2 * value - 1);
            const mode = NS6II.filterKnobBehavior.state;
            if (mode === 1 && distance > 0.03) {
                const beats = Math.pow(2, 2 - Math.min(6, Math.floor(distance * 7)));
                const key = "beatlooproll_" + beats + "_activate";
                if (filterRoll !== key) {
                    theChannel.stopFilterRoll();
                    engine.setValue(deck, key, 1);
                    filterRoll = key;
                }
            } else {
                theChannel.stopFilterRoll();
            }
            if (mode === 2) {
                // Only drive effects assigned to this channel and switched on.
                for (let unit = 1; unit <= 2; unit++) {
                    const rack = "[EffectRack1_EffectUnit" + unit;
                    if (engine.getValue(rack + "]", "group_" + deck + "_enable")) {
                        for (let slot = 1; slot <= 3; slot++) {
                            const fx = rack + "_Effect" + slot + "]";
                            if (engine.getValue(fx, "enabled")) {
                                engine.setParameter(fx, "parameter1", distance);
                            }
                        }
                    }
                }
            }
        },
    });

    // Unused ATM
    this.filterCap = new components.Button({
        // midi: [0x90 + channelOffset, 0x1A],
        // group: "[QuickEffectRack1_" + deck + "_Effect1]",
        // inKey: "enabled",
        input: function() {},
    });

    this.pfl = new components.Button({
        midi: [0x90 + channelOffset, 0x1B],
        group: deck,
        key: "pfl",
        input: function(channel, control, value, status) {
            this.held = this.isPress(channel, control, value, status);
            if (!this.held) {
                return;
            }
            const others = NS6II.mixer.channels.filter(ch => ch !== theChannel);
            const exclusive = !others.some(ch => ch.pfl.held);
            if (exclusive && this.inGetValue() && !others.some(ch => ch.pfl.inGetValue())) {
                this.inSetValue(0);
                return;
            }
            if (exclusive) {
                others.forEach(ch => ch.pfl.inSetValue(0));
            }
            this.inSetValue(1);
        },
        // override off as pfl buttons are always backlit (never completely off)
        // and only turn dim with 0x00
        off: 0x00,
    });
    this.crossfaderOrientation = new components.Component({
        midi: [0x90 + channelOffset, 0x1E],
        group: deck,
        inKey: "orientation",
        inValueScale: function(value) {
            // Controller values to represent the orientation and mixxx
            // orientation representation don't match.
            switch (value) {
            case 1: return 0;
            case 0: return 1;
            case 2: return 2;
            default: throw "unreachable!";
            }
        },
    });

    this.volume = new components.Pot({
        midi: [0xB0 + channelOffset, 0x1C],
        softTakeover: false,
        group: deck,
        inKey: "volume",
    });
};
NS6II.Channel.prototype = new components.ComponentContainer();

NS6II.BrowseSection = function() {
    this.libraryNavigation = new components.ComponentContainer({
        turn: new components.Encoder({
            midi: [0xBF, 0x00], // shift: [0xBF,0x01]
            group: "[Library]",
            inKey: "MoveVertical",
            input: function(_midiChannel, control, value, _status, _group) {
                const scale = control === 0x01 ? Number(engine.getSetting("navEncoderAcceleration")) || 5 : 1;
                const steps = value < 64 ? value : value - 128;
                this.inSetValue(steps * scale);
            },
        }),
        press: new components.Button({
            midi: [0x9F, 0x06],
            group: "[Library]",
            inKey: "GoToItem",
        }),
    });

    // The four alternate notes already identify their sort column, even
    // if the Shift status arrived late or the controller just reconnected.
    const button = (note, shiftedNote, key, column, toggle = false) => new components.Button({
        midi: [0x9F, note],
        group: toggle ? "[Master]" : "[Library]",
        inKey: key,
        outKey: key,
        off: toggle ? 0 : components.Button.prototype.off,
        input: function(channel, control, value, status, group) {
            const pressed = this.isPress(channel, control, value, status);
            if (control === shiftedNote || (!toggle && NS6II.mixer.isShifted)) {
                // Sorting by BPM must not darken VIEW while the library is open.
                this.output(pressed || (toggle && this.outGetValue() > 0));
                if (pressed) {
                    engine.setValue("[Library]", "sort_column_toggle", column);
                }
                return;
            }
            if (toggle) {
                // The dedicated VIEW note stays usable after a lost Shift
                // release. Read the shared state, including touch changes.
                if (pressed) {
                    this.inToggle();
                }
                this.trigger();
                return;
            }
            components.Button.prototype.input.call(this, channel, control, value, status, group);
        },
    });
    const columns = script.LIBRARY_COLUMNS;
    this.view = button(0x0E, 0x13, "maximize_library", columns.BPM, true);
    this.back = button(0x11, 0x12, "MoveFocusBackward", columns.TITLE);
    this.area = button(0x0F, 0x1E, "MoveFocusForward", columns.KEY);
    this.lprep = button(0x1B, 0x14, "AutoDjAddBottom", columns.ARTIST);
};
NS6II.BrowseSection.prototype = new components.ComponentContainer();

// TouchFX / TouchAll
NS6II.knobCapBehavior = new components.Button({
    midi: [0x9F, 0x59],
    state: 0,
    input: function(_midiChannel, _control, value, _status, _group) {
        // map 0, 64, 127 to 0, 1, 2 respectively
        this.state = Math.round(value/64);
        if (this.state < 2) {
            NS6II.mixer.channels.forEach(ch => ch.eqCaps.forEach(cap => cap.release()));
        }
        if (this.state === 0) {
            NS6II.EffectUnits.forEach(unit => unit.fxCaps.forEach(cap => cap.release()));
        }
    },
});


// FilterRoll / FilterFX
NS6II.filterKnobBehavior = new components.Button({
    midi: [0x9F, 0x5A],
    state: 0,
    input: function(_channel, _control, value, _status, _group) {
        // map 0, 64, 127 to 0, 1, 2 respectively
        this.state = Math.round(value/64);
        if (this.state !== 1) {
            NS6II.mixer.channels.forEach(ch => ch.stopFilterRoll());
        }
    },
});

NS6II.deckWatcherInput = function(midichannel, _control, _value, _status, _group) {
    const deck = midichannel;
    engine.setValue("[Controller]", deck % 2 ? "deck4" : "deck3", deck >= 2);
    const toDeck = NS6II.decks[deck];
    const fromDeck = NS6II.decks[(deck + 2) % 4];
    fromDeck.pitch.disconnect();
    toDeck.pitch.connect();
    toDeck.takeoverLeds.trigger();
    NS6II.EffectUnits[1 + deck % 2].selectDeck(deck);
};

NS6II.PCSelectorInput = function(_midichannel, control, value, status, _group) {
    if (status === 0x9F && value > 0) {
        NS6II.mixer.splitCue.invertNext();
        // PC1/PC2 handoff can clear lamps without changing any engine value.
        NS6II.EffectUnits[control === 0x3C ? 1 : 2].refreshLamps();
        NS6II.mixer.browseSection.view.trigger();
    }
};

// Momentary capacitive controls remember their starting state and release
// even when the user changes Touch mode while still holding the knob.
NS6II.Touch = function(midi, group, key, active) {
    return new components.Button({
        midi: midi,
        group: group,
        inKey: key,
        release: function() {
            if (this.held) {
                this.inSetValue(this.previous);
                this.held = false;
            }
        },
        input: function(channel, control, value, status) {
            if (!this.isPress(channel, control, value, status) || !active()) {
                this.release();
            } else if (!this.held) {
                this.previous = this.inGetValue();
                this.held = true;
                this.inSetValue(1);
            }
        },
        shutdown: function() {
            this.release();
        },
    });
};

// The two NS6II FX banks each have three slots. Single FX uses slot 1
// and its first two parameter controls. Multi FX gives each slot one knob.
NS6II.FxBank = function(bank) {
    const unit = this;
    const note = 0x97 + bank;
    const cc = 0xB7 + bank;
    const rack = "[EffectRack1_EffectUnit" + bank;
    const group = rack + "]";
    const slot = n => rack + "_Effect" + n + "]";
    this.single = false;
    this.knobs = [];
    this.enableButtons = [];
    this.fxCaps = [];
    // FX1 groups drums and bass, FX2 controls instruments, FX3 controls
    // vocals, and TAP restores the full mix. Stem 5 is the upper drum band.
    const fourParts = [[1, 2], [3], [4], [1, 2, 3, 4]];
    const splitDrums = [[1, 2, 5], [3], [4], [1, 2, 3, 4, 5]];
    const layerKey = bank === 1 ? "deck3" : "deck4";
    const deckIndex = upper => bank - 1 + (upper ? 2 : 0);
    let deck = deckIndex(engine.getValue("[Controller]", layerKey));
    const deckGroup = () => NS6II.decks[deck].group;
    const stemGroup = (index, stem) => "[Channel" + (index + 1) + "_Stem" + stem + "]";
    // The tablet allocates the stem tracks before decoding any audio.
    // Desktop controllers continue to use the track count alone.
    const tablet = engine.getValue("[Master]", "tablet_stems") === 1;
    const readyCount = () => tablet && !engine.getValue(deckGroup(), "stem_ready") ?
        0 : engine.getValue(deckGroup(), "stem_count");
    const requestPreparation = () => {
        if (!tablet || !engine.getValue(deckGroup(), "stem_busy")) {
            engine.setValue(deckGroup(), "prepare_stems", 1);
        }
    };
    const parts = n => {
        const count = readyCount();
        if (count < 4) {
            return [];
        }
        return (count >= 5 ? splitDrums : fourParts)[n - 1];
    };
    // A partial mute from an individual pad turns the group light off.
    // Its next press restores the whole group.
    const fullyOn = stems => stems.length > 0 && stems.every(stem => {
        const target = stemGroup(deck, stem);
        return !engine.getValue(target, "mute") && engine.getValue(target, "volume") > 0;
    });
    // Only desktop changes button banks. On iOS stem_mode is the
    // waveform indicator published by the renderer for each deck.
    let stemMode = tablet;
    const lamp = n => function(value) {
        return stemMode ? (fullyOn(parts(n)) ? 127 : 0) : components.Button.prototype.outValueScale.call(this, value);
    };
    const refresh = () => {
        unit.enableButtons.forEach(button => button.trigger());
        unit.effectFocusButton.output(unit.single);
    };
    const pressStemButton = n => {
        const stems = parts(n);
        if (tablet && stems.length === 0) {
            requestPreparation();
            return;
        }
        const reset = n === 4;
        const mute = !reset && fullyOn(stems);
        for (const stem of stems) {
            const target = stemGroup(deck, stem);
            engine.setValue("[QuickEffectRack1_" + target + "]", "enabled", 0);
            // Preserve a nonzero mix level on FX1–3. TAP always returns to unity.
            if (reset || (!mute && engine.getValue(target, "volume") === 0)) {
                engine.setValue(target, "volume", 1);
            }
            engine.setValue(target, "mute", mute);
        }
        refresh();
    };
    this.refreshLamps = () => {
        const selected = NS6II.decks[deck];
        selected.sync.trigger();
        selected.slip.trigger();
        selected.padUnit.padsContainer.pads.forEach(pad => pad.trigger());
        refresh();
    };
    this.selectDeck = index => {
        if (index !== deck) {
            if (!tablet && stemMode) {
                engine.setValue(deckGroup(), "stem_mode", 0);
                NS6II.decks[deck].slip.trigger();
            }
            deck = index;
            if (!tablet) {
                engine.setValue(deckGroup(), "stem_mode", stemMode);
            }
        }
        unit.refreshLamps();
    };
    this.toggleStems = index => {
        if (deck !== index) {
            unit.selectDeck(index);
        }
        stemMode = !stemMode;
        if (stemMode) {
            unit.fxCaps.forEach(cap => cap.release());
            unit.effectFocusButton.cancelTap();
            if (readyCount() < 1) {
                requestPreparation();
            }
        }
        engine.setValue(deckGroup(), "stem_mode", stemMode);
        NS6II.decks[deck].slip.trigger();
        refresh();
    };
    const watches = [engine.makeConnection("[Controller]", layerKey, upper => {
        const index = deckIndex(upper);
        if (index !== deck) {
            unit.selectDeck(index);
        }
    })];
    for (const index of [bank - 1, bank + 1]) {
        const refreshActive = () => {
            if (stemMode && deck === index) {
                refresh();
            }
        };
        watches.push(engine.makeConnection(NS6II.decks[index].group, "stem_count", refreshActive));
        if (tablet) {
            engine.setValue(NS6II.decks[index].group, "stem_controller", 1);
            watches.push(engine.makeConnection(NS6II.decks[index].group, "stem_ready", refreshActive));
        }
        for (let stem = 1; stem <= 5; stem++) {
            watches.push(engine.makeConnection(stemGroup(index, stem), "mute", refreshActive));
            watches.push(engine.makeConnection(stemGroup(index, stem), "volume", refreshActive));
        }
    }
    this.shutdown = () => {
        watches.forEach(connection => connection.disconnect());
        if (tablet) {
            for (const index of [bank - 1, bank + 1]) {
                engine.setValue(NS6II.decks[index].group, "stem_controller", 0);
            }
        }
        if (!tablet && stemMode) {
            engine.setValue(deckGroup(), "stem_mode", 0);
        }
        unit.effectFocusButton.cancelTap();
        components.ComponentContainer.prototype.shutdown.call(unit);
    };
    this.enableOnChannelButtons = new components.ComponentContainer();
    for (let channel = 1; channel <= 4; channel++) {
        const key = "Channel" + channel;
        this.enableOnChannelButtons[key] = new components.Button({
            midi: [note, 0x04 + channel],
            type: components.Button.prototype.types.toggle,
            group: group,
            key: "group_[" + key + "]_enable",
        });
    }
    for (let n = 1; n <= 3; n++) {
        this.fxCaps[n] = NS6II.Touch([note, 0x1F + n], slot(n), "enabled",
            () => NS6II.knobCapBehavior.state > 0 && (tablet || !stemMode) && !unit.isShifted && (!unit.single || n === 1));
        this.enableButtons[n] = new components.Button({
            midi: [note, n - 1],
            group: slot(n),
            key: "enabled",
            outValueScale: lamp(n),
            input: function(channel, control, value, status) {
                if (this.isPress(channel, control, value, status)) {
                    if (control >= 0x0B) {
                        engine.setValue(this.group, "next_effect", 1);
                    } else if (stemMode) {
                        pressStemButton(n);
                    } else {
                        this.inToggle();
                    }
                }
            },
        });
        this.knobs[n] = new components.Component({
            midi: [cc, n - 1],
            input: function(_channel, _control, value) {
                const target = unit.single ? slot(1) : slot(n);
                if (unit.isShifted) {
                    // Relative selection from an absolute knob. Ignore jitter.
                    if (this.last === undefined || Math.abs(value - this.last) >= 5) {
                        if (this.last !== undefined) {
                            engine.setValue(target, value > this.last ? "next_effect" : "prev_effect", 1);
                        }
                        this.last = value;
                    }
                } else {
                    this.last = value;
                    const key = unit.single && n > 1 ? "parameter" + (n - 1) : "meta";
                    engine.setParameter(target, key, this.inValueScale(value));
                }
            },
        });
    }
    const setSingle = single => {
        unit.single = single;
        engine.setValue(group, "show_parameters", single);
        engine.setValue(group, "focused_effect", single ? 1 : 0);
        unit.effectFocusButton.output(single);
        for (let n = 2; n <= 3; n++) {
            unit.fxCaps[n].release();
            const button = unit.enableButtons[n];
            button.disconnect();
            button.group = single ? slot(1) : slot(n);
            button.inKey = single ? "button_parameter" + (n - 1) : "enabled";
            button.outKey = button.inKey;
            button.connect();
            button.trigger();
        }
    };
    this.effectFocusButton = new components.Button({
        midi: [note, 0x04],
        outValueScale: lamp(4),
        cancelTap: function() {
            if (this.timer) {
                engine.stopTimer(this.timer);
                this.timer = undefined;
            }
        },
        input: function(channel, control, value, status) {
            if (!this.isPress(channel, control, value, status)) {
                this.cancelTap();
            } else if (unit.isShifted) {
                setSingle(!unit.single);
            } else if (stemMode) {
                pressStemButton(4);
            } else {
                engine.setValue(group, "bpm_tap", 1);
                this.timer = engine.beginTimer(500, () => {
                    engine.setValue(group, "bpm_auto", 1);
                    this.timer = undefined;
                }, true);
            }
        },
    });
    if (tablet) {
        refresh();
    }
    const division = (key, value) => {
        for (let n = 1; n <= (unit.single ? 1 : 3); n++) {
            engine.setValue(slot(n), key, value);
        }
    };
    this.dryWetKnob = new components.Encoder({
        midi: [cc, 0x03],
        input: function(_channel, _control, value) {
            if (value !== 0) {
                division(value < 64 ? "beats_double" : "beats_halve", 1);
            }
        },
    });
    this.mixMode = new components.Button({
        midi: [note, 0x41],
        input: function(channel, control, value, status) {
            if (this.isPress(channel, control, value, status)) {
                division("beats", 1);
            }
        },
    });
};
NS6II.FxBank.prototype = new components.ComponentContainer();

NS6II.createEffectUnits = function() {
    NS6II.EffectUnits = [];
    for (let bank = 1; bank <= 2; bank++) {
        NS6II.EffectUnits[bank] = new NS6II.FxBank(bank);
    }
};

NS6II.askControllerStatus = function() {
    const controllerStatusSysex = [0xF0, 0x00, 0x20, 0x7F, 0x03, 0x01, 0xF7];
    NS6II.mixer.splitCue.invertNext();
    midi.sendSysexMsg(controllerStatusSysex, controllerStatusSysex.length);
};

NS6II.init = function() {

    // force headMix to 0 because it is managed by the controller hardware mixer.
    engine.setParameter("[Master]", "headMix", 0);

    NS6II.shiftHeld = [false, false];
    NS6II.decks = new components.ComponentContainer();
    for (let i = 0; i < 4; i++) {
        NS6II.decks[i] = new NS6II.Deck(i);
    }
    NS6II.mixer = new NS6II.MixerContainer();

    NS6II.createEffectUnits();

    NS6II.askControllerStatus();
};

NS6II.shutdown = function() {
    NS6II.mixer.channels.forEach(ch => ch.stopFilterRoll());
    for (let i = 0; i < 4; i++) {
        NS6II.decks[i].stripSearch.finish(false);
        const mode = NS6II.decks[i].padUnit.padsContainer;
        if (mode.leave) {
            mode.leave();
        }
    }
    NS6II.mixer.shutdown();
    NS6II.decks.shutdown();
    NS6II.EffectUnits.forEach(unit => unit.shutdown());
};
