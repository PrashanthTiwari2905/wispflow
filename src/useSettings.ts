import { useEffect, useRef, useState } from "react";
import { api, errorText } from "./api";
import type { Settings } from "./types";

/**
 * Settings plus an optimistic `save(patch)`: the change shows immediately,
 * is saved in the background, and is rolled back only if saving fails.
 * Saves are queued, so quick successive changes never overwrite each other.
 */
export function useSettings() {
  const [settings, setSettings] = useState<Settings | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [saved, setSaved] = useState(false);
  const queue = useRef<Promise<unknown>>(Promise.resolve());

  useEffect(() => {
    api.settings().then(setSettings).catch((e) => setError(errorText(e)));
  }, []);

  const save = (patch: Partial<Settings>): Promise<boolean> => {
    setError(null);
    let before: Settings | null = null;
    setSettings((s) => {
      before = s;
      return s ? { ...s, ...patch } : s;
    });
    const run = queue.current.then(async () => {
      try {
        // Re-read first so two pages editing different fields never overwrite each other.
        const latest = await api.settings();
        const s = await api.updateSettings({ ...latest, ...patch });
        setSettings(s);
        setSaved(true);
        window.setTimeout(() => setSaved(false), 1200);
        return true;
      } catch (e) {
        if (before) setSettings(before); // roll back
        setError(errorText(e));
        return false;
      }
    });
    queue.current = run;
    return run;
  };

  return { settings, save, error, setError, saved };
}
