import { invoke } from "@tauri-apps/api/core";
import type { DownloadStatus, ModelChoice, Metrics, ModelInfo, Permissions, Settings, Stats, Status, Transcription } from "./types";

export const api = {
  status: () => invoke<Status>("get_status"),
  toggle: () => invoke<void>("toggle_dictation"),
  settings: () => invoke<Settings>("get_settings"),
  updateSettings: (settings: Settings) => invoke<Settings>("update_settings", { settings }),
  history: (query: string, limit: number, offset: number) =>
    invoke<Transcription[]>("list_history", { query, limit, offset }),
  deleteHistory: (id: number) => invoke<void>("delete_history_item", { id }),
  clearHistory: () => invoke<void>("clear_history"),
  copy: (text: string) => invoke<void>("copy_text", { text }),
  model: () => invoke<ModelInfo>("get_model_info"),
  reloadModel: () => invoke<void>("reload_model"),
  deleteModel: () => invoke<ModelInfo>("delete_model"),
  revealModelFolder: () => invoke<void>("reveal_model_folder"),
  permissions: () => invoke<Permissions>("get_permissions"),
  setInputVolume: (volume: number) => invoke<void>("set_input_volume", { volume }),
  openPrivacy: (kind: "accessibility" | "microphone" | "input") => invoke<void>("open_privacy_settings", { kind }),
  metrics: () => invoke<Metrics>("get_metrics"),
  stats: () => invoke<Stats>("get_stats"),
  inputDevices: () => invoke<string[]>("list_input_devices"),
  models: () => invoke<ModelChoice[]>("list_models"),
  downloadModel: (file: string) => invoke<void>("download_model", { file }),
  cancelDownload: () => invoke<void>("cancel_download"),
  downloadStatus: () => invoke<DownloadStatus>("download_status"),
};

export function errorText(e: unknown): string {
  return typeof e === "string" ? e : e instanceof Error ? e.message : JSON.stringify(e);
}
