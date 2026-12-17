# Parallel development plan

Backend owner @sneezyxl works in core/. Frontend owner @rdzaugie works in ui/. Start each branch from current GitHub main. Use the [contract](CONTRACT.md) examples as fixtures and review the [architecture](ARCHITECTURE.md) and [design system](DESIGN_SYSTEM.md) together.

| Phase | Backend PR | Frontend PR | Joint acceptance |
| --- | --- | --- | --- |
| 0 · Feasibility | Transparent host, click-through and session probe | Static mock renderer and sizing | No focus theft at 100%, 150% and 200% DPI. Compare frame times. |
| 1 · Player | Session selection, clock and transport | Compact controls, progress and artwork | Pause, seek, restart Spotify and open browser media without switching target. |
| 2 · Profiles | Hotkey recovery and monitor bounds | Whisper, adaptive palette and reduced motion | Switch WoW and desktop, unplug a monitor, run every palette fixture. |
| 3 · Lyrics | Optional LRCLIB lookup, cache and parsing | Immersive and Cinema views | Check offline, missing lyrics, seeking and out-of-order responses. |
| 4 · DJ | Opt-in speech and session ducking | Indicator and skip controls | Cancel or interrupt playback without leaving volume reduced. |

## Phase 5 · Optional Discord experiments

Start implementation only after the standalone phases above pass joint acceptance on Windows and land on main. Merging the planning PR alone does not start this phase. The first decision is whether Discord adds something the existing player cannot do.

### Design choices during phases 0–4

- **Backend (@sneezyxl)** keeps Spotify session selection, playback authority and volume restoration in core/. Give the DJ one volume controller that can later accept a second reason for ducking. Keep Discord detection outside the playback clock.
- **Frontend (@rdzaugie)** keeps player layout, palette and lyric components independent of WebView2 calls. Use a local host adapter and mock fixtures. A future Activity could reuse presentation code without inheriting native window privileges.
- **Both** keep the standalone build, tests and startup independent of Discord. No Discord SDK, accounts, tokens, remote listeners or additional polling in the baseline. No new IPC messages in this phase of planning.

### Decision tests after standalone release

| Experiment | Test | Decision |
| --- | --- | --- |
| 1. In-game Activity | Use mock data in a Discord Activity. Launch it from a call, pin it over borderless WoW, interact with a mock control, then return input to WoW. Repeat after alt-tab and reconnect. | Continue only if a custom Activity works in the pinned surface and adds value beyond local pause. Otherwise keep the native overlay and drop duplicate controls. |
| 2. Optional ducking | Compare speech, silence, notification sounds and streams using local session levels only. Test simultaneous DJ speech, manual volume changes, mute, device changes and Discord exit. | Record false triggers and recovery time. Use the strongest active reduction once, preserve user changes and restore on final release. If levels cannot distinguish speech, label it audio ducking or defer. Never record voice. |
| 3. Shared listening | Use two independently authorized players. Test matching tracks, different tracks, pauses, seeks, drift and reconnection. Verify actual track selection capability separately from transport controls. | If track selection or synchronization is unreliable, offer opt-in track suggestions and voting only. Never relay music or assume a local track ID works on another machine. |

Treat a remote Activity as untrusted. Start read-only with synthetic data. Any future control path needs explicit pairing, revocable host consent, narrow commands and replay protection. Never expose the local JSON bridge directly. Reject stale or unauthorized commands and leave local playback intact on disconnect.

Run experiments in separate core/ and ui/ PRs using each folder's existing validation. Record client versions, reproduction steps, results and a proceed or defer decision. Any contract change requires a separate explicitly authorized PR with both owners' approval.

See [Discord Game Overlay](https://support.discord.com/hc/en-us/articles/217659737-Game-Overlay-101) and [Discord Activities](https://docs.discord.com/developers/activities/overview). A listed Activity window does not establish custom player compatibility.

## Pull requests

1. Use core/<feature> or ui/<feature>. Keep shared work in a separate PR. Never combine both feature folders. Use separate checkouts for parallel agents.
2. Provide ci.ps1 to build and test from the folder, fail on errors and document prerequisites. The build-free UI preview can instead use its documented Node syntax checks and Edge test.cjs suite. Pin dependencies and commit lockfiles. No real Spotify credentials or game install in CI.
3. Run the same command locally. Attach evidence for focus, performance, palette or rendering changes. Report missing coverage explicitly.
4. GitHub requires zero general approvals. Ready same-repository PRs to main from @sneezyxl on `core/*` and @rdzaugie on `ui/*` automatically squash-merge after Waves validation passes. Keep unfinished work in draft. The isolated merge job checks the tested head and respects branch rules. If blocked, update from main or resolve conversations and rerun the failed job. Forks, shared changes and other author/branch combinations require manual merging. The locked documents below retain their separate sign-off policy.
5. Changes to AGENTS.md or docs/CONTRACT.md require an explicit human request and a separate PR with both humans' approval. A bot comment cannot grant approval.

## What CI proves

The PR gate checks changed paths, parses the contract samples, verifies the message inventory and checks whitespace. The Windows job runs each implemented folder's build and tests. An empty scaffold has no feature coverage. Review workflow changes, build scripts and dependencies manually. Keep secrets and privileged tokens out of fork builds.

Before release, run the manual scenarios on Windows with Spotify and WoW. Record the commit, test machine, baseline, results and any regressions in the PR. Do not claim compatibility from a mock run.
