export type Rule = { title: string; description: string };
export type Rules = { title: string; intro: string; rules: Rule[] };

export type CardKind = "rules" | "faq";

/** The wording that differs between a rules card and an FAQ card. */
export const CARD = {
  rules: { marker: "::rules", title: "Server rules", item: "Rule", name: "name", details: "Details (optional)", example: "e.g. Be kind", setup: "Set up rules", edit: "Edit rules", post: "Post the rules", bar: "Write the rules here and they are posted as one neat, numbered card." },
  faq: { marker: "::faq", title: "Frequently asked questions", item: "Question", name: "text", details: "Answer", example: "e.g. How do I join?", setup: "Set up FAQ", edit: "Edit FAQ", post: "Post the FAQ", bar: "Write questions and answers here and they are posted as one neat card." },
} as const;

/** Turns the form into plain message text, so the server needs no changes. */
export function formatRules({ title, intro, rules }: Rules, kind: CardKind): string {
  const out = [CARD[kind].marker, `# ${title.trim() || CARD[kind].title}`];
  if (intro.trim()) out.push(...intro.trim().split("\n").map((l) => `> ${l}`));
  rules
    .filter((r) => r.title.trim() || r.description.trim())
    .forEach((r, i) => {
      out.push(`${i + 1}. ${r.title.trim()}`);
      if (r.description.trim())
        out.push(...r.description.trim().split("\n").map((l) => `   ${l}`));
    });
  return out.join("\n");
}

/** Returns null for normal messages. */
export function parseRules(text: string, kind: CardKind): Rules | null {
  const [first, heading, ...lines] = text.replace(/\r/g, "").split("\n");
  if (first !== CARD[kind].marker || !heading?.startsWith("# ")) return null;
  const intro: string[] = [];
  const rules: Rule[] = [];
  for (const line of lines) {
    const start = line.match(/^\d+\. ?(.*)$/);
    const current = rules[rules.length - 1];
    if (start) rules.push({ title: start[1], description: "" });
    else if (current)
      current.description += (current.description ? "\n" : "") + line.replace(/^ {0,3}/, "");
    else intro.push(line.replace(/^> ?/, ""));
  }
  return { title: heading.slice(2), intro: intro.join("\n"), rules };
}
