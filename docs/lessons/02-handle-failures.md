# Lesson 2: Handle failures

Real LLM APIs fail regularly. Good clients know which failures to retry.

| Status | Meaning | What to do |
|---|---|---|
| 400, 404 | Your request is wrong | Fix it. Do not retry. |
| 401 | Your key is wrong | Fix the key. Do not retry. |
| 429 | You are sending too much | Wait for `Retry-After`, then retry |
| 500 | The provider had a problem | Retry with growing delays |
| 503 | The provider is overloaded | Wait for `Retry-After`, then retry |

Without `Retry-After`, double the delay after each attempt and add a small random part. The random part, called jitter, stops many clients from retrying at the same moment. Always limit the number of attempts.

## Try it

Choose a failure by its model name:

| Model | What happens |
|---|---|
| `lorem-1-rate-limited` | Always 429 |
| `lorem-1-server-error` | Always 500 |
| `lorem-1-overloaded` | Always 503 |
| `lorem-1-flaky` | Fails twice, then succeeds |
| `lorem-1-slow` | Waits 10 extra seconds before the first token |
| `lorem-1-disconnect` | Drops the connection during the answer |

The official OpenAI SDK retries twice by default, so `lorem-1-flaky` appears to work at once. Set `max_retries=0` to see the errors it was hiding.

## Broken streams

After a stream starts, the status is already 200, so a later failure cannot change it. A stream is complete only if you received a `finish_reason`. Without one, treat the text as partial.
