# FR-AZ · App Store preparation

**Version 1.0.1 in English (U.S.).** The store text lives in this directory. Changes here do not sync automatically to Apple. Keep the beta private until the owner separately authorizes public submission. A review-ready release needs its own distribution archive. Internal-only builds cannot become the public release.

## Listing fields

Use the text inside each linked file, excluding its trailing newline. The limits come from Apple’s [app information](https://developer.apple.com/help/app-store-connect/reference/app-information/app-and-compliance-information) and [version and review information](https://developer.apple.com/help/app-store-connect/reference/app-information/platform-version-information).

| Field | Proposed entry | Usage | Apple limit |
|---|---|---:|---:|
| Name | FR-AZ | 5 characters | 2–30 characters |
| Subtitle | [Standalone DJ practice](subtitle.txt) | 22 characters | 30 characters |
| Promotional text | [Transition and set preparation](promotional-text.txt) | 137 characters | 170 characters |
| Description | [Customer description](description.txt) | 1,183 characters | 4,000 characters, plain text |
| Keywords | [English search terms](keywords.txt) | 99 UTF-8 bytes | 100 bytes, each keyword longer than two characters |
| Review notes | [Private review walkthrough](review-notes.txt) | 3,275 UTF-8 bytes | 4,000 bytes |
| What's New | [Update notes](whats-new.txt) | 377 characters | 4,000 characters on updates |

FR-AZ is the display name for the update to FR-OS 1.0. The iOS bundle identifier remains `FR-OS`. Keep the target's bundle ID and SKU unchanged. Match the public version to the signed archive selected for submission. A fresh review contact belongs in Apple’s private fields.

## Distribution settings and final checks

| Setting | Value |
|---|---|
| Platform | iOS and iPadOS in one app, landscape, current deployment target 16.0 |
| Language | English (U.S.) |
| Primary category | Music |
| Secondary category | Leave blank |
| Price | Free, US$0.00 |
| Storefronts | Select United States only |
| Release | Automatic after App Review approval |
| FR-AZ sign-in | No account required for mixing or local preparation |
| In-app purchases | None in the audited mobile target |

Verify the [target configuration](../../crates/tablet/ios/project.yml), [category](https://developer.apple.com/app-store/categories/), [price](https://developer.apple.com/help/app-store-connect/manage-app-pricing/set-a-price/) and [availability](https://developer.apple.com/help/app-store-connect/manage-your-apps-availability/manage-availability-for-your-app-on-the-app-store/) in the actual record. United States availability describes the selected App Store storefront. Creation of a new listing or a paid license is outside this draft.

## Before review

- Resolve the [public release checklist](../ios-public-release.md), including software licenses, appropriate corresponding source availability, rights to controller mappings and separation models, and independent UI and branding review. Confirm who owns the copyright and the correct year. Enter them without a copyright symbol.
- Recheck the live [support guide](https://barometer.bar/support/fr-os), [privacy policy](https://barometer.bar/privacy/fr-os), [marketing page](https://barometer.bar/fr-os) and the in-app Menu → Privacy link. Supply an authorized App Review contact with a name, email and phone number in international format. Keep these private account details out of the repository.
- Complete the [age rating questionnaire](https://developer.apple.com/help/app-store-connect/manage-app-information/set-an-app-age-rating/) with the actual browser and external-content capabilities. Check content rights and [export compliance](https://developer.apple.com/help/app-store-connect/manage-app-information/overview-of-export-compliance/) against all linked libraries, including SQLCipher. Review [data flows and App Privacy](privacy-review.md) against the final signed build.
- Use [real device captures](screenshots.md). Confirm the public binary contains every feature described in the listing. Check local files, locked-screen audio, Airplane Mode after initial setup, MIDI, output routing, safe areas and actual player compatibility. Keep unverified controller and player claims out of the listing.
- Rehearse the [review walkthrough](review-notes.txt) on a clean install. It describes the full mobile feature set in the reviewed sources. If the distribution build omits a feature, remove the corresponding text and verify the new field length. Document any extra features, including network behavior. Apple expects full review access under [guidelines 2.1 and 2.5.19](https://developer.apple.com/app-store/review/guidelines/).
- Provide the two original review WAVs and, if Library Link ships, arrange a reviewable companion and test setup with Apple. Supply an owner-controlled direct HTTPS example of authorized audio if My audio ships. Verify every resource from a clean device before submission. Do not give reviewers a personal machine address, pairing secret, private repository link or account session. Include a short demonstration for hardware-specific behavior when useful.
- The catalog browser and the separate direct-file loader require policy and rights review under [guideline 5.2.3](https://developer.apple.com/app-store/review/guidelines/#intellectual-property). Demonstrate that the catalog pages do not transfer music to decks. A renamed or concealed download path would not address that rule.

## Review music

The [generator](review_music.py) uses original synthesis, with no recorded samples or external music. Run it in a Python environment with NumPy and Mutagen installed. Choose a new output directory. The script creates WAV files exclusively and refuses to overwrite an existing file.

```sh
python3 docs/ios-store/review_music.py /path/to/new-review-music
```

| Title | Arrangement | Measured length |
|---|---|---:|
| Amber Transit | 124 BPM, A minor, 32 bars plus release | 63.74 seconds |
| Night Crossing | 128 BPM, D minor, 32 bars plus release | 61.80 seconds |

Both files are 44.1 kHz stereo PCM at 16 bits. The local Mac analyzer found 124 and 128 BPM respectively. Key estimates can differ from the written harmony. Keep the app’s actual measurements visible. Check listening level before starting. The files remain separate from the app so a clean installation has no demo tracks.
