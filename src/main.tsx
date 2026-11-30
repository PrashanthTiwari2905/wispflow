import React from "react";
import ReactDOM from "react-dom/client";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { invoke } from "@tauri-apps/api/core";
import { MainWindow } from "./components/MainWindow";
import { Pill } from "./components/Pill";
import "./styles.css";

// One bundle serves both windows; pick the UI by window label.
const label = getCurrentWindow().label;
document.documentElement.dataset.window = label;

// Diagnostics for "can't type": which element has focus and whether keys
// arrive. Logs event kinds and element types only, never what is typed.
if (label === "main") {
  const log = (m: string) => invoke("ui_log", { message: m }).catch(() => {});
  const describe = (t: EventTarget | null) => {
    const el = t as HTMLElement | null;
    return el?.tagName ? `${el.tagName.toLowerCase()}${el.className ? "." + String(el.className).split(" ")[0] : ""}` : "none";
  };
  window.addEventListener("focus", () => log("webview focused"));
  window.addEventListener("blur", () => log("webview blurred"));
  let keys = 0;
  document.addEventListener("focusin", (e) => {
    keys = 0; // log the first few keys after every focus change
    log(`focus → ${describe(e.target)}`);
    // Text field focused: make sure macOS sends typed keys to the web view.
    const tag = (e.target as HTMLElement | null)?.tagName;
    if (tag === "INPUT" || tag === "TEXTAREA") invoke("focus_webview").catch(() => {});
  });
  document.addEventListener("mousedown", (e) => log(`click on ${describe(e.target)} (active: ${describe(document.activeElement)})`));
  document.addEventListener("keydown", (e) => {
    if (keys++ < 5) log(`keydown in ${describe(e.target)}${e.defaultPrevented ? " (blocked)" : ""}`);
  });
  document.addEventListener("input", (e) => log(`input in ${describe(e.target)}`));
}

ReactDOM.createRoot(document.getElementById("root")!).render(
  <React.StrictMode>{label === "pill" ? <Pill /> : <MainWindow />}</React.StrictMode>,
);
