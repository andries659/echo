// A tiny ECHO bot: "!ping", a "/ping" command and two buttons.
// Needs Node 22, or Node 20 with --experimental-websocket.
//
//   ECHO_TOKEN=bot.… ECHO_URL=http://127.0.0.1:8787 node examples/ping-bot.mjs

const URL_BASE = (process.env.ECHO_URL ?? "http://127.0.0.1:8787").replace(/\/$/, "");
const TOKEN = process.env.ECHO_TOKEN;
if (!TOKEN) {
  console.error("Set ECHO_TOKEN to your bot's token.");
  process.exit(1);
}

if (typeof WebSocket === "undefined") {
  console.error("This Node has no WebSocket. Run it as: node --experimental-websocket examples/ping-bot.mjs");
  process.exit(1);
}

async function call(method, path, body) {
  const res = await fetch(`${URL_BASE}${path}`, {
    method,
    headers: { Authorization: `Bot ${TOKEN}`, "Content-Type": "application/json" },
    body: JSON.stringify(body),
  });
  if (!res.ok) console.error(`${method} ${path} failed:`, res.status, await res.text());
}

const send = (channelId, content, replyTo, buttons) =>
  call("POST", `/channels/${channelId}/messages`, { content, reply_to: replyTo, buttons });

function interaction(i) {
  if (i.kind === "command" && i.name === "ping") {
    void send(i.channel_id, `Pong, <@${i.user.id}>! ${i.args}`, i.reply_to, [
      { id: "again", label: "Ping again", style: "success" },
      { id: "close", label: "Close", style: "danger" },
    ]);
  } else if (i.kind === "button") {
    const content = i.button_id === "again" ? `Pong again, <@${i.user.id}>!` : "Closed.";
    // Editing replaces the buttons; an empty list removes them.
    const buttons = i.button_id === "close" ? [] : undefined;
    void call("PATCH", `/channels/${i.channel_id}/messages/${i.message_id}`, { content, buttons });
  }
}

let me = null;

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
      me = d.user.id;
      void call("PUT", "/users/@me/commands", [{ name: "ping", description: "Check the bot is awake", hint: "[anything]" }]);
      console.log(`Signed in as ${d.user.username}, in ${d.guilds.length} communities.`);
    } else if (op === "dispatch" && d.event.t === "interaction_create") {
      interaction(d.event.d);
    } else if (op === "dispatch" && d.event.t === "message_create") {
      const message = d.event.d;
      // Never answer yourself, or two bots can loop forever.
      if (message.author.id !== me && !message.author.bot && message.content.trim() === "!ping") {
        void send(message.channel_id, "Pong!", message.id);
      }
    }
  };
  ws.onclose = ({ code }) => {
    clearInterval(beat);
    // 4004: the token was reset or the bot deleted, so retrying is pointless.
    if (code === 4004) return console.error("The token is no longer valid.");
    console.log(`Disconnected (${code}); reconnecting in 5 s.`);
    setTimeout(connect, 5000);
  };
  ws.onerror = () => {};
}

connect();
