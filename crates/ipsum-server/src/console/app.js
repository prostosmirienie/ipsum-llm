"use strict";

const byId = (id) => document.getElementById(id);

// Kept only in memory: reloading the page logs out, and no other script or
// later visitor can read it from browser storage.
let token = null;

function showMessage(text) {
  byId("message").textContent = text;
  byId("message").hidden = !text;
}

function showLogin(message = "") {
  token = null;
  byId("login").hidden = false;
  byId("keys").hidden = true;
  byId("logout").hidden = true;
  byId("created").hidden = true;
  byId("new-key").textContent = "";
  byId("example").textContent = "";
  byId("rows").replaceChildren();
  showMessage(message);
  byId("password").focus();
}

async function call(method, path, body) {
  const headers = {};
  if (token) headers.Authorization = `Bearer ${token}`;
  if (body) headers["Content-Type"] = "application/json";
  let response;
  try {
    response = await fetch(path, { method, headers, body: body && JSON.stringify(body) });
  } catch {
    throw new Error("The server does not respond. Check that it is running.");
  }
  if (response.status === 204) return null;
  const data = await response.json();
  if (response.ok) return data;
  if (data.error.code === "invalid_session") {
    showLogin();
    throw new Error("Your session has ended. Log in again.");
  }
  throw new Error(data.error.message);
}

// Runs an action once at a time and shows its error, if any.
function handle(element, event, action) {
  let busy = false;
  element.addEventListener(event, async (e) => {
    e.preventDefault();
    if (busy) return;
    busy = true;
    showMessage("");
    try {
      await action();
    } catch (error) {
      showMessage(error.message);
    } finally {
      busy = false;
    }
  });
}

function keyRow(key) {
  const row = document.createElement("tr");
  const created = new Date(key.created * 1000).toLocaleString();
  for (const text of [key.name, key.hint, created]) {
    row.insertCell().textContent = text;
  }
  const revoke = document.createElement("button");
  revoke.type = "button";
  revoke.className = "danger";
  revoke.textContent = "Revoke";
  revoke.setAttribute("aria-label", `Revoke ${key.name}`);
  // The second click confirms, because a revoked key cannot be restored.
  handle(revoke, "click", async () => {
    if (!revoke.dataset.armed) {
      revoke.dataset.armed = "true";
      revoke.textContent = "Confirm";
      revoke.setAttribute("aria-label", `Confirm revoking ${key.name}`);
      return;
    }
    await call("DELETE", `/console/keys/${encodeURIComponent(key.id)}`);
    await refresh();
  });
  row.insertCell().append(revoke);
  return row;
}

async function refresh() {
  const { data } = await call("GET", "/console/keys");
  byId("rows").replaceChildren(...data.map(keyRow));
  byId("empty").hidden = data.length > 0;
  byId("table").hidden = data.length === 0;
}

function exampleCommand(key) {
  return [
    `curl -N ${location.origin}/v1/chat/completions`,
    `-H "Authorization: Bearer ${key}"`,
    `-H "Content-Type: application/json"`,
    `-d '{"model":"lorem-1","stream":true,"messages":[{"role":"user","content":"Hello!"}]}'`,
  ].join(" \\\n  ");
}

handle(byId("login"), "submit", async () => {
  const password = byId("password");
  const credentials = { username: byId("username").value, password: password.value };
  password.value = "";
  token = (await call("POST", "/console/login", credentials)).access_token;
  await refresh();
  byId("login").hidden = true;
  byId("keys").hidden = false;
  byId("logout").hidden = false;
  byId("name").focus();
});

handle(byId("create"), "submit", async () => {
  const { key } = await call("POST", "/console/keys", { name: byId("name").value });
  byId("create").reset();
  byId("new-key").textContent = key;
  byId("example").textContent = exampleCommand(key);
  byId("created").hidden = false;
  await refresh();
});

for (const [button, source] of [["copy-key", "new-key"], ["copy-example", "example"]]) {
  const label = byId(button).textContent;
  handle(byId(button), "click", async () => {
    try {
      await navigator.clipboard.writeText(byId(source).textContent);
    } catch {
      throw new Error("The browser blocked copying. Select the text and copy it yourself.");
    }
    byId(button).textContent = "Copied";
    setTimeout(() => { byId(button).textContent = label; }, 2000);
  });
}

handle(byId("logout"), "click", async () => showLogin());
