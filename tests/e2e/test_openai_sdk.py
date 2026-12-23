"""End-to-end check with the official OpenAI SDK against a running server.

Expects IPSUM_URL (default http://127.0.0.1:8080/v1) and IPSUM_API_KEY.
"""

import os

import openai

URL = os.environ.get("IPSUM_URL", "http://127.0.0.1:8080/v1")
KEY = os.environ["IPSUM_API_KEY"]
MESSAGES = [{"role": "user", "content": "Hello!"}]


def client(**options):
    return openai.OpenAI(**{"base_url": URL, "api_key": KEY, "max_retries": 0, **options})


def check_completion():
    answer = client().chat.completions.create(model="lorem-1", messages=MESSAGES, max_tokens=20)
    assert answer.choices[0].message.content.startswith("Lorem ipsum")
    assert answer.choices[0].finish_reason == "length"
    assert answer.usage.completion_tokens == 20


def check_stream():
    chunks = list(
        client().chat.completions.create(
            model="lorem-1",
            messages=MESSAGES,
            stream=True,
            stream_options={"include_usage": True},
        )
    )
    text = "".join(c.choices[0].delta.content or "" for c in chunks if c.choices)
    assert text.startswith("Lorem ipsum") and text.endswith(".")
    assert chunks[-1].usage.completion_tokens > 0


def check_models():
    assert "lorem-1" in [model.id for model in client().models.list()]


def check_errors():
    for model, error in [
        ("lorem-1-rate-limited", openai.RateLimitError),
        ("lorem-1-server-error", openai.InternalServerError),
        ("no-such-model", openai.NotFoundError),
    ]:
        try:
            client().chat.completions.create(model=model, messages=MESSAGES)
        except error:
            continue
        raise AssertionError(f"{model} did not raise {error.__name__}")
    try:
        client(api_key="sk-ipsum-wrong-key-000").models.list()
    except openai.AuthenticationError:
        return
    raise AssertionError("a wrong key was accepted")


def check_retries_recover():
    answer = client(max_retries=2).chat.completions.create(model="lorem-1-flaky", messages=MESSAGES)
    assert answer.choices[0].message.content


def check_disconnect():
    stream = client().chat.completions.create(
        model="lorem-1-disconnect", messages=MESSAGES, stream=True
    )
    try:
        for _ in stream:
            pass
    except Exception as error:  # The SDK may surface its HTTP library's own type.
        print(f"  disconnect surfaced as {type(error).__name__}")
        return
    raise AssertionError("the broken stream ended without an error")


if __name__ == "__main__":
    for check in [
        check_completion,
        check_stream,
        check_models,
        check_errors,
        check_retries_recover,
        check_disconnect,
    ]:
        check()
        print(f"ok  {check.__name__}")
