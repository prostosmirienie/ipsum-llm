# Lesson 1: Connect your first client

Every commercial LLM API needs three settings: a **base URL**, an **API key** and a **model name**. For `ipsum-llm` they are:

| Setting | Value |
|---|---|
| Base URL | `http://127.0.0.1:8080/v1` |
| API key | The one you set in `IPSUM_API_KEY`, the one printed at startup, or one you [created in the console](03-manage-api-keys.md) |
| Model | `lorem-1` |

With the official Python SDK:

```python
import os
from openai import OpenAI

client = OpenAI(base_url="http://127.0.0.1:8080/v1", api_key=os.environ["IPSUM_API_KEY"])
answer = client.chat.completions.create(
    model="lorem-1",
    messages=[{"role": "user", "content": "Hello!"}],
)
print(answer.choices[0].message.content)
print(answer.usage)
```

To move to a real provider later, change the three settings. The code stays the same.

## If you got a 401

A 401 means the server does not accept your key. Retrying cannot help.

- The header must be exactly `Authorization: Bearer YOUR_KEY`.
- Someone may have revoked the key in the console.
- A generated key changes every time the server restarts. Set `IPSUM_API_KEY` to keep it.

## Good habits

- Read the key from an environment variable. Never write it in source code.
- Add `.env` files to `.gitignore` before your first commit.
