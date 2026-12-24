import type { Candidate } from "../lib/mentions";

/** Unsent text per conversation, kept in memory so switching away doesn't lose it. */
export const drafts = new Map<string, { text: string; picks: Candidate[] }>();
