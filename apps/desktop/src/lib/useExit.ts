import { useCallback, useEffect, useRef, useState } from "react";

/** Lets something play its closing animation before it's removed. */
export function useExit(onClose: () => void, ms = 180) {
  const [leaving, setLeaving] = useState(false);
  const done = useRef(onClose);
  done.current = onClose;
  const timer = useRef<number>(undefined);
  useEffect(() => () => window.clearTimeout(timer.current), []);
  const close = useCallback(() => {
    setLeaving(true);
    window.clearTimeout(timer.current);
    timer.current = window.setTimeout(() => done.current(), ms);
  }, [ms]);
  return [leaving, close] as const;
}
