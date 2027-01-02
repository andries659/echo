// The ECHO developer portal. Plain DOM code: names and other people's text
// are only ever set as text, never parsed as HTML.
"use strict";

const root = document.getElementById("app");
const KEY = "echo.portal.session";
let session = null;
try { session = JSON.parse(sessionStorage.getItem(KEY)); } catch { /* signed out */ }

function keep(value) {
  session = value;
  try {
    if (value) sessionStorage.setItem(KEY, JSON.stringify(value));
    else sessionStorage.removeItem(KEY);
  } catch { /* stays signed in until the tab reloads */ }
}

/** h("button", {class: "primary", onclick}, "Save") */
function h(tag, props, ...children) {
  const el = document.createElement(tag);
  for (const [k, v] of Object.entries(props || {})) {
    if (k.startsWith("on")) el.addEventListener(k.slice(2), v);
    else if (v !== false && v != null) el.setAttribute(k, v === true ? "" : v);
  }
  el.append(...children.flat(Infinity).filter((c) => c != null && c !== false));
  return el;
}

let noteTimer;
function note(text, bad) {
  const el = document.getElementById("note");
  el.textContent = text;
  el.className = bad ? "bad" : "";
  el.hidden = false;
  clearTimeout(noteTimer);
  noteTimer = setTimeout(() => { el.hidden = true; }, 5000);
}

/** Run an action from a button or form, showing what went wrong. */
const run = (action) => async (event) => {
  event?.preventDefault();
  const button = event?.submitter ?? (event?.currentTarget instanceof HTMLButtonElement ? event.currentTarget : null);
  if (button) button.disabled = true;
  try {
    await action(event);
  } catch (e) {
    note(e.message, true);
  }
  if (button) button.disabled = false;
};

async function send(method, path, body) {
  const headers = {};
  if (session) headers.Authorization = `Bearer ${session.access_token}`;
  const raw = body instanceof Blob;
  if (body !== undefined && !raw) headers["Content-Type"] = "application/json";
  return fetch(path, { method, headers, body: body === undefined || raw ? body : JSON.stringify(body) });
}

let refreshing = null;
async function refresh() {
  const res = await fetch("/auth/refresh", {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({ refresh_token: session.refresh_token }),
  });
  if (!res.ok) return false;
  keep(await res.json());
  return true;
}

async function api(method, path, body) {
  let res = await send(method, path, body);
  if (res.status === 401 && session) {
    // One refresh at a time: the old refresh token stops working once used.
    refreshing ??= refresh().finally(() => { refreshing = null; });
    if (await refreshing) res = await send(method, path, body);
    else {
      keep(null);
      signIn();
    }
  }
  if (!res.ok) {
    const error = await res.json().catch(() => null);
    throw new Error(error?.message ?? `The server answered ${res.status}.`);
  }
  return res.status === 204 ? null : res.json();
}

function signIn() {
  const email = h("input", { type: "email", autocomplete: "username", required: true });
  const password = h("input", { type: "password", autocomplete: "current-password", required: true });
  const submit = run(async () => {
    keep(null);
    keep(await api("POST", "/auth/login", {
      email: email.value,
      password: password.value,
      device_name: "Developer portal",
      platform: "Web",
    }));
    await home();
  });
  root.replaceChildren(h("div", { class: "signin" },
    h("h1", {}, "ECHO Developer Portal"),
    h("p", { class: "muted" }, "Sign in with your ECHO account."),
    h("form", { onsubmit: submit },
      h("label", {}, "Email", email),
      h("label", {}, "Password", password),
      h("button", { class: "primary" }, "Sign in"))));
}

function header() {
  const out = run(async () => {
    await api("POST", "/auth/logout").catch(() => {});
    keep(null);
    signIn();
  });
  return h("header", {},
    h("strong", {}, "ECHO Developer Portal"),
    h("button", { onclick: run(home) }, "Applications"),
    h("button", { onclick: out }, "Sign out"));
}

function picture(user) {
  return user.avatar_url
    ? h("img", { class: "avatar", src: user.avatar_url, alt: "" })
    : h("span", { class: "avatar" }, user.username.slice(0, 1).toUpperCase());
}

/** The list of your applications (each is one bot). */
async function home() {
  const bots = await api("GET", "/users/@me/bots");
  const profiles = await Promise.all(bots.map((b) => api("GET", `/users/@me/bots/${b.id}/profile`)));
  const name = h("input", { maxlength: 32, required: true, placeholder: "my_bot" });
  const create = run(async () => {
    const made = await api("POST", "/users/@me/bots", { username: name.value.trim() });
    await application(made.bot.id, "bot", made.token);
  });
  root.replaceChildren(header(), h("main", {},
    h("h1", {}, "Applications"),
    h("p", { class: "muted" }, "Each application has one bot, run by your own code."),
    h("form", { class: "card", onsubmit: create },
      h("label", {}, "New application (the bot's username)", name),
      h("button", { class: "primary" }, "New application")),
    h("div", { class: "grid" }, profiles.map((p) =>
      h("button", { class: "app", onclick: run(() => application(p.id, "general")) }, picture(p), p.username)))));
}

const TABS = [["general", "General Information"], ["bot", "Bot"], ["install", "Installation"], ["commands", "Commands"]];

async function application(id, tab, token) {
  const user = await api("GET", `/users/@me/bots/${id}/profile`);
  const page = { general, bot: botPage, install, commands }[tab];
  const body = await page(user, token);
  root.replaceChildren(header(), h("div", { class: "layout" },
    h("nav", { "aria-label": user.username }, TABS.map(([key, label]) =>
      h("button", { "aria-current": key === tab ? "page" : false, onclick: run(() => application(id, key)) }, label))),
    h("main", {}, body)));
}

function imagePicker(user, kind, label) {
  const path = `/users/@me/bots/${user.id}/${kind}`;
  const upload = run(async (event) => {
    const file = event.target.files[0];
    if (!file) return;
    if (file.size > 8 * 1024 * 1024) throw new Error("Images can be up to 8 MB.");
    await api("PUT", path, file);
    note(`${label} updated.`);
    await application(user.id, "general");
  });
  const clear = run(async () => {
    await api("DELETE", path);
    await application(user.id, "general");
  });
  const url = user[`${kind}_url`];
  return h("div", {},
    h("label", {}, label, h("input", { type: "file", accept: "image/png,image/jpeg,image/webp,image/gif", onchange: upload })),
    url && h("p", {}, h("button", { type: "button", onclick: clear }, `Remove ${label.toLowerCase()}`)));
}

function general(user) {
  const display = h("input", { maxlength: 32, value: user.display_name ?? "" });
  const bio = h("textarea", { maxlength: 190, rows: 3 }, user.bio ?? "");
  const save = run(async () => {
    await api("PATCH", `/users/@me/bots/${user.id}/profile`, { display_name: display.value, bio: bio.value });
    note("Saved.");
  });
  return [
    h("h1", {}, "General Information"),
    h("p", { class: "muted" }, "Application ID: ", h("code", {}, user.id)),
    h("div", { class: "card" },
      user.banner_url && h("img", { class: "banner", src: user.banner_url, alt: "" }),
      picture(user),
      imagePicker(user, "avatar", "Profile picture"),
      imagePicker(user, "banner", "Banner")),
    h("form", { class: "card", onsubmit: save },
      h("label", {}, "Display name", display),
      h("label", {}, "Description", bio),
      h("button", { class: "primary" }, "Save changes")),
  ];
}

function botPage(user, token) {
  const username = h("input", { maxlength: 32, required: true, value: user.username });
  const emoji = h("input", { value: user.status_emoji ?? "" });
  const text = h("input", { maxlength: 100, value: user.status_text ?? "" });
  const save = run(async () => {
    await api("PATCH", `/users/@me/bots/${user.id}/profile`, {
      username: username.value.trim(),
      status_emoji: emoji.value,
      status_text: text.value,
    });
    note("Saved.");
  });
  const presence = h("select", { onchange: run(async () => {
    await api("PUT", `/users/@me/bots/${user.id}/presence`, { status: presence.value });
    note("Presence updated.");
  }) }, [["online", "Online"], ["idle", "Idle"], ["dnd", "Do not disturb"], ["invisible", "Invisible"]]
    .map(([value, label]) => h("option", { value, selected: user.presence_pref === value }, label)));

  const reset = run(async () => {
    if (!confirm("Reset the token? The old one stops working at once.")) return;
    const made = await api("POST", `/users/@me/bots/${user.id}/token`);
    await application(user.id, "bot", made.token);
  });
  const remove = run(async () => {
    if (!confirm(`Delete ${user.username}? It leaves every community; its messages stay.`)) return;
    await api("DELETE", `/users/@me/bots/${user.id}`);
    await home();
  });
  const copy = run(async () => {
    await navigator.clipboard.writeText(token);
    note("Token copied.");
  });

  return [
    h("h1", {}, "Bot"),
    h("div", { class: "card" },
      h("h2", {}, "Token"),
      token
        ? [h("p", { class: "muted" }, "Copy it now; it won't be shown again. Anyone who has it controls the bot."),
           h("p", {}, h("code", {}, token))]
        : h("p", { class: "muted" }, "For safety the token is only shown when it is made."),
      h("div", { class: "row" },
        // Clipboard access needs https or localhost; elsewhere, select the text.
        token && navigator.clipboard && h("button", { class: "primary", onclick: copy }, "Copy"),
        h("button", { onclick: reset }, "Reset token"))),
    h("form", { class: "card", onsubmit: save },
      h("label", {}, "Username", username),
      h("label", {}, "Status emoji", emoji),
      h("label", {}, "Status text", text),
      h("button", { class: "primary" }, "Save changes")),
    h("div", { class: "card" },
      h("label", {}, "Presence", presence),
      h("p", { class: "muted" }, "A bot only shows as online while its program is connected.")),
    h("div", { class: "card" }, h("h2", {}, "Delete application"), h("button", { class: "danger", onclick: remove }, "Delete")),
  ];
}

const MANAGE_GUILD = 1n << 9n;
const ADMINISTRATOR = 1n << 40n;

async function install(user) {
  const guilds = (await api("GET", "/users/@me/guilds"))
    .filter((g) => (BigInt(g.permissions) & (MANAGE_GUILD | ADMINISTRATOR)) !== 0n);
  const pick = h("select", {}, guilds.map((g) => h("option", { value: g.id }, g.name)));
  const add = run(async () => {
    await api("POST", `/guilds/${pick.value}/bots`, { bot_id: user.id });
    note(`${user.username} is in ${pick.selectedOptions[0].textContent}.`);
  });
  return [
    h("h1", {}, "Installation"),
    h("p", { class: "muted" }, "Add your bot to a community where you have Manage Server, then give it roles there."),
    guilds.length
      ? h("form", { class: "card", onsubmit: add }, h("label", {}, "Community", pick), h("button", { class: "primary" }, "Add bot"))
      : h("p", {}, "You don't manage any community yet."),
  ];
}

async function commands(user) {
  const list = await api("GET", `/users/@me/bots/${user.id}/commands`);
  return [
    h("h1", {}, "Commands"),
    h("p", { class: "muted" }, "Your bot registers these itself with PUT /users/@me/commands."),
    list.length
      ? list.map((c) => h("div", { class: "card" },
          h("h2", {}, `/${c.name} ${c.hint ?? ""}`),
          h("p", { class: "muted" }, c.description)))
      : h("p", {}, "None yet. Run your bot to register some."),
  ];
}

if (session) home().catch((e) => { note(e.message, true); if (!session) signIn(); });
else signIn();
