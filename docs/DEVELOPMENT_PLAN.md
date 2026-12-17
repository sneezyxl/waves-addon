# Parallel development plan

Backend owner @sneezyxl works in core/. Frontend owner @rdzaugie works in ui/. Start each branch from current GitHub main. Use the [contract](CONTRACT.md) examples as fixtures and review the [architecture](ARCHITECTURE.md) and [design system](DESIGN_SYSTEM.md) together.

| Phase | Backend PR | Frontend PR | Joint acceptance |
| --- | --- | --- | --- |
| 0 · Feasibility | Transparent host, click-through and session probe | Static mock renderer and sizing | No focus theft at 100%, 150% and 200% DPI. Compare frame times. |
| 1 · Player | Session selection, clock and transport | Compact controls, progress and artwork | Pause, seek, restart Spotify and open browser media without switching target. |
| 2 · Profiles | Hotkey recovery and monitor bounds | Whisper, adaptive palette and reduced motion | Switch WoW and desktop, unplug a monitor, run every palette fixture. |
| 3 · Lyrics | Optional LRCLIB lookup, cache and parsing | Immersive and Cinema views | Check offline, missing lyrics, seeking and out-of-order responses. |
| 4 · DJ | Opt-in speech and session ducking | Indicator and skip controls | Cancel or interrupt playback without leaving volume reduced. |

## Pull requests

1. Use core/<feature> or ui/<feature>. Keep shared work in a separate PR. Never combine both feature folders. Use separate checkouts for parallel agents.
2. The first implementation in each folder must provide a checked-in ci.ps1 that builds and tests from that folder, exits nonzero on any failure and documents prerequisites in its README. Pin dependencies and commit lockfiles. No real Spotify credentials or game install in CI.
3. Run the same command locally. Attach evidence for focus, performance, palette or rendering changes. Report missing coverage explicitly.
4. The other human reviews the latest revision. A human owner authoring a shared proposal records their own sign-off in the PR body and obtains the other owner's review. For external proposals both owners sign off. Review only the latest revision. GitHub's single approval minimum alone cannot verify both identities.
5. Changes to AGENTS.md or docs/CONTRACT.md require an explicit human request and a separate PR with both humans' approval. A bot comment cannot grant approval.

## What CI proves

The PR gate checks changed paths, parses the contract samples, verifies the message inventory and checks whitespace. The Windows job runs each implemented folder's build and tests. An empty scaffold has no feature coverage. Review workflow changes, build scripts and dependencies manually. Keep secrets and privileged tokens out of fork builds.

Before release, run the manual scenarios on Windows with Spotify and WoW. Record the commit, test machine, baseline, results and any regressions in the PR. Do not claim compatibility from a mock run.
