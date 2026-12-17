"""Validate the merge checkout and the PR's own path scope without running app code."""
import json
import os
from pathlib import Path
import re
import subprocess


def require(condition, message):
    if not condition:
        raise SystemExit(message)


def scope(paths, branch):
    areas = {p.split("/")[0] if p.startswith(("core/", "ui/")) else "shared" for p in paths}
    require(len(areas) == 1, "Separate core, ui and shared changes into different PRs.")
    area = areas.pop()
    for folder in ("core", "ui"):
        require((area == folder) == branch.startswith(folder + "/"),
                f"Reserve {folder}/ branches for {folder}/ files only.")
    locked = {"AGENTS.md", "docs/CONTRACT.md"}
    require(not paths & locked or paths <= locked, "Isolate locked documents in their own PR.")


def contract(text):
    groups = re.findall(r"```jsonl\n(.*?)\n```", text, re.S)
    events = "track_updated timeline_tick lyrics_updated dj_state_changed window_state_changed"
    commands = "player_toggle_play player_next player_prev player_seek window_set_clickthrough window_set_bounds dj_trigger dj_skip"
    require(len(groups) == 2, "Expected event and command example blocks.")
    for block, expected in zip(groups, (events, commands)):
        messages = [json.loads(line) for line in block.splitlines()]
        for msg in messages:
            require(isinstance(msg, dict) and isinstance(msg.get("payload"), dict)
                    and isinstance(msg.get("type"), str), "Invalid IPC envelope.")
        require(sorted(m["type"] for m in messages) == sorted(expected.split()),
                "Missing, duplicated or unexpected IPC message.")


def main():
    base, head = (os.environ[key] for key in ("BASE_SHA", "HEAD_SHA"))
    require(all(re.fullmatch("[0-9a-f]{40}", s) for s in (base, head)), "Invalid revision.")
    diff = ["git", "diff", "--no-renames", base + "..." + head]
    subprocess.run(diff + ["--check"], check=True)
    paths = set(subprocess.check_output(diff + ["--name-only", "-z"]).decode().split("\0")) - {""}
    scope(paths, os.environ["SOURCE_BRANCH"])
    contract(Path("docs/CONTRACT.md").read_text(encoding="utf-8"))
    for folder in ("core", "ui"):
        root = Path(folder)
        require((root / "README.md").is_file(), f"Missing {folder} README.")
        if any(p.is_file() and p.suffix.lower() != ".md" for p in root.rglob("*")):
            if folder == "ui" and all((root / name).is_file() for name in ("player.js", "preview.js", "test.cjs")):
                continue
            require((root / "ci.ps1").is_file(), f"Provide {folder}/ci.ps1 to build and test.")
    print("Scope, IPC inventory and folder checks passed.")


if __name__ == "__main__":
    main()
