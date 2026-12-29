# SPDX-FileCopyrightText: 2026 The Kyubi contributors
# SPDX-License-Identifier: GPL-3.0-or-later
"""Sync and check custom subagents across Antigravity, Claude Code and Codex.

    uv run --no-project python scripts/sync-agents.py           (`just sync-agents`)
    uv run --no-project python scripts/sync-agents.py --check   (`just agents-check`)
    uv run --no-project python scripts/sync-agents.py --self-test

`.agents/agents/<name>.md` (Antigravity) is the canonical source for each
agent's `name`, `description` and prompt body, matching `.agents/skills/`
for skills. `.claude/agents/<name>.md` (Claude Code) and
`.codex/agents/<name>.toml` (Codex) keep their own harness-specific
settings (`model` and `effort` for Claude; `model`,
`model_reasoning_effort`, etc. for Codex), while this script keeps their
names, descriptions and prompt bodies in sync and validates each format's
schema.

Standard library only.
"""

from __future__ import annotations

import argparse
import re
import sys
import tempfile
import textwrap
import tomllib
from dataclasses import dataclass
from pathlib import Path

# No __pycache__ beside the scripts in the worktree (REUSE would flag it).
sys.dont_write_bytecode = True

ROOT = Path(__file__).resolve().parent.parent

AGY_MODEL_TIERS = frozenset({"inherit", "flash_lite", "flash", "pro"})
AGY_EXEC_POLICIES = frozenset({"off", "auto", "eager", "sandbox"})
AGY_BOOL_KEYS = frozenset({
    "subagent",
    "mainAgent",
    "inheritMcp",
    "inheritCustomizations",
    "excludeDefaultComponents",
    "hidden",
    "disabled",
})
AGY_KNOWN_TOOLS = frozenset({
    "read_file",
    "edit_file",
    "write_file",
    "run_command",
    "manage_task",
    "search_web",
    "send_message",
    "ask_question",
    "update_steps",
    "schedule",
    "invoke_subagent",
    "define_subagent",
    "manage_subagents",
    "call_mcp_tool",
    "list_resources",
    "read_resource",
})

CODEX_EFFORTS = frozenset({"none", "minimal", "low", "medium", "high", "xhigh", "max", "ultra"})
CODEX_IGNORED_KEYS = frozenset({"sandbox_mode", "approval_policy", "model_provider", "mcp_servers"})
CODEX_MANAGED_KEYS = frozenset({"name", "description", "developer_instructions"})
CODEX_KEY_ORDER = ("model", "model_reasoning_effort", "model_reasoning_summary", "model_verbosity")

CLAUDE_DEFAULT_HEADER = (("model", "opus"), ("effort", "high"))
CLAUDE_EFFORTS = frozenset({"low", "medium", "high", "max"})

KEY_RE = re.compile(r"^([A-Za-z_][A-Za-z0-9_-]*):(.*)$")


@dataclass
class MarkdownAgent:
    meta: dict[str, object]
    raw_order: list[str]
    body: str


def normalize_description(text: str) -> str:
    return " ".join(text.split())


def parse_scalar(value: str) -> object:
    if value == "true":
        return True
    if value == "false":
        return False
    if len(value) >= 2 and value[0] == value[-1] and value[0] in ("'", '"'):
        return value[1:-1]
    return value


def parse_markdown_agent(text: str, label: str) -> MarkdownAgent:
    lines = text.splitlines(keepends=True)
    if not lines or lines[0].rstrip("\r\n") != "---":
        raise ValueError(f"{label}: missing YAML frontmatter opening `---`")
    end_idx = None
    for i in range(1, len(lines)):
        if lines[i].rstrip("\r\n") == "---":
            end_idx = i
            break
    if end_idx is None:
        raise ValueError(f"{label}: unterminated YAML frontmatter")

    fm_lines = [line.rstrip("\r\n") for line in lines[1:end_idx]]
    body = "".join(lines[end_idx + 1 :]).lstrip("\r\n")

    meta: dict[str, object] = {}
    order: list[str] = []
    i = 0
    while i < len(fm_lines):
        line = fm_lines[i]
        if not line.strip() or line.lstrip().startswith("#"):
            i += 1
            continue
        m = KEY_RE.match(line)
        if not m:
            raise ValueError(f"{label}: unexpected frontmatter line: {line!r}")
        key = m.group(1)
        rest = m.group(2).strip()
        order.append(key)
        i += 1
        if rest in (">-", ">", "|-", "|"):
            block: list[str] = []
            while i < len(fm_lines) and (fm_lines[i].startswith("  ") or fm_lines[i] == ""):
                block.append(fm_lines[i][2:] if fm_lines[i].startswith("  ") else "")
                i += 1
            while block and block[-1] == "":
                block.pop()
            if rest.startswith(">"):
                meta[key] = normalize_description(" ".join(block))
            else:
                meta[key] = "\n".join(block)
        elif rest == "":
            items: list[str] = []
            while i < len(fm_lines) and fm_lines[i].startswith("  - "):
                items.append(str(parse_scalar(fm_lines[i][4:].strip())))
                i += 1
            if not items:
                raise ValueError(f"{label}: empty value for frontmatter key `{key}`")
            meta[key] = items
        else:
            meta[key] = parse_scalar(rest)

    return MarkdownAgent(meta=meta, raw_order=order, body=body)


def format_yaml_description(description: str) -> list[str]:
    wrapped = textwrap.wrap(normalize_description(description), width=70, break_long_words=False, break_on_hyphens=False)
    return ["description: >-"] + [f"  {line}" for line in wrapped]


def format_yaml_value(key: str, value: object) -> list[str]:
    if key == "description":
        return format_yaml_description(str(value))
    if isinstance(value, bool):
        return [f"{key}: {'true' if value else 'false'}"]
    if isinstance(value, list):
        return [f"{key}:"] + [f"  - {item}" for item in value]
    return [f"{key}: {value}"]


def render_claude_agent(canonical: MarkdownAgent, existing: MarkdownAgent | None) -> str:
    lines = ["---", f"name: {canonical.meta['name']}"]
    lines.extend(format_yaml_description(str(canonical.meta["description"])))
    if existing is not None:
        for key in existing.raw_order:
            if key in ("name", "description"):
                continue
            lines.extend(format_yaml_value(key, existing.meta[key]))
    else:
        for key, value in CLAUDE_DEFAULT_HEADER:
            lines.extend(format_yaml_value(key, value))
    lines.append("---")
    return "\n".join(lines) + "\n\n" + canonical.body


def toml_escape_basic(value: str) -> str:
    return (
        value.replace("\\", "\\\\")
        .replace('"', '\\"')
        .replace("\t", "\\t")
        .replace("\r", "\\r")
        .replace("\n", "\\n")
    )


def toml_format_value(value: object) -> str:
    if isinstance(value, bool):
        return "true" if value else "false"
    if isinstance(value, int):
        return str(value)
    if isinstance(value, str):
        return f'"{toml_escape_basic(value)}"'
    if isinstance(value, list):
        return "[" + ", ".join(toml_format_value(v) for v in value) + "]"
    raise TypeError(f"unsupported TOML value: {value!r}")


def toml_multiline_basic(value: str) -> str:
    escaped = value.replace("\\", "\\\\").replace('"""', '""\\"')
    return '"""\n' + escaped + '"""'


def render_codex_agent(canonical: MarkdownAgent, existing: dict[str, object] | None) -> str:
    name = str(canonical.meta["name"])
    description = normalize_description(str(canonical.meta["description"]))
    preserved: dict[str, object] = {}
    if existing is not None:
        for key, val in existing.items():
            if key not in CODEX_MANAGED_KEYS:
                preserved[key] = val
    else:
        preserved["model_reasoning_effort"] = "high"

    # REUSE-IgnoreStart
    lines = [
        "# SPDX-FileCopyrightText: 2026 The Kyubi contributors",
        "# SPDX-License-Identifier: GPL-3.0-or-later",
        # REUSE-IgnoreEnd
        f"# Generated from .agents/agents/{name}.md by `just sync-agents`.",
        f"# Edit the description and prompt body in .agents/agents/{name}.md;",
        "# keep Codex-specific settings (such as `model` or `model_reasoning_effort`) here.",
        "",
        f"name = {toml_format_value(name)}",
        f"description = {toml_format_value(description)}",
    ]

    scalar_keys: list[str] = []
    table_keys: list[str] = []
    for key in CODEX_KEY_ORDER:
        if key in preserved and not isinstance(preserved[key], dict):
            scalar_keys.append(key)
    for key, val in preserved.items():
        if key in scalar_keys:
            continue
        if isinstance(val, dict):
            table_keys.append(key)
        else:
            scalar_keys.append(key)

    for key in scalar_keys:
        lines.append(f"{key} = {toml_format_value(preserved[key])}")

    lines.append(f"developer_instructions = {toml_multiline_basic(canonical.body)}")

    for key in table_keys:
        table = preserved[key]
        assert isinstance(table, dict)
        lines.append("")
        lines.append(f"[{key}]")
        for subkey, subval in table.items():
            if isinstance(subval, dict):
                lines.append("")
                lines.append(f"[{key}.{subkey}]")
                for k2, v2 in subval.items():
                    lines.append(f"{k2} = {toml_format_value(v2)}")
            else:
                lines.append(f"{subkey} = {toml_format_value(subval)}")

    rendered = "\n".join(lines) + "\n"
    # Verify lossless TOML round-trip before writing.
    parsed = tomllib.loads(rendered)
    if parsed.get("name") != name or parsed.get("description") != description or parsed.get("developer_instructions") != canonical.body:
        raise RuntimeError(f"internal error: Codex TOML round-trip mismatch for {name}")
    return rendered


def validate_agy(path: Path, agent: MarkdownAgent) -> list[str]:
    errors: list[str] = []
    stem = path.stem
    meta = agent.meta
    if meta.get("name") != stem:
        errors.append(f"{path}: frontmatter `name` ({meta.get('name')!r}) must match filename `{stem}`")
    if not isinstance(meta.get("description"), str) or not str(meta["description"]).strip():
        errors.append(f"{path}: missing non-empty `description`")
    if "model" in meta and meta["model"] not in AGY_MODEL_TIERS:
        errors.append(
            f"{path}: invalid Antigravity `model` {meta['model']!r}; must be one of {sorted(AGY_MODEL_TIERS)}"
        )
    if "commandExecutionPolicy" in meta and meta["commandExecutionPolicy"] not in AGY_EXEC_POLICIES:
        errors.append(
            f"{path}: invalid `commandExecutionPolicy` {meta['commandExecutionPolicy']!r}; "
            f"must be one of {sorted(AGY_EXEC_POLICIES)}"
        )
    for key in AGY_BOOL_KEYS:
        if key in meta and not isinstance(meta[key], bool):
            errors.append(f"{path}: `{key}` must be a boolean, got {meta[key]!r}")
    if "tools" in meta:
        tools = meta["tools"]
        if not isinstance(tools, list) or not all(isinstance(t, str) for t in tools):
            errors.append(f"{path}: `tools` must be a list of tool names")
        else:
            unknown = [t for t in tools if t not in AGY_KNOWN_TOOLS]
            if unknown:
                errors.append(f"{path}: unknown Antigravity tool name(s) {unknown!r}")
    if not agent.body.strip():
        errors.append(f"{path}: empty prompt body")
    return errors


def validate_claude(path: Path, agent: MarkdownAgent, canonical: MarkdownAgent) -> list[str]:
    errors: list[str] = []
    stem = path.stem
    meta = agent.meta
    if meta.get("name") != stem:
        errors.append(f"{path}: frontmatter `name` ({meta.get('name')!r}) must match filename `{stem}`")
    if not isinstance(meta.get("model"), str) or not str(meta["model"]).strip():
        errors.append(f"{path}: missing Claude `model`")
    if meta.get("effort") not in CLAUDE_EFFORTS:
        errors.append(f"{path}: invalid Claude `effort` {meta.get('effort')!r}; expected one of {sorted(CLAUDE_EFFORTS)}")
    if normalize_description(str(meta.get("description", ""))) != normalize_description(str(canonical.meta["description"])):
        errors.append(f"{path}: `description` drifted from .agents/agents/{stem}.md (run `just sync-agents`)")
    if agent.body != canonical.body:
        errors.append(f"{path}: prompt body drifted from .agents/agents/{stem}.md (run `just sync-agents`)")
    return errors


def validate_codex(path: Path, data: dict[str, object], canonical: MarkdownAgent) -> list[str]:
    errors: list[str] = []
    stem = path.stem
    if data.get("name") != stem:
        errors.append(f"{path}: `name` ({data.get('name')!r}) must match filename `{stem}`")
    if not isinstance(data.get("description"), str) or not str(data["description"]).strip():
        errors.append(f"{path}: missing non-empty `description`")
    if not isinstance(data.get("developer_instructions"), str) or not str(data["developer_instructions"]).strip():
        errors.append(f"{path}: missing non-empty `developer_instructions`")
    if "model_reasoning_effort" in data and data["model_reasoning_effort"] not in CODEX_EFFORTS:
        errors.append(
            f"{path}: invalid `model_reasoning_effort` {data['model_reasoning_effort']!r}; "
            f"must be one of {sorted(CODEX_EFFORTS)}"
        )
    ignored = sorted(CODEX_IGNORED_KEYS & set(data))
    if ignored:
        errors.append(f"{path}: custom agent file sets key(s) Codex ignores: {ignored!r}")
    if normalize_description(str(data.get("description", ""))) != normalize_description(str(canonical.meta["description"])):
        errors.append(f"{path}: `description` drifted from .agents/agents/{stem}.md (run `just sync-agents`)")
    if data.get("developer_instructions") != canonical.body:
        errors.append(f"{path}: `developer_instructions` drifted from .agents/agents/{stem}.md (run `just sync-agents`)")
    return errors


def collect_files(directory: Path, suffix: str) -> tuple[dict[str, Path], list[str]]:
    if not directory.is_dir():
        return {}, [f"missing directory: {directory}"]
    found: dict[str, Path] = {}
    errors: list[str] = []
    for entry in sorted(directory.iterdir()):
        if entry.is_file() and entry.suffix == suffix:
            found[entry.stem] = entry
        else:
            errors.append(f"unexpected entry in {directory}: {entry.name}")
    return found, errors


def sync(root: Path) -> int:
    agy_dir = root / ".agents" / "agents"
    claude_dir = root / ".claude" / "agents"
    codex_dir = root / ".codex" / "agents"

    agy_files, errors = collect_files(agy_dir, ".md")
    if errors or not agy_files:
        for err in errors or [f"no agent definitions found in {agy_dir}"]:
            print(f"sync-agents: {err}", file=sys.stderr)
        return 1

    claude_dir.mkdir(parents=True, exist_ok=True)
    codex_dir.mkdir(parents=True, exist_ok=True)

    names = set(agy_files)
    for directory, suffix in ((claude_dir, ".md"), (codex_dir, ".toml")):
        for entry in sorted(directory.iterdir()):
            if entry.is_file() and entry.suffix == suffix and entry.stem not in names:
                entry.unlink()

    for name, agy_path in agy_files.items():
        canonical = parse_markdown_agent(agy_path.read_text(encoding="utf-8"), str(agy_path))
        agy_errors = validate_agy(agy_path, canonical)
        if agy_errors:
            for err in agy_errors:
                print(f"sync-agents: {err}", file=sys.stderr)
            return 1

        claude_path = claude_dir / f"{name}.md"
        existing_claude = (
            parse_markdown_agent(claude_path.read_text(encoding="utf-8"), str(claude_path))
            if claude_path.is_file()
            else None
        )
        claude_text = render_claude_agent(canonical, existing_claude)
        if not claude_path.is_file() or claude_path.read_text(encoding="utf-8") != claude_text:
            claude_path.write_text(claude_text, encoding="utf-8", newline="\n")

        codex_path = codex_dir / f"{name}.toml"
        existing_codex = tomllib.loads(codex_path.read_text(encoding="utf-8")) if codex_path.is_file() else None
        codex_text = render_codex_agent(canonical, existing_codex)
        if not codex_path.is_file() or codex_path.read_text(encoding="utf-8") != codex_text:
            codex_path.write_text(codex_text, encoding="utf-8", newline="\n")

    return 0


def check(root: Path) -> int:
    agy_dir = root / ".agents" / "agents"
    claude_dir = root / ".claude" / "agents"
    codex_dir = root / ".codex" / "agents"

    errors: list[str] = []
    agy_files, e1 = collect_files(agy_dir, ".md")
    claude_files, e2 = collect_files(claude_dir, ".md")
    codex_files, e3 = collect_files(codex_dir, ".toml")
    errors.extend(e1 + e2 + e3)

    if not agy_files:
        errors.append(f"no agent definitions found in {agy_dir}")

    agy_names = set(agy_files)
    if set(claude_files) != agy_names:
        errors.append(f".claude/agents names {sorted(claude_files)} differ from .agents/agents {sorted(agy_names)}")
    if set(codex_files) != agy_names:
        errors.append(f".codex/agents names {sorted(codex_files)} differ from .agents/agents {sorted(agy_names)}")

    for name in sorted(agy_names):
        try:
            canonical = parse_markdown_agent(agy_files[name].read_text(encoding="utf-8"), str(agy_files[name]))
        except ValueError as exc:
            errors.append(str(exc))
            continue
        errors.extend(validate_agy(agy_files[name], canonical))

        if name in claude_files:
            try:
                claude_agent = parse_markdown_agent(
                    claude_files[name].read_text(encoding="utf-8"), str(claude_files[name])
                )
            except ValueError as exc:
                errors.append(str(exc))
            else:
                errors.extend(validate_claude(claude_files[name], claude_agent, canonical))

        if name in codex_files:
            try:
                codex_data = tomllib.loads(codex_files[name].read_text(encoding="utf-8"))
            except tomllib.TOMLDecodeError as exc:
                errors.append(f"{codex_files[name]}: invalid TOML: {exc}")
            else:
                errors.extend(validate_codex(codex_files[name], codex_data, canonical))

    if errors:
        for err in errors:
            print(f"agents-check: {err}", file=sys.stderr)
        return 1
    return 0


def self_test() -> int:
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        agy_dir = root / ".agents" / "agents"
        claude_dir = root / ".claude" / "agents"
        agy_dir.mkdir(parents=True)
        claude_dir.mkdir(parents=True)

        (agy_dir / "demo.md").write_text(
            "---\n"
            "name: demo\n"
            "description: >-\n"
            "  Checks a sample agent with \"quotes\" and a backslash \\ path.\n"
            "model: pro\n"
            "subagent: true\n"
            "mainAgent: false\n"
            "commandExecutionPolicy: sandbox\n"
            "tools:\n"
            "  - read_file\n"
            "  - send_message\n"
            "---\n\n"
            "# Demo\n\nBody with `\"\"\"` and `\\n` literal.\n",
            encoding="utf-8",
            newline="\n",
        )
        (claude_dir / "demo.md").write_text(
            "---\nname: demo\ndescription: old\nmodel: fable\neffort: high\n---\n\nOld.\n",
            encoding="utf-8",
            newline="\n",
        )

        assert sync(root) == 0, "initial sync failed"
        assert check(root) == 0, "check failed right after sync"

        # Claude's model override must be preserved across sync.
        claude_parsed = parse_markdown_agent((claude_dir / "demo.md").read_text(encoding="utf-8"), "demo")
        assert claude_parsed.meta["model"] == "fable"
        assert claude_parsed.meta["effort"] == "high"

        # Codex's model override must be preserved across sync.
        codex_path = root / ".codex" / "agents" / "demo.toml"
        codex_text = codex_path.read_text(encoding="utf-8").replace(
            'model_reasoning_effort = "high"',
            'model = "gpt-6.3-astra"\nmodel_reasoning_effort = "xhigh"',
        )
        codex_path.write_text(codex_text, encoding="utf-8", newline="\n")
        assert sync(root) == 0, "second sync failed"
        codex_data = tomllib.loads(codex_path.read_text(encoding="utf-8"))
        assert codex_data["model"] == "gpt-6.3-astra"
        assert codex_data["model_reasoning_effort"] == "xhigh"
        assert check(root) == 0, "check failed after preserving Codex overrides"

        # Invalid Antigravity model tier must fail check.
        bad = (agy_dir / "demo.md").read_text(encoding="utf-8").replace("model: pro", "model: opus")
        (agy_dir / "demo.md").write_text(bad, encoding="utf-8", newline="\n")
        assert check(root) != 0, "invalid Antigravity model tier was not caught"

    print("sync-agents: self-test passed")
    return 0


def main() -> int:
    ap = argparse.ArgumentParser(description=(__doc__ or "").splitlines()[0])
    mode = ap.add_mutually_exclusive_group()
    mode.add_argument("--check", action="store_true", help="verify all agent copies match and pass schema checks")
    mode.add_argument("--self-test", action="store_true", help="run internal tests in a temporary directory")
    args = ap.parse_args()
    if args.self_test:
        return self_test()
    if args.check:
        return check(ROOT)
    return sync(ROOT)


if __name__ == "__main__":
    sys.exit(main())
