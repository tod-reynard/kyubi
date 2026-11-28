# Kyubi. The repository is design-only so far: these recipes format and
# check what exists. Recipes for building, testing and verifying arrive
# with the first code (TODO.md, *Workspace*).

# rumdl, the Markdown formatter and linter, pinned and run through uvx.
# Its settings are in .rumdl.toml.
rumdl := "uvx rumdl@0.3.8"

# List the recipes.
default:
    @just --list

# Format every Markdown file, then refresh the skill mirror.
fmt:
    {{ rumdl }} fmt .
    just sync-skills

# What a commit needs: formatting and lint clean, skill mirror in step.
check: md-check skills-check

# Fail on Markdown that is unformatted or breaks a lint rule.
md-check:
    {{ rumdl }} check .

# Regenerate .claude/skills from the canonical copy in .agents/skills.
sync-skills:
    rm -rf .claude/skills
    mkdir -p .claude/skills
    cp -r .agents/skills/. .claude/skills/

# Fail if the .claude/skills copy has drifted from .agents/skills.
skills-check:
    diff -r .agents/skills .claude/skills
