# codewright

`codewright` is a small local coding agent written in Rust. It runs as a terminal CLI, talks to a locally hosted Ollama model, and gives the model a controlled set of structured tools for reading files, editing files, searching, running commands, creating Next.js apps, and validating work.

It is meant to be understandable portfolio code: the agent loop, JSON tool protocol, safety checks, approval model, and validation workflow are all explicit in the source.

## Motivation

I use MCP servers, coding agents, and custom skills every day. They are useful enough that they can start to feel like magic: the model decides to inspect a file, a tool gets called, a command runs, an edit happens, a test fails, and then the agent loops back around to repair it.

The missing piece I wanted to understand was how these coding tools actually work under the hood:

- How does an LLM decide to call a tool instead of answering normally?
- What does the tool-call protocol look like?
- How does the host validate model output before taking action?
- How are files read, edited, and written without giving the model unlimited access by default?
- How do shell commands get classified as safe, confirm-required, or blocked?
- What belongs in a system prompt for a coding agent?
- How does an agent recover when a build, test, command, or JSON response fails?

`codewright` is my small, local answer to those questions. It intentionally keeps the architecture visible: Ollama provides the model response, Rust parses strict JSON, the host dispatches safe tools, tool results go back into the conversation, and the loop continues until the model returns a final answer.

## Architecture

```text
terminal user
    |
    v
Rust CLI
    |
    +-- agent loop
    |     +-- system prompt + workspace summary
    |     +-- conversation history
    |     +-- strict JSON response parser
    |
    +-- Ollama client
    |     +-- POST /api/chat
    |     +-- format: json
    |
    +-- tool dispatcher
          +-- workspace path guard
          +-- filesystem tools
          +-- grep
          +-- shell runner + command classifier
          +-- project helpers
```

## Setup

Install Rust and Ollama, then start Ollama and pull the default model:

```bash
ollama serve
ollama pull qwen2.5-coder
```

Build and run the CLI:

```bash
cargo build
cargo run -- --model qwen2.5-coder
```

## CLI Usage

```bash
codewright
codewright --model qwen2.5-coder
codewright --ollama-url http://localhost:11434
codewright --cwd ./my-project
codewright --auto-approve
codewright --dry-run
codewright --yolo
codewright --max-iterations 20
codewright --temperature 0.2
```

Slash commands:

```text
/help
/exit
/clear
/cwd
/cwd path/to/project
/model
/model qwen2.5-coder
/tools
/context
```

## Tool Protocol

The model must respond with strict JSON only.

Final response:

```json
{
  "type": "final",
  "message": "Done. I created the app and verified it builds."
}
```

Tool call:

```json
{
  "type": "tool_call",
  "tool": "read_file",
  "args": {
    "path": "src/main.rs"
  }
}
```

Tool results always use:

```json
{
  "ok": true,
  "output": "..."
}
```

or:

```json
{
  "ok": false,
  "error": "..."
}
```

## Available Tools

- `list_dir` lists files and directories with compact metadata.
- `read_file` reads UTF-8 text files with output limits and binary rejection.
- `create_dir` creates a directory and any missing parent directories.
- `delete_file` deletes a file after approval, or immediately with `--auto-approve`.
- `write_file` writes full file content and creates parent directories.
- `edit_file` performs exact text replacement with ambiguity detection.
- `replace_line` replaces the line containing a substring, preserving indentation.
- `grep` recursively searches text files while skipping common generated directories.
- `run_shell` runs commands with timeout, output capture, approval checks, and dangerous command blocking.
- `change_dir` changes the internal current directory inside the workspace, or anywhere when `--yolo` is enabled.
- `current_dir` returns the current directory.
- `create_next_app` runs `npx create-next-app@latest` with TypeScript, Tailwind, ESLint, app router, `src/`, and alias defaults.
- `file_exists` checks whether a path exists.
- `git_diff` returns `git diff -- .` when inside a Git repository.
- `summarize_project` detects common project files and likely validation commands.

## Safety Model

At startup the CLI stores a workspace root and a current directory. In default workspace mode, every file path is resolved relative to the current directory, canonicalized through the workspace guard, and rejected if it escapes the workspace root. Paths containing `..` are rejected, and symlink escapes are rejected by canonical path checks.

`--yolo` enables explicit whole-computer path access. In this mode the file tools and `/cwd` can use absolute paths, `~` home paths, and parent-directory paths, so the agent can create folders and files outside the startup workspace. Shell command blocking still applies, and overwrite/dependency-install approval behavior is unchanged unless `--auto-approve` is also set.

Shell commands run inside the current directory. Safe validation commands can run directly. Dependency installs, project creation, and unknown commands require approval unless `--auto-approve` is set. Dangerous commands such as `sudo`, destructive `rm -rf` patterns, recursive ownership changes, device writes, shutdown commands, and `curl | sh` or `wget | sh` are blocked.

Use `--dry-run` to see what write and shell tools would do without mutating files or running commands.

Example yolo run:

```bash
cargo run -- --model qwen2.5-coder:3b --yolo
```

Then ask:

```text
Navigate to my Desktop folder and create a folder called hello-world with a Python hello world file.
```

For that task the expected tool pattern is `change_dir` to `~/Desktop`, `create_dir` for the folder, then `write_file` for the Python file. `create_next_app` is only for explicit Next.js requests.

## Benchmarks

Try these prompts after starting the CLI.

Create a Next.js app:

```text
create a new Next.js app called demo-app with TypeScript and Tailwind
```

Modify a homepage:

```text
change the homepage to say Hello from my local coding agent
```

Find metadata:

```text
find where metadata is defined
```

Generate a PDF resume:

```text
Create a professional one-page PDF resume for me using this information:
Name: Jane Developer
Role: Full-stack Developer
Experience:
- Built internal tools with Rust and TypeScript
- Created Next.js dashboards
- Automated reporting workflows
Skills: Rust, TypeScript, Next.js, Python, PostgreSQL
Education: Bachelor of Computer Science
```

Build a Rust CLI:

```text
Create a Rust CLI JSON pretty-printer with help text and tests.
```

## Example Session

```text
codewright> create a new Next.js app called demo-app with TypeScript and Tailwind
The agent wants to run: npx create-next-app@latest demo-app --ts --tailwind --eslint --app --src-dir --import-alias "@/*"
Approve? [y/N] y
Done. I created demo-app, changed into it, listed the generated files, and verified the app directory exists.
```

```text
codewright> find where metadata is defined
Done. Metadata is defined in src/app/layout.tsx.
```

## Development

Validation commands:

```bash
cargo fmt
cargo test
cargo clippy
cargo build
```

The tests cover path safety, edit behavior, grep ignores and limits, shell blocking and timeout behavior, JSON parsing, and the agent loop using a mocked model.

## Limitations

- The model is responsible for choosing useful tool calls; poor local model output may need retries.
- Tool calls are text JSON rather than native Ollama tool-calling.
- Shell classification is intentionally conservative and simple.
- PDF generation depends on what local tools the model discovers, unless it writes a minimal generator itself.
- The CLI keeps conversation history in memory only.

## Future Improvements

- Add persistent session transcripts.
- Add richer diff previews before edits.
- Add native structured tool schemas for models that support them.
- Add configurable allowlists for shell commands.
- Add token-aware context compaction.
