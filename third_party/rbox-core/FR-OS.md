# iOS support

Vendored from rbox-core 0.3.2 on crates.io under GPL-3.0-only. On iOS the
desktop process module, its two re-exports and the sysinfo dependency are
excluded. Apple's mobile SDK lacks the desktop APIs used by sysinfo 0.38.
The database formats and desktop code are unchanged.
