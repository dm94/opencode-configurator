# OpenCode Configurator

**A desktop app to configure [opencode](https://opencode.ai) without editing JSON by hand.**

![Rust](https://img.shields.io/badge/Rust-1.89+-orange?logo=rust)
![egui](https://img.shields.io/badge/UI-egui%200.33-blue)
![opencode](https://img.shields.io/badge/opencode-v2-black)
![Languages](https://img.shields.io/badge/languages-EN%20%7C%20ES%20%7C%20FR-green)
![Platform](https://img.shields.io/badge/platform-Windows%20%7C%20macOS%20%7C%20Linux-lightgrey)

---

## Why this app

opencode is powerful, but its configuration lives in JSONC files, Markdown agent files, and permission rules with "last match wins" ordering. It is easy to break something or to lose track of which agent can use which MCP server.

OpenCode Configurator gives you a simple window for that:

- **Agents** — edit every agent in one place: description, mode, model, system prompt, steps, hidden, disabled.
- **MCPs** — add local or remote MCP servers with command, environment, headers and OAuth.
- **Skills** — find, create and edit `SKILL.md` files, and control which skills each agent can use.
- **Subagents** — a single matrix that shows and controls which subagents each agent can launch.
- **Global and project config** — open `~/.config/opencode/opencode.jsonc` or `./opencode.jsonc` with one click.
- **Markdown agents** — reads `agent(s)/**/*.md` (and `mode(s)/`) from the global and project folders, old V1 and new V2 formats.
- **Safe edits** — unknown JSON fields are kept, comments and trailing commas in JSONC are accepted, and V1 `mcp.<name>` servers are migrated to V2 `mcp.servers`.
- **Multi-language UI** — English, Spanish and French, starting in your system language, switchable at any time.

## Features in detail

### Agent editor

| Field | What it does |
| --- | --- |
| Description | Tells the model what the agent is for. Important for subagents. |
| Mode | `primary`, `subagent` or `all`. |
| Model | `provider/model#variant`. Empty means inherit. |
| System prompt | The agent instructions. Saved as the Markdown file body for file agents. |
| Max steps | Upper limit of steps per turn. |
| Hidden | Hide the agent from lists and the subagent catalog. |
| Disabled | Turn the agent off without deleting it. |

Every agent has its own permission rules, and the app shows them as an ordered table:

- **MCPs this agent can use** — check or uncheck a server. This writes a rule `<server>_*` with `allow` or `deny`.
- **Allowed skills** — set `inherit`, `allow`, `ask` or `deny` per skill.
- **Subagent rules** — set `allow`, `ask` or `deny` per subagent, or for all of them with `*`.
- **Raw rules** — add or remove any rule: action, resource, effect.

### MCP server editor

- Local servers: command line (arguments with spaces, quotes or empty values are quoted; the argument array is only replaced when the command text changes), working directory, environment variables.
- Remote servers: URL, headers, OAuth on or off.
- Extra options: code mode, pool, protocol, disabled.
- Secrets stay out of the file: use `{env:VARIABLE}` in headers and environment.

### Markdown agent files

opencode v2 can define agents as Markdown files:

```text
~/.config/opencode/agents/<name>.md
.opencode/agents/<name>.md
```

The app finds them in `agents/`, `agent/`, `modes/` and `mode/`, including nested folders (the path becomes the ID, or the frontmatter `name` if present). It reads both the old V1 `permission:` map and the new V2 `permissions:` list, converts `bash` → `shell`, `task` → `subagent` and `write`/`patch` → `edit`, and writes V2 syntax back. Fields it does not edit (`temperature`, `request`, ...) are kept as they are.

Changes to Markdown files are saved immediately. Changes to `opencode.json` are saved with the **💾 Save** button.

### Skills

The app searches for skills in:

- `~/.config/opencode/skills`
- `.opencode/skills`
- every path or URL in `skills[]` of the opencode config

You can edit `name`, `description`, auto-invoke and the instructions body, or create a new skill in `.opencode/skills/<id>/SKILL.md`.

## Screenshots

### Agents tab

Edit an agent and its permission rules in one place.

![Agents tab](docs/screenshots/agents.png)

### MCP servers

Add local or remote MCP servers with command, environment, headers and OAuth.

![MCP servers tab](docs/screenshots/mcps.png)

### Skills

Find, create and edit `SKILL.md` files.

![Skills tab](docs/screenshots/skills.png)

### Subagents matrix

Control which subagents each agent can launch.

![Subagents matrix](docs/screenshots/subagents.png)

Screenshots welcome! Open a pull request with images in `docs/screenshots/`.

## Installation

### Download

Grab the binary for your system from the [Releases](https://github.com/dm94/opencode-configurator/releases) page:

| System | File |
| --- | --- |
| Windows x64 | `opencode-configurator-windows-x86_64.exe` |
| Linux x64 | `opencode-configurator-linux-x86_64` |
| macOS Apple Silicon | `opencode-configurator-macos-aarch64` |
| macOS Intel | `opencode-configurator-macos-x86_64` |

On Linux and macOS, make the file executable first: `chmod +x opencode-configurator-*`.

Releases are built automatically by GitHub Actions when a tag like `v0.1.0` is pushed. The workflow runs the tests, builds the four binaries and attaches them to the release. You can also start it by hand from the Actions tab (**Release** → **Run workflow**) with a tag name.

### Build from source

You need [Rust 1.89+](https://rustup.rs).

```bash
git clone https://github.com/dm94/opencode-configurator.git
cd opencode-configurator
cargo build --release
```

The binary is at `target/release/opencode-configurator` (`.exe` on Windows).

```bash
cargo run --release
```

## Usage

1. Start the app. It loads `./opencode.jsonc` or `./opencode.json` from the current folder if it exists.
2. Click **Global** to edit `~/.config/opencode/opencode.jsonc`, or **Project** for `./opencode.jsonc`.
3. Pick a tab: **Agents**, **MCPs**, **Skills**, **Subagents**.
4. Edit. Markdown agents save at once; the JSON config saves with **💾 Save**.
5. Change the **Language** in the top bar at any time.

> A missing config file is not an error. The app starts empty and creates the file when you save.

## Supported configuration (opencode v2)

```jsonc
{
  "$schema": "https://opencode.ai/config.json",
  "agents": {
    "reviewer": {
      "description": "Review code without changing it",
      "mode": "subagent",
      "model": "anthropic/claude-sonnet-5-5#high",
      "permissions": [
        { "action": "edit", "resource": "*", "effect": "deny" },
        { "action": "subagent", "resource": "contextscout", "effect": "allow" }
      ]
    }
  },
  "mcp": {
    "servers": {
      "context7": { "type": "remote", "url": "https://mcp.context7.com/mcp", "oauth": false },
      "demo": { "type": "local", "command": ["npx", "-y", "demo"], "environment": { "A": "1" } }
    }
  },
  "skills": ["./team-skills"]
}
```

- Permission rules are checked in order. **The last rule that matches wins.**
- MCP tool names are the server name with every character outside `[A-Za-z0-9_-]` replaced by `_`, plus `_*` for the whole server.
- V1 files with `mcp.<name>` and `enabled: true/false` are migrated on load.
- Unknown fields are kept when you save.

## Languages

The interface ships with:

| Language | File |
| --- | --- |
| English | `locales/en.json` |
| Español | `locales/es.json` |
| Français | `locales/fr.json` |

The app picks the system language (environment variables `LC_ALL`, `LC_MESSAGES`, `LANG`, `LANGUAGE`, then the Windows UI language) and falls back to English.

**Add a language in two steps:**

1. Copy `locales/en.json` to `locales/<code>.json` and translate the values.
2. Add one line to `LOCALES` in `src/i18n.rs`:

   ```rust
   ("de", "Deutsch", include_str!("../locales/de.json")),
   ```

A test fails if any locale is missing a key, has an extra key, or changes a `{0}` placeholder, so translations stay in sync.

## Project structure

```text
src/
  main.rs      App start (eframe window)
  app.rs       UI: top bar, tabs, editors
  model.rs     Config model, JSONC parsing, permission rules, V1 migration
  agents.rs    Markdown agent files: discover, parse, render, write
  skills.rs    SKILL.md discovery, parsing, rendering, creation
  i18n.rs      Locale loading and lookup
locales/
  en.json      English texts
  es.json      Spanish texts
  fr.json      French texts
```

## Development

```bash
cargo test            # unit tests
cargo build --release # release binary
```

Tests cover JSONC stripping, wildcard matching, rule ordering, MCP permissions, V1 migration, config round-trip, Markdown agent parsing and writing, skill parsing and discovery, and locale consistency.

## Contributing

Ideas, bug reports and pull requests are welcome.

- Open an issue with the config file content that fails (remove secrets first).
- For a new language, add `locales/<code>.json` and the `LOCALES` entry.
- Keep pull requests small and focused. Run `cargo test` and `cargo build --release` before you push.

## Disclaimer

This is an independent community tool. It is not affiliated with or endorsed by opencode.

Built with [Rust](https://www.rust-lang.org) and [egui](https://www.egui.rs).
