# FR-OS public release assessment

Build 8 is for internal testing only. Leave the current beta private. [Apple’s upload options](https://developer.apple.com/tutorials/develop-in-swift/test-your-beta-app) require a separate App Store Connect distribution build for public review.

## What the owner would need to supply

- Confirm a public release separately, including the tentative free, US-only plan. Provide an App Review contact name, phone and email, a support contact and the approved host for public support and privacy pages.
- Confirm rights to the app name, icon, fonts, demo music, recordings used in screenshots and any third-party content. Approve the privacy disclosures, age-rating answers and applicable export compliance answers for the final binary.
- Choose how to satisfy the code licenses. The [project notice](../NOTICE) conditions its store permission on keeping corresponding source available under GPL-2.0-or-later. A public build needs a source distribution plan or alternative permission. The [bundled controller mappings](../crates/tablet/controllers.txt) include [Mixxx material](../res/controllers/README.md) outside that permission. Obtain permission, replace with independently licensed implementations or exclude them. Verify Slint eligibility, credit requirements and all other shipped dependencies with the rights holders or counsel.
- Supply written authorization from the relevant providers before adding catalog-to-deck playback, conversion, downloading or stream analysis. Keep a copy for App Review. A listener subscription alone is insufficient evidence of developer rights.

## What to prepare before submission

1. Review the final UI for original visual identity and unaffiliated product references. The close hardware resemblance needs review under [Apple’s design and intellectual property rules](https://developer.apple.com/app-store/review/guidelines/#design).
2. Document the actual data flow. Library Link accepts a private LAN IPv4 address and pairing code. The paired PC lists existing audio files. The app copies a selected file to Files, then the DJ chooses a deck. Neither side commands a provider to download a recording. The catalog tabs separately open visible official web pages. Review the personal HTTPS audio importer, model downloads and browser destinations as well.
3. Review all online features under [guidelines 2.1, 2.5.19, 5.1 and 5.2.3](https://developer.apple.com/app-store/review/guidelines/). The name of the feature and the transport protocol do not establish media rights. Never ship a hidden downloader or a remote switch. Provide a working review setup with licensed sample files and full instructions. Arrange an agreed demo with Apple if the hardware requirements prevent direct review.
4. Prepare accurate [App Store metadata](https://developer.apple.com/help/app-store-connect/reference/app-information/platform-version-information), support and privacy pages, an in-app privacy link, App Privacy responses, final iPhone and iPad screenshots, age rating, content rights, category and availability. Confirm release credentials and agreements with the account holder. Use a current supported SDK for the submission.
5. Test on physical iPhone and iPad, including safe areas, keyboard, background audio, controller input and output, pairing rejection, Wi-Fi loss while copying, and recovery without interrupting a playing deck. [Submit for review](https://developer.apple.com/help/app-store-connect/manage-submissions-to-app-review/submit-an-app) only after authorization.
