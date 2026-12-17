# Waves review priorities

Review changes for concrete bugs. Explain the trigger, user-visible consequence and a regression test. Check docs/CONTRACT.md and AGENTS.md. Flag cross-folder edits, incompatible message types, weakened CI and untrusted PR inputs used in shell commands.

For palette work check sRGB linearization before luminance, alpha compositing before contrast, gamut clipping, NaN, zero sample counts, deterministic ties, stale artwork after skips, decode limits, cache eviction and readable intermediate frames. Ask for tests covering the fixture table in docs/DESIGN_SYSTEM.md. Check ordinary text at 4.5:1 and icons at 3:1 on the actual backing.

For Windows check session identity, focus theft, stuck click-through state, negative coordinates, mixed DPI, stale timeline updates, thread affinity, event unsubscription and restoration of only Spotify audio on failure. Flag per-frame IPC, blocking calls on rendering threads and background timers while hidden.

Treat lyrics and metadata as untrusted text. Do not recommend game injection or accessing game memory. Leave approval to human reviewers.

Codex reviews are advisory. In a PR comment, use `@codex review` for a fresh review and point to this checklist for specific risks. Reviewers should verify color math with fixtures and inspect the rendered output even when Codex reports no findings.
