## Deepseek Harness Agent

This is a local(ollama) harness for [Deepseek Coder](https://huggingface.co/deepseek-ai/deepseek-coder-6.7b-base).
It runs a ReAct-style coding loop backed by `deepseek-sdk`, executes shell commands through the `bash_command` tool, and persists sessions in SQLite.

### Quick start

Use the default DeepSeek API:

```bash
export DEEPSEEK_API_KEY="sk-..."
cargo run -p cli -- chat "Inspect this repository and summarize its crates"
```

Use local Ollama:

```bash
OLLAMA_HOST=localhost:11434 cargo run -p cli -- chat \
  --model deepseek-coder-6.7b-base \
  "List the source files"
```

Or pass the endpoint explicitly:

```bash
cargo run -p cli -- chat \
  --base-url http://localhost:11434/v1 \
  --model deepseek-coder-6.7b-base \
  "Explain the agent loop"
```

Omit the prompt to start an interactive chat. Type `exit` or press Ctrl-D to quit.

### Config and projects

The CLI auto-discovers `deepseek-agent.json` or `config.json` in the current directory. Use `--config <path>` to select a file explicitly. Copy `deepseek-agent.example.json` to get started.

A project selects the working folder and adds folder context to the system prompt:

```bash
cargo run -p cli -- --config deepseek-agent.json --project demo chat \
  "Find and fix the failing tests"
```

Provider resolution order:

- API key: `--api-key`, config, `DEEPSEEK_API_KEY`. Local base URLs get an `ollama` placeholder key.
- Base URL: `--base-url`, config, `DEEPSEEK_BASE_URL`, `OLLAMA_HOST` (normalized to `/v1`), then the DeepSeek default.
- Model: `--model`, first configured model, then the provider default.

### Persistent sessions

Sessions and full message history, including tool calls and outputs, are stored in `.deepseek-agent/sessions.db` by default. Override it with `--db <path>` or `DEEPSEEK_AGENT_DB`.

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

### Workspace

- `harness`: agent loop, provider config, project/folder context, tool execution.
- `memory`: SQLite `SessionStore` for sessions and ordered chat messages.
- `cli`: argument parsing, config resolution, interactive and one-shot chat, session management.
