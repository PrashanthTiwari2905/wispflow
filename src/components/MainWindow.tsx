import { useState } from "react";
import { Home, type Tab } from "./Home";
import { Dictionary } from "./Dictionary";
import { Snippets } from "./Snippets";
import { StylesPage } from "./StylesPage";
import { Performance } from "./Performance";
import { SettingsPage } from "./SettingsPage";
import { Icon } from "./Icon";
import { Logo } from "./Logo";
import { useStatus } from "../useStatus";

const MAIN: { id: Tab; label: string; icon: string }[] = [
  { id: "home", label: "Home", icon: "home" },
  { id: "dictionary", label: "Dictionary", icon: "book" },
  { id: "snippets", label: "Snippets", icon: "bolt" },
  { id: "styles", label: "Styles", icon: "pen" },
  { id: "performance", label: "Performance", icon: "chart" },
];

export function MainWindow() {
  const [tab, setTab] = useState<Tab>("home");
  const status = useStatus();
  const item = (t: { id: Tab; label: string; icon: string }) => (
    <button key={t.id} className={`nav-item${tab === t.id ? " is-active" : ""}`} onClick={() => setTab(t.id)}>
      <Icon name={t.icon} /> {t.label}
    </button>
  );
  return (
    <div className="app">
      <nav className="sidebar">
        {/* The window's title bar is hidden; these strips drag the window. */}
        <div className="sidebar__top" data-tauri-drag-region />
        <div className="brand" data-tauri-drag-region>
          <Logo />
          <span>Wispflow</span>
        </div>
        {MAIN.map(item)}
        <div className="sidebar__spacer" />
        <div className="sidebar__card">
          <span className="muted">Dictate with</span>
          <kbd>{status?.shortcut || "…"}</kbd>
        </div>
        {item({ id: "settings", label: "Settings", icon: "gear" })}
      </nav>
      <div className="main">
        <div className="toolbar" data-tauri-drag-region />
        <main className="content">
        {/* Only the visible page is mounted, so hidden pages never poll. */}
        {tab === "home" && <Home onNavigate={setTab} />}
        {tab === "dictionary" && <Dictionary />}
        {tab === "snippets" && <Snippets />}
        {tab === "styles" && <StylesPage />}
        {tab === "performance" && <Performance />}
        {tab === "settings" && <SettingsPage />}
        </main>
      </div>
    </div>
  );
}
