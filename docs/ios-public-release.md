# FR-OS public release assessment

Builds 8–10 target internal testing only. Leave the current beta private. [Apple’s upload options](https://developer.apple.com/tutorials/develop-in-swift/test-your-beta-app) require a separate App Store Connect distribution build for public review.

## Version 1.0 draft, December 16, 2026

The [marketing page](https://barometer.bar/fr-os), [support](https://barometer.bar/support/fr-os) and [privacy policy](https://barometer.bar/privacy/fr-os) are public. The build 10 privacy panel links to that policy. Keep the web pages current when changing provider, export or model behavior. The [store materials](ios-store/README.md) include proposed copy, a reviewer walkthrough, original music generator and privacy review worksheet.

The app record is configured for free US distribution and manual release. Availability is conditional on a future approved release. The version record is 1.0. The earlier internal builds use 0.8.0. Build 11 targets 1.0 for testing and potential review. An upload eligible for App Store review can remain private while permissions and disclosures are checked.

## Decisions still needed before public review

- The private review contact is saved in App Store Connect. Keep contact details outside the source tree. Resolve the outstanding permissions and disclosures before submission.
- Confirm rights to the app name, icon, fonts, demo music, recordings used in screenshots and any third-party content. Approve the privacy disclosures, age-rating answers and applicable export compliance answers for the final binary.
- Choose how to satisfy the code licenses. The [project notice](../NOTICE) conditions its store permission on keeping corresponding source available under GPL-2.0-or-later. A public build needs a source distribution plan or alternative permission. The [bundled controller mappings](../crates/tablet/controllers.txt) include [Mixxx material](../res/controllers/README.md) outside that permission. Obtain permission, replace with independently licensed implementations or exclude them. Verify Slint eligibility, credit requirements and all other shipped dependencies with the rights holders or counsel.
- Review the DJ USB dependencies added to the mobile target in build 9, including the [modified rbox-core package](../third_party/rbox-core/FR-OS.md) under GPL-3.0-only. Include the corresponding modifications and required notices in any approved source distribution.
- Supply written authorization from the relevant providers before adding catalog-to-deck playback, conversion, downloading or stream analysis. Keep a copy for App Review. A listener subscription alone is insufficient evidence of developer rights.

## What to prepare before submission

1. Review the final UI for original visual identity and unaffiliated product references. The close hardware resemblance needs review under [Apple’s design and intellectual property rules](https://developer.apple.com/app-store/review/guidelines/#design).
2. Document the actual data flow. Library Link accepts a private LAN IPv4 address and pairing code. The paired PC lists existing audio files. The app copies a selected file to Files, then the DJ chooses a deck. Neither side commands a provider to download a recording. The catalog tabs separately open visible official web pages. Review the personal HTTPS audio importer, model downloads and browser destinations as well.
3. Review all online features under [guidelines 2.1, 2.5.19, 5.1 and 5.2.3](https://developer.apple.com/app-store/review/guidelines/). The name of the feature and the transport protocol do not establish media rights. Never ship a hidden downloader or a remote switch. Provide a working review setup with licensed sample files and full instructions. Arrange an agreed demo with Apple if the hardware requirements prevent direct review.
4. Recheck [App Store metadata](https://developer.apple.com/help/app-store-connect/reference/app-information/platform-version-information), support and privacy pages, the in-app privacy link, App Privacy responses, final iPhone and iPad screenshots, age rating, content rights, category and availability. Confirm release credentials and agreements with the account holder. Use a current supported SDK for the submission.
5. Test on physical iPhone and iPad, including safe areas, keyboard, background audio, controller input and output, pairing rejection, Wi-Fi loss while copying, and recovery without interrupting a playing deck. [Submit for review](https://developer.apple.com/help/app-store-connect/manage-submissions-to-app-review/submit-an-app) only after authorization.

## Controller distribution

The current NS6II and FLX10 mappings still depend on inherited controller code. The upstream [additional permission](../NOTICE) excludes these copied files. Changes to MIDI handling do not remove the inherited code. The signed internal package also contains implicitly loaded common scripts and a directory of device descriptors.

For feature parity, obtain permission covering the adapted scripts, mappings and helpers, or implement independent equivalents from documented MIDI behavior. The upstream [Lite controllers](../res/macos/lite-controllers.txt) and [Lite FLX10](../res/macos/lite/mappings/Pioneer%20DDJ-FLX10.opendj-mapping) can inform an independently cleared target. They do not cover the complete current controls. Audit both the bundling script and runtime allowlist against the actual signed archive. Keep the private app unchanged while approval is unresolved.
