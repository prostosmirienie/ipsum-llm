"""End-to-end check of the console page in Chrome, with the keys it creates.

Expects IPSUM_URL (default http://127.0.0.1:8080/v1) and IPSUM_CONSOLE_PASSWORD.
Set CHROME_PATH to use a browser other than the installed Chrome.
"""

import os

import openai
from playwright.sync_api import expect, sync_playwright

URL = os.environ.get("IPSUM_URL", "http://127.0.0.1:8080/v1")
CONSOLE = URL.removesuffix("/v1") + "/console"
PASSWORD = os.environ["IPSUM_CONSOLE_PASSWORD"]


def key_works(key):
    try:
        openai.OpenAI(base_url=URL, api_key=key, max_retries=0).models.list()
    except openai.AuthenticationError:
        return False
    return True


def log_in(page, password):
    page.get_by_label("Password").fill(password)
    page.get_by_role("button", name="Log in").click()


def check_console(page):
    page.goto(CONSOLE)
    log_in(page, "wrong-password")
    expect(page.get_by_role("alert")).to_have_text("Wrong user name or password.")
    log_in(page, PASSWORD)
    expect(page.get_by_role("row", name="Startup key")).to_be_visible()
    print("ok  log in")

    # The name is hostile on purpose: it must appear as text.
    name = "<img src=x onerror=alert(1)>"
    page.get_by_label("Name", exact=True).fill(name)
    page.get_by_role("button", name="Create key").click()
    row = page.get_by_role("row").filter(has_text=name)
    expect(row).to_be_visible()
    key = page.locator("#new-key").inner_text()
    assert key.startswith("sk-ipsum-") and key_works(key)
    assert key in page.locator("#example").inner_text()
    print("ok  create a key and use it with the OpenAI SDK")

    row.get_by_role("button").click()
    assert key_works(key), "one click must not revoke"
    row.get_by_role("button", name="Confirm").click()
    expect(row).to_have_count(0)
    assert not key_works(key)
    print("ok  revoke the key")

    page.get_by_role("button", name="Log out").click()
    expect(page.get_by_label("Password")).to_be_visible()
    assert key not in page.content()
    print("ok  log out")


if __name__ == "__main__":
    with sync_playwright() as playwright:
        path = os.environ.get("CHROME_PATH")
        browser = playwright.chromium.launch(
            executable_path=path, channel=None if path else "chrome"
        )
        page = browser.new_page()
        problems = []
        page.on("pageerror", lambda error: problems.append(str(error)))
        page.on(
            "console",
            lambda message: problems.append(message.text)
            if "Content Security Policy" in message.text
            else None,
        )
        check_console(page)
        browser.close()
        assert not problems, problems
