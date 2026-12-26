## Genkai

Genkai is a performant coding harness that swarms multiple Ai agents. It comes with a CLI and desktop app for OpenAI-compatible models.
It runs a ReAct-style coding loop, executes shell commands through the `bash_command` tool, and persists sessions in SQLite.


### Quick start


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

The CLI and desktop UI auto-discover `genkai.json` or `config.json` in the current directory. Use `--config <path>` to select a file explicitly. Copy `genkai.example.json` to get started.

Configure one or more OpenAI-compatible providers under `providers`:

```json
{
  "providers": [
    { "id": "openrouter", "api_key": "", "models": ["anthropic/claude-sonnet-4"] },
    { "id": "ollama", "name": "Ollama", "base_url": "http://localhost:11434/v1", "models": ["qwen2.5-coder:7b"] }
  ]
}
```

Provider ids match [models.dev](https://models.dev/) provider keys. Genkai fetches the models.dev catalog (cached in `.genkai/models.dev.json`) for provider display names, API base URLs, env key fallbacks such as `OPENROUTER_API_KEY`, and model metadata. Leave `models` empty to expose every model from the catalog for that provider. Providers with a custom `base_url` can use any id.

Use the **⚙ Providers & models** button at the bottom of the desktop sidebar to add, edit, delete, and save providers directly from the UI. Changes are written to the active config file (`genkai.json` by default).

Each agent column in the desktop UI has a model selector. The selected model is stored on the session and used for that agent's turns; other agents can run different models concurrently.

A project selects the working folder and adds folder context to the system prompt:

```bash
cargo run -p cli -- --config genkai.json --project demo chat \
  "Find and fix the failing tests"
```

Legacy `llm_provider` config remains supported. Provider resolution order:

- API key: `--api-key`, config, models.dev env var for named providers, `GENKAI_API_KEY`. Local base URLs get an `ollama` placeholder key.
- Base URL: `--base-url`, config, models.dev catalog, `GENKAI_BASE_URL`, `OLLAMA_HOST` (normalized to `/v1`), then the local default.
- Model: `--model`, first configured model, then the provider default.

### Persistent sessions

Sessions and full message history, including tool calls and outputs, are stored in `.genkai/sessions.db` by default. Override it with `--db <path>` or `GENKAI_DB`.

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
cargo run -p genkai-app -- --config genkai.json
```

The UI keeps a session sidebar on the left and a workspace of agent columns on the right. Each configured project appears as a workspace tab; the `local` workspace uses the current directory. Workspaces keep their own sessions, open agent columns, column order, and selection while sharing the global provider/model configuration. Use **+ Thread** to start a session in the active workspace, click a session to open it in a column, or use the column controls to select, focus, reorder, or close it. Edit the title field and click **Rename** to rename a session, or click **Delete** to remove it. Type a prompt and press Enter to send it (Shift+Enter inserts a newline) or click **Send**. Each column stores its own model selection and can run concurrently.

### Performance test

Run the headless many-agent load test with a local mock provider:

```bash
# Built-in test (64 concurrent agents)
cargo test -p genkai-app --bin genkai-app perf::tests::many_running_agents_performance -- --nocapture

# CLI mode (default 128 concurrent agents)
cargo run -p genkai-app -- --perf-test

# Override load and timing
cargo run -p genkai-app -- --perf-test --perf-agents 256 --perf-delay-ms 25 --perf-refresh-ms 25 --perf-timeout-secs 120
```

The test reports agent latency p50/p95/max and UI refresh cost, then fails if agents time out, fail, miss persisted messages, or exceed latency budgets.

### Crates

- `genkai-harness`: agent loop, provider config, project/folder context, tool execution (imported as `genkai`).
- `genkai-memory`: SQLite `SessionStore` for sessions and ordered chat messages (imported as `memory`).
- `cli`: argument parsing, config resolution, interactive and one-shot chat, session management.
- `genkai-app`: GPUI desktop client for chatting and managing persisted sessions across workspaces.


### TODO
- add harness
- add real configuration for models
- add auto mode and switch over free tier and compact context on limits hit
- improve perf
