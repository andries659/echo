import { create } from "zustand";
import { useAuth } from "./auth";

/** Bookmarks and reminders, kept on this device for each account. */
export interface SavedMessage {
  channelId: string;
  messageId: string;
  guildId?: string;
  author: string;
  content: string;
}
export type Reminder = SavedMessage & { at: number };

interface Data {
  bookmarks: SavedMessage[];
  reminders: Reminder[];
}

const EMPTY: Data = { bookmarks: [], reminders: [] };
const key = () => {
  const s = useAuth.getState().status;
  return s.status === "signed_in" ? `echo.saved.${s.user.id}` : null;
};

function read(): Data {
  const k = key();
  if (!k) return EMPTY;
  try {
    return { ...EMPTY, ...(JSON.parse(localStorage.getItem(k) ?? "{}") as Partial<Data>) };
  } catch {
    return EMPTY;
  }
}

export const useSaved = create<Data>(() => read());
useAuth.subscribe((s, prev) => {
  if (s.status !== prev.status) useSaved.setState(read());
});

function save(next: Partial<Data>) {
  useSaved.setState(next);
  const k = key();
  const { bookmarks, reminders } = useSaved.getState();
  try {
    if (k) localStorage.setItem(k, JSON.stringify({ bookmarks, reminders }));
  } catch (e) {
    console.warn("couldn't save bookmarks:", e);
  }
}

const same = (a: SavedMessage, id: string) => a.messageId === id;

export const toggleBookmark = (m: SavedMessage) => {
  const list = useSaved.getState().bookmarks;
  const had = list.some((b) => same(b, m.messageId));
  save({ bookmarks: had ? list.filter((b) => !same(b, m.messageId)) : [m, ...list] });
  return !had;
};

export const setReminder = (r: Reminder) =>
  save({ reminders: [...useSaved.getState().reminders.filter((x) => !same(x, r.messageId)), r].sort((a, b) => a.at - b.at) });

export const removeReminder = (messageId: string) => save({ reminders: useSaved.getState().reminders.filter((r) => !same(r, messageId)) });
