# Waves design system

A player should be readable during a glance and stay out of the way when the player returns to the game. Use independent Waves branding and familiar media controls.

## Layout at 100% scale

| Mode | Starting size in DIPs | Content |
| --- | --- | --- |
| Whisper | 180 × 32 | 22 px cover, single truncated title, progress edge |
| Compact | 320 × 72 | 48 px cover, title, artist, previous, play or pause, next |
| Immersive | 420 × 180 | Compact header, current lyric and next line |
| Cinema | Up to 60% of work area width | Centered lyrics on a contrast-safe backing |

Use a 4 DIP spacing grid, 12 DIP outer inset in Compact, 16 DIP corners, Segoe UI Variable or system fallback, 14 DIP semibold title and 12 DIP artist. Maintain 32 DIP control targets. Clip long text with ellipses and expose full accessible labels. Test RTL text, emoji, keyboard navigation in settings and text scaling.

## Behavior

- WoW starts click-through. On a new track, briefly show Compact for three seconds, then return to Whisper. Never expand over a player-defined exclusion area. Keep the anchored edge fixed.
- Hold the configured modifier to reveal controls. Release, focus loss or a missed key-up must restore click-through. A song change must never steal focus.
- Desktop can keep Compact open. Remember user placement and size independently per profile. Hide on disconnect. Use an instrumental fallback when lyrics are absent.
- Fade controls over 120 ms and crossfade palettes over 240 ms. Reduced motion replaces transitions with immediate updates. Stop rendering when hidden.

## Album color engine

Start with surface #101217, title #FFFFFF, secondary #CAD0DD and accent #B8A4FF. Work from a bounded local thumbnail, at most 64 × 64. Ignore transparent pixels and weight partial alpha. Cluster in a perceptual color space such as OKLab. Resolve ties deterministically. Limit chroma, map back to displayable sRGB and derive separate surface, accent and foreground colors.

Check the final composited background behind each label. Target 4.5:1 for normal text and 3:1 for essential icons. Use an opaque backing where the game scene is unpredictable. Verify intermediate frames during a transition. Never use color alone for playback or DJ state.

Cache by artwork revision and palette algorithm version. Discard stale results and use the neutral palette on missing, corrupt or uniform input. Never sample the game framebuffer.

| Fixture | Required observation |
| --- | --- |
| Black, white, grayscale or transparent cover | Readable fallback, finite channels |
| Saturated yellow on white or deep blue on black | Contrast survives bright and dark scenes |
| Equal red and blue regions | Same result across repeated runs |
| New cover completes before old one | Old palette never replaces the new one |
| Huge or invalid image | Bounded decode or rejection, responsive controls |
| Reduced motion and rapid skips | No flashing, leaked timers or stale art |
