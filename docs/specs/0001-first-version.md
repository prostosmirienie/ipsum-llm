# Spec 0001: First version (v0.1.0)

- **Status:** Draft. The learning-tool direction is approved; details are open for review
- **Author:** Adam
- **Date:** 2026-12-23
- **Name:** `ipsum-llm`

## 1. Summary

`ipsum-llm` is a small server that behaves like a commercial LLM API but contains no model. It answers with lorem ipsum. Everything around the text is realistic: authentication, streaming, token usage, rate limits, spend limits, errors and latency.

It lets people learn and test LLM integration without paying for an API, without a GPU and without risking a surprise bill.

## 2. Problem and audience

Most of the difficulty in integrating an LLM is not in the prompt. It is in key handling, streaming, retries, limits, timeouts and cost control. Practising these against a paid API costs money, and the interesting failures are hard to trigger on purpose.

| Audience | What they need |
|---|---|
| Learner | A safe API to connect to, and an explanation of what just happened |
| Teacher | The same behaviour on every student's laptop, with no accounts to buy |
| Developer | A predictable stand-in for local work and CI |

## 3. Existing tools and our position

This space is not empty. Checked on 2026-12-23, from each project's README:

| Project | Overlap with us | Main focus |
|---|---|---|
| [llmsim](https://github.com/chaliy/llmsim) (Rust) | High: lorem ipsum generator, streaming, latency, error injection | Load testing and CI |
| [llmposter](https://github.com/SkillDoAI/llmposter) (Rust, AGPL-3.0) | High: streaming, failures, bearer tokens, mock OAuth | Fixture-driven tests |
| [aimock](https://github.com/CopilotKit/aimock) (TypeScript, MIT) | Medium: many providers and protocols | Test infrastructure for AI apps |
| [mockllm](https://pypi.org/project/mockllm/) (Python) | Medium: OpenAI and Anthropic formats | Simple mock responses |

A plain "lorem ipsum API in Rust" would therefore duplicate existing work. We do not try to beat these tools on provider coverage. We differ in three ways:

1. **Teaching comes first.** Every simulated failure links to a short lesson that explains the cause and the correct client reaction.
2. **The whole provider experience.** A learner signs in, creates an API key, uses it, hits a limit and revokes it, as with a real provider.
3. **A tiny, measured footprint, and a core that can run in the browser.** The generation code compiles to WebAssembly, so a later version can run fully client-side on a static page.

The README must link to these projects and say when they are the better choice.

## 4. Scope

### In v0.1.0

- OpenAI-compatible Chat Completions, with and without streaming
- Model listing
- API keys, plus a one-user console (API and page) to manage them
- Rate limits, simulated spend limits, latency and on-demand failures
- Lessons, a container image and a full test and release pipeline

### Not in v0.1.0

| Later version | Feature |
|---|---|
| v0.2 | Browser demo (WebAssembly, static hosting), Anthropic Messages, OpenAI Responses, deterministic embeddings for RAG practice |
| v0.3 | ELIZA-style conversational model and a web chat with a model switcher |
| To be researched | Hugging Face presence (demo and model card), OAuth 2.0 flows, tool calling, structured output |

Persistent storage, multiple users, real inference and billing are non-goals.

## 5. Functional requirements

"Must" marks a requirement that a test has to prove. Each requirement ID is referenced by its issue, pull request and tests.

### 5.1 Chat completions

| ID | Requirement |
|---|---|
| FR-01 | `POST /v1/chat/completions` must return a `chat.completion` object that the official OpenAI Python and JavaScript SDKs parse without changes other than base URL and key. |
| FR-02 | With `"stream": true`, the server must send server-sent events holding `chat.completion.chunk` objects: first the assistant role, then content, then a chunk with `finish_reason`, then `data: [DONE]`. |
| FR-03 | With `stream_options.include_usage`, a final chunk with empty `choices` and the total `usage` must precede `[DONE]`; earlier chunks carry `usage: null`. |
| FR-04 | `max_completion_tokens`, or the older `max_tokens`, must cap the output. A capped answer ends with `finish_reason: "length"`, any other with `"stop"`. If both are sent, `max_completion_tokens` wins. |
| FR-05 | The same request with the same `seed` must produce the same text. Without `seed`, the text varies. |
| FR-06 | If the client disconnects, generation for that request must stop and its resources must be released. |
| FR-07 | Unknown parameters, and known ones without effect such as `temperature` or `tools`, must be accepted. The `x-ipsum-ignored-params` response header lists their names. |
| FR-08 | Requests the server cannot honour honestly must get a 400 that names the parameter: `n` above 1, a JSON `response_format`, and non-text content. |

### 5.2 Models and tokens

| ID | Requirement |
|---|---|
| FR-09 | `GET /v1/models` and `GET /v1/models/{id}` must list `lorem-1` and the failure models from FR-17. An unknown model returns 404 with code `model_not_found`. |
| FR-10 | Token counts must come from one built-in approximate tokenizer: a token is up to six letters or digits with an optional leading space, or one other character. `completion_tokens` must equal the number of tokens sent. |

Real tokenizers ship large vocabularies that would use much of our size budget. The documentation must say that counts are approximate and unsuitable for estimating real bills.

### 5.3 Authentication and console

| ID | Requirement |
|---|---|
| FR-11 | Every `/v1` endpoint must require `Authorization: Bearer <key>`. A missing, wrong or revoked key returns 401. |
| FR-12 | At startup the server must accept one API key from configuration. If none is set, it generates one and prints it once to the terminal. |
| FR-13 | `POST /console/login` must exchange the configured username (default `admin`) and password for a signed JWT that expires after 15 minutes. If no password is configured, one is generated and printed once. The signing key is new on every start, so a restart ends all sessions. |
| FR-14 | With that JWT, `/console/keys` must allow creating, listing and revoking API keys. A full key is shown only at creation. API keys do not work on the console, and JWTs do not work on `/v1`. A revoked key fails from the next request on; a stream that is already running finishes. The startup key can be revoked too, but a configured one returns on restart. |
| FR-24 | `GET /console` must serve a page for logging in and for creating, copying and revoking keys. It is part of the binary, loads nothing from other hosts and keeps the JWT only in memory, so reloading the page logs out. |

All accounts, keys and counters live in memory and disappear on restart. This is intended.

### 5.4 Realistic operation

| ID | Requirement |
|---|---|
| FR-15 | Each key must have request-per-minute and token-per-minute limits. Responses carry the `x-ratelimit-*` headers used by OpenAI. Exceeding a limit returns 429 with `Retry-After`, and waiting that long must be enough to succeed. |
| FR-16 | Each key can have a simulated spend limit, based on configurable fictional prices. Responses show the simulated cost in `x-ipsum-cost`. An exhausted limit returns a 429 whose code differs from a rate limit, because retrying does not help. |
| FR-17 | Failures must be available on demand through the model name, so that any client can trigger them without custom headers (table below). |
| FR-18 | Time to first token and tokens per second must be configurable, including zero delay for CI. |
| FR-19 | Every response must carry `x-request-id`. Every error uses the OpenAI shape: `error.message`, `type`, `param`, `code`. |
| FR-20 | Every error caused by a limit, a failure model or authentication must carry an `x-ipsum-learn` header with the URL of the matching lesson. |

| Model name | Behaviour |
|---|---|
| `lorem-1-rate-limited` | 429 with `Retry-After` |
| `lorem-1-server-error` | 500 |
| `lorem-1-overloaded` | 503 with `Retry-After` |
| `lorem-1-slow` | Long wait before the first token |
| `lorem-1-disconnect` | Connection drops in the middle of the stream |
| `lorem-1-flaky` | Fails twice, then succeeds, counted per key |

### 5.5 Operations

| ID | Requirement |
|---|---|
| FR-21 | `GET /healthz` must report liveness without authentication. The binary must have a `healthcheck` subcommand, because the container has no shell. |
| FR-22 | Configuration must come from command-line flags and `IPSUM_*` environment variables. Flags win. Invalid values stop startup with a clear message. |
| FR-23 | On `SIGTERM` the server must stop accepting requests and give active streams up to 10 seconds to finish. |

## 6. Quality requirements

### 6.1 Footprint and performance

| ID | Budget | How it is checked |
|---|---|---|
| NFR-01 | Release binary under 5 MB | CI on every pull request |
| NFR-02 | Container image under 10 MB uncompressed | CI on every pull request |
| NFR-03 | Memory under 10 MB when idle and with 100 concurrent streams | CI load script reading resident memory |
| NFR-04 | No measurable CPU use when idle | Release checklist |

These budgets were checked with a throwaway prototype using the same main libraries (Axum, Tokio, JSON logging) on x86-64 Linux:

| Measurement | Result |
|---|---|
| Stripped binary | 1.9 MB |
| Memory, idle | 3.7 MB |
| Peak memory, 100 concurrent streams | 5.6 MB |
| Peak memory, 1,000 concurrent streams | 19.2 MB |

The prototype lacked authentication, limits and the console, so the real server will use more. The 10 MB budget does not hold at 1,000 streams. The default limit is therefore 128 concurrent streams; above it the server answers 503. Users can raise it.

### 6.2 Security

| ID | Requirement |
|---|---|
| NFR-05 | The server listens on `127.0.0.1` by default. Documentation publishes the container port on localhost only. |
| NFR-06 | API keys come from the operating system's secure random source, are stored only as SHA-256 hashes and are compared in constant time. |
| NFR-07 | After five failed logins within a minute, further attempts get a 429 with `Retry-After` until that minute ends. Configured passwords need at least 16 characters. |
| NFR-08 | Prompts, passwords, tokens and keys never appear in logs. The one-time startup output in FR-12 and FR-13 is the only exception. |
| NFR-09 | Body size (1 MB), header read time, request duration, output length and the number of keys (100) all have limits. |
| NFR-10 | Our own code contains no `unsafe`. Cross-origin browser access is off unless configured. |
| NFR-11 | The container runs as a non-root user and works with a read-only filesystem. |
| NFR-12 | CI fails on known vulnerable dependencies and on licences outside an approved list. |

A fast hash is acceptable for API keys because they are long and random. Slow password hashing such as Argon2 is left out on purpose: its commonly recommended settings use about 19 MB per login, and there is no password database to protect. A lesson must explain this, so that nobody copies the approach into a system with real users.

The server speaks plain HTTP. Anyone exposing it beyond localhost must put a TLS proxy in front.

## 7. Architecture

```text
HTTP client, SDK, IDE or CLI
        |
        v
+---------------- ipsum-server ----------------+
| limits -> auth -> rate and spend -> handler  |
|                                     |        |
| in-memory state: keys, counters     |        |
+-------------------------------------|--------+
                                      v
                    +----------- ipsum-core -----------+
                    | tokenizer, generator, fault plan |
                    | no network, no clock, no async   |
                    +----------------------------------+
```

- **`ipsum-core`** is a pure library. Randomness is passed in as a seed. It must also compile to `wasm32-unknown-unknown`; CI checks this from the first milestone.
- **`ipsum-server`** holds everything that touches the outside world: HTTP, time, authentication, state and configuration. It produces the single binary.
- API formats are translated at the edge of `ipsum-server`. Adding Anthropic Messages later must not change `ipsum-core`.

**Concurrency.** Tokio handles all connections. Streams are produced token by token as the client reads, so a slow client does not fill memory. Shared state sits behind short locks that are never held while waiting.

### Technology

| Area | Choice | Reason |
|---|---|---|
| Language | Rust, stable | No garbage collector, memory safety, WebAssembly support |
| HTTP | Axum on Tokio | Widely used, MIT licensed, small in the prototype |
| Command line | clap | Standard choice; reads flags and environment variables |
| JWT | jsonwebtoken | Established library; we do not write our own cryptography |
| Container | Docker, multi-stage, static binary on a minimal base | Works with Docker and Podman |

Exact versions are pinned in `Cargo.lock`.

## 8. Testing

| Level | What it proves | When |
|---|---|---|
| Unit | Tokenizer, generator, limit arithmetic | Every pull request |
| Property | Joined tokens equal the text; output never exceeds its cap; the parser never panics | Every pull request |
| Integration | Each endpoint, error and header, in process with controlled time | Every pull request |
| Concurrency | Parallel requests never exceed a limit or lose a revocation | Every pull request |
| End to end | Official OpenAI Python and JavaScript SDKs, and the console page in a real browser, against the built container | Every pull request |
| Footprint | NFR-01 to NFR-03 | Every pull request |
| Fuzzing | Request parsing under malformed input | Weekly |

Tests use zero latency or simulated time, so the suite stays fast. No test calls a real LLM provider.

## 9. Development process

1. A behaviour change starts with a change to a spec in `docs/specs/`.
2. Significant technical choices are recorded as short decision records in `docs/adr/`.
3. Each requirement becomes a GitHub issue with acceptance criteria.
4. Work happens on short branches and reaches `main` only through a pull request with green CI.
5. Commits follow Conventional Commits. Releases follow Semantic Versioning and have a changelog.
6. CI runs formatting, Clippy with warnings as errors, all tests, dependency checks and the WebAssembly build.
7. AI assistance is disclosed in the README and in commit trailers.

## 10. Milestones

Each milestone ends in something that can be run and shown.

| Milestone | Contents | Done when |
|---|---|---|
| M1: Foundation | Repository, CI, both crates, `/healthz`, container | FR-21 to FR-23 and NFR-01, 02, 10, 11 and 12 pass |
| M2: Talking API | Chat completions, streaming, models, startup key | FR-01 to FR-12, FR-18, FR-19, NFR-03, 05, 06, 08 and 09 pass; one IDE or CLI client is connected by hand |
| M3: Real-world trouble | Limits, spend, failure models, first lessons | FR-15 to FR-17 and FR-20 pass |
| M4: Console and release | Login, key management, console page, remaining lessons, README | FR-13, FR-14, FR-24, NFR-04 and 07 pass; v0.1.0 is published |

### Lessons in v0.1.0

1. Connect your first client
2. Streaming and disconnects
3. Rate limits, `Retry-After` and backoff with jitter
4. Spend limits, and why some 429 errors must not be retried
5. Keeping, rotating and revoking API keys

## 11. Licence and authorship

**Proposal: Apache License 2.0 with a `NOTICE` file naming the author.**

- Anyone redistributing the project or a derivative must keep the copyright notices and the attributions in `NOTICE`.
- It also covers patents and is familiar to companies, which helps a portfolio project.

No licence can make removing a name technically impossible. The licence makes it a breach, and the public Git history is evidence of who wrote what. Apache 2.0 does not require others to show the author's name in their user interface.

AGPL-3.0 is the stricter alternative: modified versions offered over a network must publish their source. Some companies avoid AGPL code, which would reduce adoption.

## 12. Risks

| Risk | Response |
|---|---|
| The project looks like a copy of existing tools | Keep teaching and footprint as the test for every new feature |
| The OpenAI format changes | End-to-end tests use official SDKs, updated by automated pull requests |
| The author is new to Rust | Small pull requests, explained decisions, no clever code without a reason |
| Users trust token counts or costs as real | Clear wording in documentation; prices are fictional |

## 13. Open decisions

| # | Decision | Proposal |
|---|---|---|
| 1 | Licence | Apache-2.0 with `NOTICE` (already in the repository) |
| 2 | Final name | `ipsum-llm`; unused on crates.io on 2026-12-23 |

## References

- [OpenAI: Chat Completions streaming events](https://developers.openai.com/api/reference/resources/chat/subresources/completions/streaming-events)
- [OpenAI: API overview and response headers](https://developers.openai.com/api/reference/overview)
- [OpenAI: Error codes](https://developers.openai.com/api/docs/guides/error-codes)
- [Apache License 2.0](https://www.apache.org/licenses/LICENSE-2.0)
