# ipsum-llm

Lightweight LLM API simulator written in Rust. Learn, build and test LLM integrations without paying for tokens.

It speaks the OpenAI Chat Completions format but contains no model: every answer is lorem ipsum. Everything around the text behaves like the real thing, including API keys, streaming, token usage and failures.

> **Status: early alpha.** The [specification](docs/specs/0001-first-version.md) describes v0.1.0. Rate and spend limits, the key management console and connection header timeouts are not built yet. Run it on your own machine only.

## Quick start

You need Git and Docker.

```bash
git clone https://github.com/prostosmirienie/ipsum-llm.git
cd ipsum-llm
docker build -t ipsum-llm .
docker run --rm --name ipsum -p 127.0.0.1:8080:8080 -e IPSUM_API_KEY=sk-ipsum-local-demo ipsum-llm
```

In a second terminal, watch an answer arrive token by token:

```bash
curl -N http://127.0.0.1:8080/v1/chat/completions \
  -H "Authorization: Bearer sk-ipsum-local-demo" \
  -H "Content-Type: application/json" \
  -d '{"model": "lorem-1", "stream": true, "messages": [{"role": "user", "content": "Hello!"}]}'
```

Any client with a configurable OpenAI base URL can use `http://127.0.0.1:8080/v1`.

## Fail on purpose

Use a model name such as `lorem-1-rate-limited`, `lorem-1-flaky` or `lorem-1-disconnect` to trigger a failure. Failure responses carry an `x-ipsum-learn` header linking to a lesson.

1. [Connect your first client](docs/lessons/01-connect-your-first-client.md)
2. [Handle failures](docs/lessons/02-handle-failures.md)

## Configuration

| Variable | Default | Meaning |
|---|---|---|
| `IPSUM_API_KEY` | generated | Key that clients must send, 16+ characters |
| `IPSUM_HOST` | `127.0.0.1` | Address to listen on (`0.0.0.0` in the container) |
| `IPSUM_PORT` | `8080` | Port to listen on |
| `IPSUM_TTFT_MS` | `300` | Delay before the first token |
| `IPSUM_TOKENS_PER_SECOND` | `40` | Output speed, `0` for no delay |
| `IPSUM_MAX_CONCURRENT` | `128` | Completions served at once |

Each variable also has a flag; see `ipsum-llm --help`. Token counts are approximate, so do not use them to estimate real bills.

## Development

```bash
cargo test
cargo clippy --all-targets -- -D warnings
```

`crates/ipsum-core` generates text and counts tokens without any I/O, and also compiles to WebAssembly. `crates/ipsum-server` is the HTTP server. Behaviour changes start in [`docs/specs`](docs/specs).

## Alternatives

If you need fixtures, load testing or many providers, look at [llmsim](https://github.com/chaliy/llmsim), [llmposter](https://github.com/SkillDoAI/llmposter) or [aimock](https://github.com/CopilotKit/aimock). `ipsum-llm` focuses on learning and a small footprint.

## Licence

[Apache License 2.0](LICENSE). Copyright 2026 Adam Goszka. Redistributions must keep the [NOTICE](NOTICE) file. Developed with AI assistance (Claude).
