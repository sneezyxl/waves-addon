# Waves architecture

Waves is a Windows desktop companion. The first supported scenario is Spotify with World of Warcraft in borderless windowed mode. A profile changes presentation without changing playback. See the [brief](PROJECT_BRIEF.md), [contract](CONTRACT.md) and [delivery plan](DEVELOPMENT_PLAN.md).

## Ownership and data flow

| Boundary | Responsible folder | Decision |
| --- | --- | --- |
| Spotify session, clock, transport and lyrics | core/ | Prefer the Spotify session even if a browser starts playing. Clear stale state on disconnect. |
| Native host and input | core/ | Own window flags, monitor placement, hotkey registration, focus and hit testing. |
| Composition and palette | ui/ | Own artwork sampling, accessible color pairs, animation and presentation preferences. |
| IPC | Shared | The existing contract is authoritative. Keep framework objects and raw OS handles out of messages. |

The Windows host uses Rust with Tao for the native window, Wry for WebView2 and windows-rs for Windows media sessions. The executable embeds the HTML, CSS and JavaScript from ui/ at build time. The host adapts the window height to the active menu and releases the renderer when hidden. Keep any future renderer behind the same message boundary.

## Playback and recovery

1. Select Spotify by session identity. Never send a command to another player when Spotify disappears.
2. Anchor the estimated position to the reported position and update time. Advance with a monotonic clock only while playing. Re-anchor on pause, seek, resume and track change. Treat a missing timeline as unknown.
3. Send timeline corrections through the contract. Animate between updates in the UI. A frame callback must never trigger a media query.
4. Use track IDs to reject late artwork and lyric results. Cancel pending work on a change. Keep an artwork revision key for late covers on the same track. Bound cache size and decoded pixels.
5. Reload current state after renderer restart. Hide stale controls until the session is known. Validate commands and clamp bounds on the host.

A disconnected session, unsupported controls, version negotiation and snapshot recovery need a separate human-approved contract proposal. Do not invent local message types to bridge these gaps.

## Profiles and safety

Use foreground executable identity for local profile selection. Start with WoW and desktop. Store monitor-relative placement per profile and translate to physical desktop pixels at the host. Recover off-screen bounds on display changes. Never inspect game memory, inject code or synthesize gameplay input. Compatibility requires testing with each game.

Restrict the renderer to packaged content and a narrow message bridge. Treat metadata and lyrics as text. Avoid logging listening history. Make external lyrics lookups visible and optional. Keep AI commentary off by default. If introduced, restore only the affected Spotify session on cancellation, failure or shutdown and preserve manual volume changes.

## Measurement

Compare the same repeatable scene with Waves off, hidden, compact, then displaying lyrics. Record hardware, resolution, DPI, renderer version, GPU load, total process-tree memory, CPU and frame-time distributions. Use three matched runs per state after warm-up. Initial targets are zero hidden animation callbacks, below 1% active CPU, below 120 MB total working set and less than 0.5 ms increase in game p95 frame time. Report actuals and variance before accepting a renderer.
