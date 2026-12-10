import { create } from "zustand";

export interface Toast {
  id: number;
  kind: "error" | "success" | "info";
  message: string;
}

interface ToastStore {
  toasts: Toast[];
  push: (kind: Toast["kind"], message: string) => void;
  dismiss: (id: number) => void;
}

let nextId = 1;

export const useToasts = create<ToastStore>((set, get) => ({
  toasts: [],
  push: (kind, message) => {
    const id = nextId++;
    set({ toasts: [...get().toasts.slice(-3), { id, kind, message }] });
    // Errors stay longer: people need time to read what to do.
    setTimeout(() => get().dismiss(id), kind === "error" ? 8000 : 3500);
  },
  dismiss: (id) => set({ toasts: get().toasts.filter((t) => t.id !== id) }),
}));

export const toast = {
  error: (m: string) => useToasts.getState().push("error", m),
  success: (m: string) => useToasts.getState().push("success", m),
  info: (m: string) => useToasts.getState().push("info", m),
};
