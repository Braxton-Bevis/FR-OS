# FR-OS 0.8.0 build 9 layouts

Slint Viewer previews use sample song data and simulated insets. The sizes below are landscape points. These are layout checks only.

| Display | Views |
| --- | --- |
| iPhone 15 Pro Max, 932 × 430 | [Decks](main-932x430.png) · [Analysis options](analyze-932x430.png) · [Export](usb-932x430.png) |
| Smaller phones | [Four decks at 812 × 375](four-812x375.png) · [Export at 667 × 375](usb-667x375.png) |
| iPad, 1194 × 834 | [Export](usb-1194x834.png) |

On the 15 Pro Max the usable layout height is 418 points, with 12 points left at the bottom. The previous layout could apply the 59-point top and 34-point bottom insets from portrait even when the camera was on the side. The new layout reserves room on either side of the waveforms and lets the navigation and transport rows extend toward the corners.

Test on a physical phone in both landscape directions. Check the first deck labels, camera cutout, rounded corners, Home gesture, keyboard and transport taps. Verify that the display stays in landscape on a cold launch and after returning from Files.
