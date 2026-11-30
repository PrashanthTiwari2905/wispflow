import { useEffect, useRef, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { useStatus } from "../useStatus";

const BARS = 7;

function formatElapsed(ms: number) {
  const s = Math.floor(ms / 1000);
  return `${Math.floor(s / 60)}:${String(s % 60).padStart(2, "0")}`;
}

export function Pill() {
  const status = useStatus();
  const phase = status?.phase ?? "idle";
  const [elapsed, setElapsed] = useState(0);
  const [levels, setLevels] = useState<number[]>(() => Array(BARS).fill(0));
  // Grey until the microphone actually delivers audio (opening it can take ~1 s).
  const [micLive, setMicLive] = useState(false);
  const smooth = useRef(0);
  // Live caption: text already typed (dim) + the phrase being spoken (bright, provisional).
  const [caption, setCaption] = useState<{ committed: string; partial: string }>({ committed: "", partial: "" });

  // Timer only while recording; nothing ticks while the pill is hidden.
  useEffect(() => {
    if (phase === "idle") setCaption({ committed: "", partial: "" });
    if (phase !== "recording") {
      setMicLive(false);
      setElapsed(0);
      setLevels(Array(BARS).fill(0));
      return;
    }
    const start = Date.now();
    const id = window.setInterval(() => setElapsed(Date.now() - start), 250);
    return () => window.clearInterval(id);
  }, [phase]);

  // Live microphone level from the audio thread (~15 updates/s while recording).
  useEffect(() => {
    const off = listen<number>("level", (e) => {
      // Peak → perceptual 0..1 (speech peaks are ~0.05–0.5).
      const v = Math.min(1, Math.sqrt(e.payload) * 1.6);
      smooth.current = Math.max(v, smooth.current * 0.7);
      setMicLive(true);
      setLevels((prev) => [...prev.slice(1), smooth.current]);
    });
    return () => {
      off.then((f) => f());
    };
  }, []);

  useEffect(() => {
    const off = listen<{ committed: string; partial: string }>("caption", (e) => setCaption(e.payload));
    return () => {
      off.then((f) => f());
    };
  }, []);

  if (phase === "idle") return null;
  // Keep the newest words: show at most ~170 characters, trimming from the start.
  const MAX = 170;
  const partial = caption.partial.length > MAX ? "…" + caption.partial.slice(-MAX) : caption.partial;
  const room = Math.max(0, MAX - partial.length);
  const committed =
    room < 12 ? "" : caption.committed.length > room ? "…" + caption.committed.slice(-room) : caption.committed;
  const showCaption = (phase === "recording" || phase === "transcribing" || phase === "pasting") && (caption.committed || caption.partial);

  return (
    <div className="pill-stack">
      {showCaption && (
        <div className="caption" aria-live="polite">
          {committed && <span className="caption__committed">{committed} </span>}
          {partial && <span className="caption__partial">{partial}</span>}
        </div>
      )}
    <div className={`pill pill--${phase}`}>
      {phase === "recording" && (
        <>
          <span className={`pill__dot${micLive ? "" : " pill__dot--waiting"}`} />
          <span className="pill__bars" aria-hidden>
            {levels.map((l, i) => (
              <i key={i} style={{ transform: `scaleY(${0.15 + l * 0.85})` }} />
            ))}
          </span>
          <span className="pill__time">
            {micLive ? formatElapsed(elapsed) : "Starting mic…"}
            {status?.pillText === "Hands-free" && <span className="pill__tag">Hands-free</span>}
          </span>
        </>
      )}
      {(phase === "transcribing" || phase === "pasting") && (
        <>
          <span className="pill__spinner" />
          <span>{status?.pillText ?? "Working"}</span>
        </>
      )}
      {phase === "done" && (
        <>
          <span className="pill__icon pill__icon--ok">✓</span>
          <span>{status?.pillText}</span>
        </>
      )}
      {phase === "error" && (
        <>
          <span className="pill__icon pill__icon--err">!</span>
          <span>{status?.pillText}</span>
        </>
      )}
    </div>
    </div>
  );
}
