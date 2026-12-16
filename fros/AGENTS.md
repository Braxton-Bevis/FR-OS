# FR-OS engineering handoff

For macOS and standalone iPad work, read [the Mac prompt](../MAC_AGENT_PROMPT.md)
and use the native [tablet target](../crates/tablet). The Ubuntu build and
drive conventions below apply to the Windows laptop.

This is the Fundravers development branch based on openwave-studio/opendj at b55bc7db744ccd533a7cef9b8c9d5534cd45f127. Start in the workspace root. The top-level AGENTS.md is an upstream symlink to CLAUDE.md. Git for Windows may show just that filename.

Read [README](../README.md), [architecture](../ARCHITECTURE.md), [roadmap](../ROADMAP.md) and [performance](../PERFORMANCE.md) before changing behavior. Current focus is a reliable preview and a native Linux bench build. Keep all claims tied to measured evidence.

- Keep one engine, one registry and four persistent channels. Windows defaults to two stacked lanes and has 4 CH and Player modes. Run `bash fros/single-test.sh` for the private single-screen test. Browsers and gesture state belong to each Face. Validate both sides and the hidden layers.
- Keep FR-OS changes in this folder where possible. The engine runs its own callback, loader and workers. Never add analysis, disk access, unbounded allocation, locks or UI calls to the audio callback.
- Preserve source media and library databases. Use the isolated host cache in env.sh. Do not modify FRipper or enable external write-back.
- Run the commands in [DEVELOPMENT.md](../DEVELOPMENT.md). Build in Ubuntu with the assigned Linux target directory. On this checkout only the launcher and source live on C. Avoid a second large build there. Keep real hardware discovery off for simulated tests. The audio verification plays test music and measures only the FR-OS stream.
- Inspect the actual captured windows for text clipping and position, and keep docs, screenshots and tests synchronized. Report CPU, load duration, overloads and update intervals with their environment. A virtual test does not certify physical equipment.
- No changes to boot, global sound settings or touch mappings are part of this prototype. Preserve all upstream notices. Refer to the root agent instructions for upstream PR conventions.
