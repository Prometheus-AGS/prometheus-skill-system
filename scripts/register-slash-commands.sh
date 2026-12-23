#!/usr/bin/env bash
# Register prometheus-skill-pack skills as slash commands in opencode and codex.
#
# OpenCode: injects command entries into ~/.opencode/opencode.json
# Codex:    creates prompt files in ~/.codex/prompts/ (one per skill)
#
# Usage:
#   ./scripts/register-slash-commands.sh              # install
#   ./scripts/register-slash-commands.sh --uninstall  # remove
#   ./scripts/register-slash-commands.sh --codex-only # Codex prompts only (leave opencode alone)

set -euo pipefail

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
UNINSTALL=false
CODEX_ONLY=false
for arg in "$@"; do
    case "$arg" in
        --uninstall) UNINSTALL=true ;;
        --codex-only) CODEX_ONLY=true ;;
        *) echo "register-slash-commands: unknown argument: $arg" >&2; exit 2 ;;
    esac
done

echo "🔥 Prometheus Skill Pack — Slash Command Registration"
echo "====================================================="
$UNINSTALL && echo "  Mode: UNINSTALL" || echo "  Mode: INSTALL"
echo ""

python3 - << PYEOF
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
from datetime import datetime
from pathlib import Path

HOME = Path.home()
REPO_ROOT = Path("$REPO_ROOT")
# Command templates this script owns reference a pack skill under one of these
# roots: the canonical ~/.agents/skills, or the retired ~/.opencode/skills.
PACK_SKILL_ROOT_MARKERS = (".agents/skills/", ".opencode/skills/")
UNINSTALL = "$UNINSTALL" == "true"
CODEX_ONLY = "$CODEX_ONLY" == "true"

# ── collect skills ────────────────────────────────────────────────────────────
result = subprocess.run(
    ["find", str(REPO_ROOT / "skills"), "-name", "SKILL.md", "-not", "-path", "*/imported/*"],
    capture_output=True, text=True,
)

skills = {}
collisions = {}
for path_str in sorted(result.stdout.strip().split("\n")):
    if not path_str:
        continue
    skill_md = Path(path_str)
    content = skill_md.read_text()
    if not content.startswith("---"):
        continue
    try:
        end = content.index("---", 3)
        fm = content[3:end]
        name_match = re.search(r"^name:\s*['\"]?([^'\"\n]+)['\"]?\s*$", fm, re.MULTILINE)
        skill_name = name_match.group(1).strip() if name_match else skill_md.parent.name
        desc_match = re.search(r"^description:\s*(?:>-\s*\n|>\s*\n|)?(.*?)(?=\n[a-zA-Z_-]+:|\Z)", fm, re.DOTALL | re.MULTILINE)
        desc = ""
        if desc_match:
            desc = " ".join(desc_match.group(1).split()).strip("'\"")[:200]
        if skill_name in skills:
            collisions.setdefault(skill_name, []).append(str(skill_md.relative_to(REPO_ROOT)))
            continue
        skills[skill_name] = {
            "description": desc or f"Prometheus skill: {skill_name}",
            "relative_path": skill_md.relative_to(REPO_ROOT).as_posix(),
        }
    except Exception as e:
        print(f"  WARN: could not parse {skill_md}: {e}", file=sys.stderr)

print(f"  Found {len(skills)} skills")
for skill_name, paths in sorted(collisions.items()):
    print(f"  WARN: duplicate skill name skipped: {skill_name} ({', '.join(paths)})", file=sys.stderr)

# ── opencode.json ─────────────────────────────────────────────────────────────
OPENCODE_JSONS = [
    HOME / ".opencode" / "opencode.json",
    HOME / ".config" / "opencode" / "opencode.json",
    HOME / ".config" / "opencode" / "tui.json",
]

for OPENCODE_JSON in ([] if CODEX_ONLY else OPENCODE_JSONS):
    if not OPENCODE_JSON.exists():
        print(f"  SKIP opencode: {OPENCODE_JSON} not found")
        continue

    backup = str(OPENCODE_JSON) + ".bak." + datetime.now().strftime("%Y%m%d-%H%M%S")
    shutil.copy(OPENCODE_JSON, backup)

    with open(OPENCODE_JSON) as f:
        config = json.load(f)

    cmds = config.setdefault("command", {})

    if UNINSTALL:
        removed = 0
        for skill_name in list(skills.keys()):
            template = cmds.get(skill_name, {}).get("template", "")
            if skill_name in cmds and any(root in template for root in PACK_SKILL_ROOT_MARKERS):
                del cmds[skill_name]
                removed += 1
        if "evolve-instincts" in cmds and "evolve" not in cmds:
            cmds["evolve"] = {k: v for k, v in cmds["evolve-instincts"].items() if k != "description"}
            cmds["evolve"]["description"] = "Cluster ECC instincts into skills"
            del cmds["evolve-instincts"]
        print(f"  opencode ({OPENCODE_JSON}): removed {removed} commands")
    else:
        if "evolve" in cmds and not any(root + "evolve/SKILL.md" in cmds["evolve"].get("template", "") for root in PACK_SKILL_ROOT_MARKERS):
            if "evolve-instincts" not in cmds:
                cmds["evolve-instincts"] = {**cmds["evolve"], "description": "Cluster ECC instincts into skills (evolve-instincts)"}
            del cmds["evolve"]

        added = skipped = dropped = 0
        for skill_name, meta in sorted(skills.items()):
            # The pack installs once into the canonical root ~/.agents/skills;
            # ~/.opencode/skills is retired and no longer receives pack skills.
            primary = HOME / ".agents" / "skills" / skill_name / "SKILL.md"
            fallback = HOME / ".agents" / "skills" / f"prometheus-{skill_name}" / "SKILL.md"
            # OpenCode validates every {file:...} reference at STARTUP and refuses
            # to boot the whole server on the first miss:
            #   Error: Configuration is invalid ... bad file reference
            # So a command pointing at a path that does not exist is not a
            # degraded command — it takes down every OTHER command too.
            #
            # The previous form was: primary if primary.exists() else fallback --
            # which never checked the fallback. Running this before the skills
            # were installed made primary miss, and it then wrote the
            # prometheus-<name> path unconditionally — a path that also did not
            # exist. That produced 147 broken refs out of 148 commands and left
            # OpenCode unable to start at all.
            #
            # Emit ONLY a reference that resolves right now; otherwise drop the
            # command and say so. A missing command is recoverable; a broken one
            # is not.
            if primary.exists():
                skill_file = primary
            elif fallback.exists():
                skill_file = fallback
            else:
                cmds.pop(skill_name, None)
                dropped += 1
                continue
            wanted_template = f"{{file:{skill_file}}}\n\n\$ARGUMENTS"
            if skill_name in cmds and cmds[skill_name].get("template") == wanted_template:
                skipped += 1
                continue
            cmds[skill_name] = {
                "description": meta["description"],
                "template": wanted_template,
            }
            added += 1
        # Belt-and-braces: sweep any pre-existing command whose {file:...} target
        # is gone, regardless of how it got there. One stale entry from an
        # earlier run is enough to stop OpenCode from starting.
        #
        # NOTE: this heredoc is << PYEOF, UNQUOTED, so bash expands the body
        # before python sees it. Keep this loop free of parentheses-in-comment
        # and of anything bash would treat as a substitution.
        stale = []
        for name in cmds:
            tpl = cmds[name].get("template", "")
            if "{file:" not in tpl:
                continue
            ref = tpl.split("{file:", 1)[1].split("}", 1)[0]
            if not Path(ref).exists():
                stale.append(name)
        for name in stale:
            del cmds[name]
            dropped += 1

        print(
            f"  opencode ({OPENCODE_JSON}): added {added}, "
            f"skipped {skipped}, dropped {dropped} unresolvable "
            f"(total {len(cmds)} commands)"
        )

    config["command"] = cmds
    with open(OPENCODE_JSON, "w") as f:
        json.dump(config, f, indent=2)
        f.write("\n")

# ── codex prompts ─────────────────────────────────────────────────────────────
# A prompt points at the SKILL.md in THIS REPO, not at a copy under ~/.codex/skills.
# Codex only copies a curated subset into its skill catalog (config/codex-catalog.txt)
# because the catalog has a fixed size budget -- but prompts live outside that budget,
# so every skill in the pack stays invokable as /<skill-name> whether or not it was
# selected for the catalog. Pointing at the repo also means a prompt never goes stale.
CODEX_RESERVED = {
    "init", "compact", "diff", "review", "new", "model", "approvals", "status",
    "mcp", "plugin", "plugins", "skills", "undo", "fork", "resume", "import",
    "quit", "logout", "mention", "help", "clear",
}

PROMPTS_DIR = Path(os.environ.get("CODEX_HOME") or HOME / ".codex") / "prompts"
prompt_marker = "<!-- generated by prometheus-skill-pack: scripts/register-slash-commands.sh -->"

def owns_prompt(path):
    if path.is_symlink() or not path.is_file():
        return False
    return prompt_marker.encode() in path.read_bytes().splitlines()

def installed_learn_goal():
    root = HOME / ".agents" / "skills"
    for name in ("learn-goal", "prometheus-learn-goal"):
        skill = root / name
        if (skill / ".prometheus-generation").is_file() and (skill / "SKILL.md").is_file():
            return skill / "SKILL.md"
    return None

if PROMPTS_DIR.parent.exists():
    PROMPTS_DIR.mkdir(exist_ok=True)
    count = 0
    if UNINSTALL:
        for skill_name in skills:
            pf = PROMPTS_DIR / f"{skill_name}.md"
            if owns_prompt(pf):
                pf.unlink()
                count += 1
        print(f"  codex: removed {count} prompt files")
    else:
        reserved_hits = []
        for skill_name, meta in sorted(skills.items()):
            if skill_name in CODEX_RESERVED:
                reserved_hits.append(skill_name)
                continue
            pf = PROMPTS_DIR / f"{skill_name}.md"
            if os.path.lexists(pf) and not owns_prompt(pf):
                continue
            skill_path = REPO_ROOT / meta["relative_path"]
            if skill_name == "learn-goal":
                skill_path = installed_learn_goal()
                if skill_path is None:
                    if owns_prompt(pf):
                        pf.unlink()
                    continue
            desc = meta["description"].replace("\n", " ").strip()
            content = f"""---
description: {desc}
argument-hint: task description or arguments
---

<!-- generated by prometheus-skill-pack: scripts/register-slash-commands.sh -->

Read \`{skill_path}\` in full, then follow its instructions to execute this skill.

\$ARGUMENTS
"""
            with tempfile.NamedTemporaryFile(mode="w", dir=PROMPTS_DIR, delete=False) as tmp:
                tmp.write(content)
            os.replace(tmp.name, pf)
            count += 1
        print(f"  codex: wrote {count} prompt files")
        # Prune prompts this script wrote for skills that no longer exist,
        # so a retired skill stops being invokable. Only files carrying this
        # script's marker are touched; hand-written prompts are left alone.
        pruned = 0
        for pf in sorted(PROMPTS_DIR.glob("*.md")):
            if pf.stem in skills:
                continue
            if owns_prompt(pf):
                pf.unlink()
                pruned += 1
        if pruned:
            print(f"  codex: pruned {pruned} prompt files for removed skills")
        for name in reserved_hits:
            print(f"  WARN: /{name} collides with a Codex built-in command — prompt not written", file=sys.stderr)
else:
    print("  SKIP codex: ~/.codex not found")

print("")
if UNINSTALL:
    print("✨ Slash commands unregistered")
else:
    print("✨ Slash commands registered")
    print(f"   opencode: registered {len(skills)} command templates")
    print(f"   codex:    registered {len(skills)} prompt files")
PYEOF
