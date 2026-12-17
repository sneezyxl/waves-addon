# Agent rules for wow-spotify-overlay

Read [the brief](docs/PROJECT_BRIEF.md) and [the IPC contract](docs/CONTRACT.md) before starting.

1. Edit files only in your assigned folder, either `core/` (backend) or `ui/` (frontend). If the assignment is unclear, ask first. Keep dependencies, fixtures and tooling in that folder.
2. Never edit `docs/CONTRACT.md` without explicit human instruction. Shared changes to the contract or these rules require a separate PR approved by both human owners.
3. Never rewrite unrelated files or reformat the other owner's folder. Check the staged paths before committing.
4. Always run your folder's documented build and test commands before finishing. Report commands and results. If commands are missing or blocked, report the gap and leave verification open.
5. UI agents build against mock JSON from the contract. Core agents verify emitted JSON against the same contract. Raise mismatches with both owners before changing the interface.

Use separate checkouts or worktrees. Work on `core/<feature>` or `ui/<feature>`, sync with `main` daily and submit a PR. Never push directly to `main`.
