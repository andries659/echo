/** Emoji offered in the reaction picker. Plain Unicode, so every platform draws its own. */
export const QUICK = ["👍", "❤️", "😂", "🎉", "😮", "😢", "🙏", "👀"];

export const EMOJI_GROUPS: { name: string; emoji: string[] }[] = [
  {
    name: "Smileys",
    emoji: "😀 😃 😄 😁 😆 😅 🤣 😂 🙂 😉 😊 😇 🥰 😍 🤩 😘 😋 😛 😜 🤪 🤔 🤨 😐 😑 😶 🙄 😏 😬 😌 😴 😷 🤒 🤯 😎 🤓 😕 😟 🙁 😮 😲 😳 🥺 😢 😭 😱 😖 😞 😤 😡 🥳 🤗 🤭 🫡 🫠".split(" "),
  },
  {
    name: "People",
    emoji: "👍 👎 👌 ✌️ 🤞 🤟 🤘 🤙 👈 👉 👆 👇 ☝️ ✋ 🖐️ 👋 🤝 🙏 👏 🙌 💪 🫶 ✍️ 💅 🧠 👀 👁️ 🫂".split(" "),
  },
  {
    name: "Hearts and symbols",
    emoji: "❤️ 🧡 💛 💚 💙 💜 🖤 🤍 💔 💕 💯 ✨ ⭐ 🌟 💥 🔥 ⚡ ✅ ❌ ❓ ❗ ⚠️ ➕ ➖ ✔️ 💬 💤".split(" "),
  },
  {
    name: "Celebration",
    emoji: "🎉 🎊 🎈 🎁 🏆 🥇 🎂 🍾 🥂 🎵 🎶 🎮 🎯 🎲 🚀 💡 📌 📣".split(" "),
  },
  {
    name: "Food and drink",
    emoji: "🍕 🍔 🍟 🌭 🌮 🍗 🥩 🍖 🍣 🍜 🍝 🍰 🍪 🍫 🍿 🍎 🍌 🍓 ☕ 🍺 🍷 🥤".split(" "),
  },
  {
    name: "Animals and nature",
    emoji: "🐶 🐱 🐭 🐹 🐰 🦊 🐻 🐼 🐨 🐯 🦁 🐸 🐵 🐔 🐧 🦆 🦉 🐢 🐍 🦋 🐝 🌸 🌻 🌈 ☀️ 🌙 ⛈️".split(" "),
  },
];
