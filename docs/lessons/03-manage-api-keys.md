# Lesson 3: Manage API keys

LLM providers use two kinds of credentials, and mixing them up is a common first mistake.

| | Login | API key |
|---|---|---|
| Who uses it | You, in the provider's console | Your program |
| What it does | Creates and revokes API keys | Calls the model |
| Lifetime here | 15 minutes | Until revoked, or until the server restarts |
| Works on | `/console/keys` | `/v1/...` |

A program never needs your password. If a key leaks, you revoke that key and nothing else changes.

## In the browser

Open <http://127.0.0.1:8080/console>, log in and create a key. The full key is shown once, because the server keeps only a hash of it. The user is `admin` unless you set `IPSUM_CONSOLE_USER`. The password is the one in `IPSUM_CONSOLE_PASSWORD`, or the generated one in the startup output.

## With HTTP calls

Exchange the password for a token:

```bash
curl http://127.0.0.1:8080/console/login \
  -H "Content-Type: application/json" \
  -d '{"username": "admin", "password": "local-demo-password"}'
```

Copy `access_token` from the answer and use it to create a key:

```bash
TOKEN=paste-the-access-token-here
curl http://127.0.0.1:8080/console/keys \
  -H "Authorization: Bearer $TOKEN" \
  -H "Content-Type: application/json" \
  -d '{"name": "my chatbot"}'
```

`GET /console/keys` lists the keys, and `DELETE /console/keys/KEY_ID` revokes one.

The access token is a JWT: signed text that says who logged in and when the login ends. It is signed, not encrypted, so never put secrets in one.

## Replace a key without downtime

1. Create a second key.
2. Give it to your program and check that requests succeed.
3. Revoke the old key.

Do it in this order. If you revoke first, your program gets 401 errors until the new key is in place.

## If the login fails

- **401 `invalid_credentials`:** the user name or password is wrong. The server does not say which, so that an attacker learns nothing.
- **429 `too_many_login_attempts`:** there were five failed attempts within a minute. Wait for the number of seconds in `Retry-After`.
- **401 `invalid_session`:** the token expired, the server restarted, or you sent an API key instead. Log in again.

## Do not copy this password handling

This server hashes its one password with SHA-256, which is fast to compute. That is acceptable for long random keys and for a local simulator without a user database. A system with real users needs a slow password hash such as Argon2id, because people choose guessable passwords and a stolen database can be attacked offline.
