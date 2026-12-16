# FR-OS on iPad · Online sources

**Test now** with your own audio and the provider links. **Get written approval from each provider before testing its catalog on a deck**, including on internal TestFlight builds. Confirm production rights separately before public release.

## iPad test

1. Pause all decks, then open **SOURCE → Online**. Try **TIDAL**, then **SoundCloud**. Each opens the provider’s own page for search and listening. Provider tracks cannot load into FR-OS. Return and check that all decks are unchanged.
2. In **My audio**, enter a direct HTTPS link to your own MP3 or WAV, or another file you have permission to mix. Choose a paused deck. Use the direct file URL without redirects. FR-OS buffers up to 64 MiB in memory before loading. The duration limit is 12 minutes up to 48 kHz, or 6 minutes at 96 kHz. No permanent media cache is created. Check the waveform, play, cue and loop.
3. Try a provider share link in **My audio**, then a missing file. Check that neither replaces the loaded track. Omit credentials and private links from test reports.

## Provider access

[TIDAL’s public guidelines](https://developer.tidal.com/documentation/guidelines/guidelines-developer-guidelines-3_0) prohibit mixing and analysis. [TIDAL DJ](https://support.tidal.com/hc/en-us/articles/27563493690129-Tidal-DJ) offers features such as stems through compatible partners.

[SoundCloud’s API terms](https://developers.soundcloud.com/docs/api/terms-of-use) require a separate agreement for subscriber access and prohibit AI stem separation. [Go+ and SoundCloud DJ](https://help.soundcloud.com/hc/en-us/articles/31378025645595-Start-DJing-with-SoundCloud) cover private use in supported apps.

Keep each provider’s authorization available for [Apple App Review](https://developer.apple.com/app-store/review/guidelines/#intellectual-property). The drafts below are unsent. Use each support form to request a referral to its DJ partnerships team.

### [TIDAL Support](https://support.tidal.com/hc/en-us/requests/new)

**Subject — TIDAL DJ integration for FR-OS on iPadOS**

Hello TIDAL team,

Could you route this to DJ partnerships? We’re developing FR-OS, a four-deck iPadOS DJ app with MIDI controller support. We’d like written authorization and partner SDK access for a private TestFlight pilot with eligible TIDAL DJ subscribers.

Can we test catalog search, playlists, simultaneous deck playback, cueing, looping, tempo changes and waveform analysis? Please confirm whether stem separation requires separate approval. We’ll keep recording and offline storage disabled. What are the requirements for test access, entitlement checks, playback reporting and public release?

Thank you,

The FR-OS team

### [SoundCloud Support](https://help.soundcloud.com/hc/en-us/requests/new)

**Subject — SoundCloud DJ partner access for FR-OS on iPadOS**

Hello SoundCloud team,

Please connect us with the team responsible for DJ integrations. We’re building FR-OS, a four-deck iPadOS DJ app, and would like a written agreement to test Go+ and SoundCloud DJ playback privately through TestFlight.

We’d like to test search, likes, playlists, simultaneous decks, headphone cueing, loops, tempo control and waveform analysis. We’ll keep stem separation, recording, export and offline storage disabled for SoundCloud tracks. Could you share the approved integration path, test access process, authentication, attribution and reporting requirements, and steps for public release?

Thank you,

The FR-OS team
