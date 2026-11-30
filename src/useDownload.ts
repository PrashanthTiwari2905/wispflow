import { useEffect, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { api, errorText } from "./api";
import type { DownloadStatus } from "./types";

/** Live speech-model download state (progress events from Rust) plus start / cancel. */
export function useDownload() {
  const [status, setStatus] = useState<DownloadStatus | null>(null);
  const [startError, setStartError] = useState<string | null>(null);

  useEffect(() => {
    api.downloadStatus().then(setStatus).catch(() => {});
    const off = listen<DownloadStatus>("model-download", (e) => setStatus(e.payload));
    return () => {
      off.then((f) => f());
    };
  }, []);

  const start = (file: string) => {
    setStartError(null);
    // Optimistic: the progress bar appears at once, before Rust confirms.
    setStatus({ file, active: true, received: 0, total: 0, speed: 0, done: false, error: null });
    api.downloadModel(file).catch((e) => {
      setStartError(errorText(e));
      api.downloadStatus().then(setStatus).catch(() => {});
    });
  };
  const cancel = () => api.cancelDownload().catch(() => {});

  return { status, start, cancel, startError };
}
