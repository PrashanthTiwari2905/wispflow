export type Phase = "idle" | "recording" | "transcribing" | "pasting" | "done" | "error";

export interface Status {
  phase: Phase;
  shortcut: string;
  message: string | null;
  pillText: string | null;
}

export type InsertMethod = "paste" | "accessibility" | "clipboard";

export type Trigger = "toggle" | "hold";

export interface Settings {
  shortcut: string;
  trigger: Trigger;
  liveTyping: boolean;
  insertMethod: InsertMethod;
  restoreClipboard: boolean;
  notifications: boolean;
  keepHistory: boolean;
  maxRecordingSecs: number;
  smartFormat: boolean;
  voiceCommands: boolean;
  /** Words to spell your way, or "spoken => Written" replacements. */
  dictionary: string[];
  snippets: Snippet[];
  /** Microphone name; null follows the system default. */
  inputDevice: string | null;
  sounds: boolean;
  muteMedia: boolean;
  /** Speech model file name. */
  model: string;
  /** Languages you speak (ISO codes); empty = detect any. */
  languages: string[];
  styles: Styles;
}

export type Style = "formal" | "casual" | "veryCasual";

export interface Styles {
  personal: Style;
  work: Style;
  email: Style;
  other: Style;
}

export interface ModelChoice {
  file: string;
  label: string;
  mb: number;
  englishOnly: boolean;
  note: string;
  downloaded: boolean;
  selected: boolean;
  downloadCommand: string;
}

export interface DownloadStatus {
  file: string | null;
  active: boolean;
  received: number;
  total: number;
  /** Bytes per second. */
  speed: number;
  done: boolean;
  error: string | null;
}

export interface Snippet {
  trigger: string;
  text: string;
}

export interface Stats {
  dictations: number;
  words: number;
  wordsToday: number;
  wpm: number;
  minutesSaved: number;
}

export interface Transcription {
  id: number;
  createdAt: number;
  text: string;
  audioMs: number;
  inferenceMs: number;
  targetApp: string | null;
  outcome: "pasted" | "inserted" | "copied";
}

export type ModelState = "missing" | "loading" | "ready" | "error";

export interface ModelInfo {
  state: ModelState;
  file: string;
  path: string;
  fileBytes: number | null;
  loadMs: number | null;
  threads: number;
  error: string | null;
  downloadUrl: string;
}

export interface Permissions {
  accessibility: boolean;
  microphone: "authorized" | "denied" | "restricted" | "notDetermined" | "unknown";
  inputVolume: number | null;
}

export interface RunStats {
  audioMs: number;
  inferenceMs: number;
  realTimeFactor: number;
  chars: number;
  chunks: number;
  speechMs: number;
  micStartMs: number;
  peak: number;
  device: string;
  deviceRate: number;
  droppedSamples: number;
  at: number;
}

export interface Metrics {
  system: {
    logicalCpus: number;
    physicalCpus: number;
    systemCpuPercent: number | null;
    processCpuPercent: number | null;
    memTotalBytes: number;
    memUsedBytes: number;
    memCompressedBytes: number;
    swapUsedBytes: number;
    processFootprintBytes: number;
    processResidentBytes: number;
  };
  gpu: {
    name: string | null;
    lowPower: boolean | null;
    unifiedMemory: boolean | null;
    recommendedWorkingSetBytes: number | null;
  };
  gpuLive: {
    utilizationPercent: number | null;
    inUseMemoryBytes: number | null;
    raw: [string, number][];
  };
  model: ModelInfo;
  lastRun: RunStats | null;
  runs: number;
  phase: Phase;
  historyCount: number;
  dbBytes: number;
}
