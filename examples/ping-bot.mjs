// A tiny ECHO bot: answers "!ping" with "Pong!". Needs Node 22 or newer.
//
//   ECHO_TOKEN=bot.… ECHO_URL=http://127.0.0.1:8787 node examples/ping-bot.mjs

const URL_BASE = (process.env.ECHO_URL ?? "http://127.0.0.1:8787").replace(/\/$/, "");
const TOKEN = process.env.ECHO_TOKEN;
if (!TOKEN) {
  console.error("Set ECHO_TOKEN to your bot's token.");
  process.exit(1);
}

async function send(channelId, content, replyTo) {
  const res = await fetch(`${URL_BASE}/channels/${channelId}/messages`, {
    method: "POST",
    headers: { Authorization: `Bot ${TOKEN}`, "Content-Type": "application/json" },
    body: JSON.stringify({ content, reply_to: replyTo }),
  });
  if (!res.ok) console.error("send failed:", res.status, await res.text());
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
      console.log(`Signed in as ${d.user.username}, in ${d.guilds.length} communities.`);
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
