/** Pieces of a text: plain text, or a web link. */
export type LinkPiece = { link: false; text: string } | { link: true; text: string; url: string };

// `<https://…>` (the form that hides a preview) or a bare http(s) address.
const URL_RE = /<(https?:\/\/[^\s<>]+)>|https?:\/\/[^\s<>]+/g;
// Punctuation that usually ends the sentence, not the address.
const TRAILING = /[.,;:!?'"”’\]}]+$/;

/** Split `text` into plain text and links. Only http and https addresses count. */
export function linkify(text: string): LinkPiece[] {
  const out: LinkPiece[] = [];
  let last = 0;
  for (const m of text.matchAll(URL_RE)) {
    const start = m.index ?? 0;
    let url = m[1] ?? m[0];
    let tail = "";
    if (m[1] === undefined) {
      // Drop trailing punctuation, and a ")" only when the address has no "(" for it to close.
      for (;;) {
        const trimmed = url.replace(TRAILING, "");
        if (trimmed !== url) {
          tail = url.slice(trimmed.length) + tail;
          url = trimmed;
          continue;
        }
        if (url.endsWith(")") && (url.match(/\(/g) ?? []).length < (url.match(/\)/g) ?? []).length) {
          tail = ")" + tail;
          url = url.slice(0, -1);
          continue;
        }
        break;
      }
    }
    try {
      const u = new URL(url);
      if ((u.protocol !== "http:" && u.protocol !== "https:") || !u.hostname || u.username || u.password) continue;
    } catch {
      continue;
    }
    if (start > last) out.push({ link: false, text: text.slice(last, start) });
    out.push({ link: true, text: url, url });
    if (tail) out.push({ link: false, text: tail });
    last = start + m[0].length;
  }
  if (last < text.length) out.push({ link: false, text: text.slice(last) });
  return out;
}
