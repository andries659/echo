import { create } from "zustand";
import { Dialog } from "./Dialog";
import { Button } from "./Field";

/** The refusal on screen, kept here so it outlives the profile card that caused it. */
const useRefusal = create<{ message: string | null }>(() => ({ message: null }));

export const requestFailed = (message: string) => useRefusal.setState({ message });

export function RequestFailedHost() {
  const message = useRefusal((s) => s.message);
  if (message === null) return null;
  const close = () => useRefusal.setState({ message: null });
  return (
    <Dialog title="Friend request failed" onClose={close} width={400} centered>
      <p className="text-[0.9375rem] leading-relaxed text-muted">{message}</p>
      <Button type="button" autoFocus className="mt-5 w-full" onClick={close}>
        Okay
      </Button>
    </Dialog>
  );
}
