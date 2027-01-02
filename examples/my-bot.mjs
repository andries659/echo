// Your bot. Add a command by adding a block to `commands` below, then restart.
//
//   ECHO_TOKEN='bot.…' node --experimental-websocket examples/my-bot.mjs

const URL_BASE = (process.env.ECHO_URL ?? "http://127.0.0.1:8787").replace(/\/$/, "");
const TOKEN = process.env.ECHO_TOKEN;

// ───────────────────────── your commands ─────────────────────────
//
// `args` is the text typed after the command and `user` is who used it.
// `reply` takes text, or { content, embeds, buttons }.

const commands = {
  hello: {
    description: "Say hello",
    run: ({ user, reply }) => reply(`Hello, <@${user.id}>!`),
  },
  
  rules: {
  description: "Show the lobby rules",
  run: ({ reply }) =>
    reply({
      embeds: [{ title: "Rules", description: "Be kind.\nNo spamming.", color: 0x57f287 }],
    }),
},

  lobby: {
    description: "Show a lobby card",
    hint: "[name]",
    run: ({ user, args, reply }) =>
      reply({
        embeds: [
          {
            title: args || "Lobby",
            description: "Waiting for players",
            color: 0x5865f2,
            fields: [
              { name: "Host", value: `<@${user.id}>`, inline: true },
              { name: "Players", value: "1/15", inline: true },
            ],
            footer: "Press Close when you're done",
          },
        ],
        buttons: [{ id: `close-${user.id}`, label: "Close Lobby", style: "danger" }],
      }),
  },
};

// Buttons: `id` is what you gave the button. `update` rewrites its message.
function button({ id, user, update }) {
  if (id.startsWith("close-")) {
    // Only the person who opened the lobby may close it.
    if (id !== `close-${user.id}`) return;
    return update({ content: "Lobby closed.", embeds: [], buttons: [] });
  }
}

// ───────────────────── the plumbing (leave as is) ─────────────────────

if (!TOKEN) throw new Error("Set ECHO_TOKEN to your bot's token.");
if (typeof WebSocket === "undefined") throw new Error("Run with: node --experimental-websocket examples/my-bot.mjs");

async function call(method, path, body) {
  const res = await fetch(`${URL_BASE}${path}`, {
    method,
    headers: { Authorization: `Bot ${TOKEN}`, "Content-Type": "application/json" },
    body: JSON.stringify(body),
  });
  if (!res.ok) console.error(`${method} ${path} failed:`, res.status, await res.text());
}

const message = (value) => (typeof value === "string" ? { content: value } : { content: "", ...value });

async function interaction(i) {
  const messages = `/channels/${i.channel_id}/messages`;
  if (i.kind === "command") {
    const reply = (value) => call("POST", messages, { ...message(value), reply_to: i.reply_to });
    await commands[i.name]?.run({ user: i.user, args: i.args, reply });
  } else {
    const update = (value) => call("PATCH", `${messages}/${i.message_id}`, message(value));
    await button({ id: i.button_id, user: i.user, update });
  }
}

function connect() {
  const ws = new WebSocket(`${URL_BASE.replace(/^http/, "ws")}/gateway`);
  let beat;
  const frame = (op, d) => ws.send(JSON.stringify(d === undefined ? { op } : { op, d }));
  ws.onmessage = ({ data }) => {
    const { op, d } = JSON.parse(data);
    if (op === "hello") {
      beat = setInterval(() => frame("heartbeat"), d.heartbeat_interval_ms);
      frame("identify", { access_token: TOKEN });
    } else if (op === "ready") {
      const list = Object.entries(commands).map(([name, c]) => ({ name, description: c.description, hint: c.hint }));
      void call("PUT", "/users/@me/commands", list);
      console.log(`Signed in as ${d.user.username} with ${list.length} commands.`);
    } else if (op === "dispatch" && d.event.t === "interaction_create") {
      // One broken command shouldn't stop the bot.
      interaction(d.event.d).catch((e) => console.error(e));
    }
  };
  ws.onclose = ({ code }) => {
    clearInterval(beat);
    if (code === 4004) return console.error("The token is no longer valid.");
    console.log(`Disconnected (${code}); reconnecting in 5 s.`);
    setTimeout(connect, 5000);
  };
  ws.onerror = () => {};
}

connect();
