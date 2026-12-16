# FR-OS hardware and bench checks

## Development and target

The Windows laptop runs a Linux development build under Ubuntu and WSLg. WSLg's stereo bridge is suitable for preview. It cannot establish performance, USB access or independent cue output on the intended appliance.

Target x86-64 first. Compare a Ryzen 5 5500U or 5600H with a Ryzen 7 5800H, 16 GB dual-channel memory, Radeon integrated graphics and 512 GB NVMe. Measure sustained performance after thermal soak before buying a fleet. Confirm two *simultaneous* independent 1280 × 800 outputs at 60 Hz, monitor EDID support, and enough USB ports for the FLX10, both touch inputs and removable media. A USB-C connector alone does not establish video support. Keep ARM64, third display support and AI accelerator selection open until benchmarked.

For the two 8-inch panels, use matte-black mounts clear of the jog rim, deck controls and sight lines. Provide cable strain relief and airflow. Check glare at performance angles, USB power draw, thermal throttling and touch stability with the actual enclosures installed.

## Audio decision to validate

The [manufacturer's manual](https://pioneer-support.zendesk.com/hc/en-us/articles/16716272919193-How-to-use-your-DDJ-FLX10-controller-Instruction-Manual) shows a master and a headphone return per computer, plus recording/timecode inputs. See the [signal diagram and specifications, pp. 174–175](https://www.recordcase.de/media/fd/ce/ee/1700636250/pioneer-dj-ddj-flx10-user-manual.pdf?ts=#page=174). The unit specifies 44.1 kHz and 24-bit converters. Its mixer can process external LINE/PHONO sources, including EQ and effects. For four internal digital decks, start with software mixing, software cue and software effects. Reserve the hardware for its physical inputs and final output controls. Avoid applying duplicate gain or effects. Test channels 1–2 as master and 3–4 as headphones first. The manual provides no basis for assuming four independent stereo deck returns or a dedicated USB booth return.

One [community Linux report](https://github.com/Veezuhz/Mixxx_FLX10_Controller_Mapping/blob/c668a0b0aa3d1230e19806380f1a711ea7a0f271/findings/FLX10-INTEGRATION-NOTES.md#L106-L117) identifies `2b73:0041`, snd-usb-audio streaming, ALSA MIDI and a separate HID interface. The following tests are outstanding. Enumeration alone will not establish output isolation, usable buffer size or correct mixer behavior.

1. On native Linux, record device and firmware revisions, host model, kernel, ports and cable. Inspect `lsusb -t`, `aplay -l`, `arecord -l`, `aconnect -l`, `cat /proc/asound/card*/stream0` and, if applicable, `wpctl status`. Confirm actual channel counts, sample formats and device access. Check HID permissions as the normal account.
2. With the PA disconnected and monitor levels low, play a quiet, distinct signal on each output channel in isolation. Record what reaches master L/R, headphones L/R and booth. Verify cue never reaches the program mix. Test physical volume, cue mix, split cue, booth gain and both USB inputs separately.
3. Verify playback of four independent files, layer changes, PFL, faders, EQ and effects. Compare with external inputs. Start with conservative buffers, then measure 256 and 128 frames. Log end-to-end latency and xruns through a multihour run with both panels, USB insertion, analysis and background separation.
4. Simulate disconnects on the isolated bench. Verify audio failure detection, no unexpected fallback to another speaker, no stuck notes, and clean reconnection. Inspect physical LED reset. Repeat after a cold boot and restore stored assignments only when identities match.

## Display and touch qualification

Start with an extended desktop. Identify video outputs by connector and EDID, touch devices by serial number or stable USB path. Two identical models can share device names. Bind each touch input to its own output in the compositor and store calibration separately per panel. Verify corners, center, simultaneous presses and edge drags while the other panel browses. Swap cables, reconnect, rotate and cold boot. If identities become ambiguous, require reassignment before enabling performance touches. Automatic calibration and these physical tests remain outstanding.

See [controller status](CONTROLLER_SUPPORT.md) and [performance evidence](PERFORMANCE.md). No Linux appliance, latency target, FLX10 channel map, jog display, or physical touch assignment is certified for live use.
