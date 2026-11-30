import { useEffect, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { api } from "./api";
import type { Status } from "./types";

/** Current dictation status: initial fetch, then live updates from the Rust controller. */
export function useStatus(): Status | null {
  const [status, setStatus] = useState<Status | null>(null);
  useEffect(() => {
    let alive = true;
    api.status().then((s) => alive && setStatus(s));
    const unlisten = listen<Status>("status", (e) => setStatus(e.payload));
    return () => {
      alive = false;
      unlisten.then((off) => off());
    };
  }, []);
  return status;
}

/** Re-runs `fn` every `intervalMs` while the component is mounted and the window is visible. */
export function usePolling(fn: () => void, intervalMs: number) {
  useEffect(() => {
    fn();
    const id = window.setInterval(() => {
      if (document.visibilityState === "visible") fn();
    }, intervalMs);
    return () => window.clearInterval(id);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [intervalMs]);
}
