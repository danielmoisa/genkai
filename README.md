## Agent Harness

This is a local coding agent harness for OpenAI-compatible models, including local Ollama models.
It runs a ReAct-style coding loop, executes shell commands through the `bash_command` tool, and persists sessions in SQLite.

### Quick start

```bash
cargo run -p cli -- chat "Inspect this repository and summarize its crates"
```

Use local Ollama:

```bash
OLLAMA_HOST=localhost:11434 cargo run -p cli -- chat \
  --model qwen2.5-coder:7b \
  "List the source files"
```

Or pass any OpenAI-compatible endpoint explicitly:

```bash
cargo run -p cli -- chat \
  --base-url http://localhost:11434/v1 \
  --model <model> \
  "Explain the agent loop"
```

Omit the prompt to start an interactive chat. Type `exit` or press Ctrl-D to quit.

### Config and projects

The CLI auto-discovers `harness.json` or `config.json` in the current directory. Use `--config <path>` to select a file explicitly. Copy `harness.example.json` to get started.

A project selects the working folder and adds folder context to the system prompt:

```bash
cargo run -p cli -- --config harness.json --project demo chat \
  "Find and fix the failing tests"
```

Provider resolution order:

- API key: `--api-key`, config, `HARNESS_API_KEY`. Local base URLs get an `ollama` placeholder key.
- Base URL: `--base-url`, config, `HARNESS_BASE_URL`, `OLLAMA_HOST` (normalized to `/v1`), then the local default.
- Model: `--model`, first configured model, then the provider default.

### Persistent sessions

Sessions and full message history, including tool calls and outputs, are stored in `.harness/sessions.db` by default. Override it with `--db <path>` or `HARNESS_DB`.

```bash
# Start a new session and print its ID
cargo run -p cli -- chat "Hello"

# Resume by ID
cargo run -p cli -- chat --session <uuid> "Continue from here"

# Manage sessions
cargo run -p cli -- sessions list
cargo run -p cli -- sessions show <uuid>
cargo run -p cli -- sessions rename <uuid> "New title"
cargo run -p cli -- sessions delete <uuid>
```

### Desktop UI

Start the GPUI client with the same config, project, model, and database flags as the CLI:

```bash
cargo run -p ui -- --config harness.json
```

The UI keeps a session sidebar on the left and a chat pane on the right. Use **New** to start a session, pick a session to resume it, edit the title field and click **Rename** to rename it, or click **Delete** to remove it. Type a prompt and press Enter to send it (Shift+Enter inserts a newline) or click **Send**.

### Workspace

- `harness`: agent loop, provider config, project/folder context, tool execution.
- `memory`: SQLite `SessionStore` for sessions and ordered chat messages.
- `cli`: argument parsing, config resolution, interactive and one-shot chat, session management.
- `ui`: GPUI desktop client for chatting and managing persisted sessions.
