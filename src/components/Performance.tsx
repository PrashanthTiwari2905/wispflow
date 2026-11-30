import { useCallback, useRef, useState, type ReactNode } from "react";
import { api } from "../api";
import { bytes, ms, pct } from "../format";
import { usePolling } from "../useStatus";
import type { Metrics } from "../types";
import { Sparkline } from "./Sparkline";

const INTERVAL = 2000;
const HISTORY = 60; // 2 minutes at 2 s

type Series = { sysCpu: (number | null)[]; appCpu: (number | null)[]; mem: (number | null)[]; appMem: (number | null)[]; gpu: (number | null)[] };

const push = (arr: (number | null)[], v: number | null) => [...arr.slice(-(HISTORY - 1)), v];

export function Performance() {
  const [m, setM] = useState<Metrics | null>(null);
  const series = useRef<Series>({ sysCpu: [], appCpu: [], mem: [], appMem: [], gpu: [] });

  // Polls only while this tab is mounted and the window is visible.
  usePolling(
    useCallback(() => {
      api.metrics().then((next) => {
        const s = series.current;
        const gb = 1024 ** 3;
        series.current = {
          sysCpu: push(s.sysCpu, next.system.systemCpuPercent),
          appCpu: push(s.appCpu, next.system.processCpuPercent),
          mem: push(s.mem, next.system.memUsedBytes / gb),
          appMem: push(s.appMem, next.system.processFootprintBytes / 1024 ** 2),
          gpu: push(s.gpu, next.gpuLive.utilizationPercent),
        };
        setM(next);
      });
    }, []),
    INTERVAL,
  );

  if (!m) return <section className="page"><h1>Performance</h1><div className="card muted">Sampling…</div></section>;
  const s = m.system;
  const S = series.current;
  const memTotalGb = s.memTotalBytes / 1024 ** 3;

  return (
    <section className="page">
      <header className="page__head">
        <div>
          <h1>Performance</h1>
          <p className="page__lead">What dictation costs this Mac, measured live.</p>
        </div>
      </header>
      <p className="muted small lead">
        Sampled every 2 s, only while this tab is open. Wispflow figures cover its core process; macOS runs the
        interface in separate WebKit helper processes that aren't included.
      </p>

      <div className="grid">
        <Tile title="CPU · whole Mac" value={pct(s.systemCpuPercent)} sub={`${s.physicalCpus} cores / ${s.logicalCpus} threads`}>
          <Sparkline values={S.sysCpu} max={100} format={pct} label="System CPU over the last 2 minutes" />
        </Tile>
        <Tile title="CPU · Wispflow" value={pct(s.processCpuPercent)} sub="100% = one full core">
          <Sparkline values={S.appCpu} max={Math.max(100, ...S.appCpu.map((v) => v ?? 0))} format={pct} label="Wispflow CPU over the last 2 minutes" />
        </Tile>
        <Tile title="Memory · whole Mac" value={`${bytes(s.memUsedBytes)} / ${bytes(s.memTotalBytes)}`} sub={`compressed ${bytes(s.memCompressedBytes)} · swap ${bytes(s.swapUsedBytes)}`}>
          <Sparkline values={S.mem} max={memTotalGb} format={(v) => `${v.toFixed(2)} GB`} label="Memory used over the last 2 minutes" />
        </Tile>
        <Tile title="Memory · Wispflow" value={bytes(s.processFootprintBytes)} sub={`resident ${bytes(s.processResidentBytes)} · includes the loaded model`}>
          <Sparkline values={S.appMem} max={Math.max(64, ...S.appMem.map((v) => v ?? 0)) * 1.1} format={(v) => `${v.toFixed(0)} MB`} label="Wispflow memory over the last 2 minutes" />
        </Tile>
        <Tile
          title="GPU"
          value={m.gpuLive.utilizationPercent != null ? pct(m.gpuLive.utilizationPercent) : "Unavailable"}
          sub={m.gpu.name ?? "Unknown GPU"}
        >
          {m.gpuLive.utilizationPercent != null ? (
            <Sparkline values={S.gpu} max={100} format={pct} label="GPU utilisation over the last 2 minutes" />
          ) : (
            <p className="muted small">This driver doesn't report utilisation through IOKit.</p>
          )}
        </Tile>
        <Tile title="Speech engine" value={m.model.state === "ready" ? "Ready" : m.model.state} sub={`${m.model.file} · CPU · ${m.model.threads} threads`}>
          <dl className="kv">
            <dt>Model load</dt><dd>{m.model.loadMs != null ? ms(m.model.loadMs) : "—"}</dd>
            <dt>Model file</dt><dd>{bytes(m.model.fileBytes)}</dd>
            <dt>Dictations</dt><dd>{m.runs} this session</dd>
          </dl>
        </Tile>
      </div>

      <h2>Last dictation</h2>
      <div className="card">
        {m.lastRun ? (
          <dl className="kv kv--wide">
            <dt>Audio length</dt><dd>{ms(m.lastRun.audioMs)}</dd>
            <dt>Transcription time</dt><dd>{ms(m.lastRun.inferenceMs)}</dd>
            <dt>Speed</dt>
            <dd>
              {m.lastRun.realTimeFactor.toFixed(2)}× real time{" "}
              <span className="muted">({m.lastRun.realTimeFactor < 1 ? "faster" : "slower"} than speaking)</span>
            </dd>
            <dt>Characters</dt><dd>{m.lastRun.chars}</dd>
            <dt>Pieces</dt><dd>{m.lastRun.chunks} {m.lastRun.chunks === 1 ? "chunk" : "phrases typed live"}</dd>
            <dt>Speech detected</dt><dd>{ms(m.lastRun.speechMs)}</dd>
            <dt>Mic start-up</dt><dd>{ms(m.lastRun.micStartMs)}</dd>
            <dt>Input level (peak)</dt>
            <dd>
              {m.lastRun.peak.toFixed(3)}{" "}
              {m.lastRun.peak < 0.1 && <span className="muted">(quiet; Wispflow boosts it automatically)</span>}
            </dd>
            <dt>Microphone</dt><dd>{m.lastRun.device} @ {m.lastRun.deviceRate} Hz → 16 kHz</dd>
            <dt>Dropped samples</dt><dd>{m.lastRun.droppedSamples}</dd>
          </dl>
        ) : (
          <p className="muted">No dictation yet this session.</p>
        )}
      </div>

      <h2>GPU details</h2>
      <div className="card">
        <dl className="kv kv--wide">
          <dt>Device (Metal)</dt><dd>{m.gpu.name ?? "Unavailable"}</dd>
          <dt>Low-power / integrated</dt><dd>{m.gpu.lowPower == null ? "Unavailable" : m.gpu.lowPower ? "Yes" : "No"}</dd>
          <dt>Unified memory</dt><dd>{m.gpu.unifiedMemory == null ? "Unavailable" : m.gpu.unifiedMemory ? "Yes" : "No (shares system RAM)"}</dd>
          <dt>Metal working-set budget</dt><dd>{bytes(m.gpu.recommendedWorkingSetBytes)}</dd>
          <dt>GPU memory in use</dt><dd>{m.gpuLive.inUseMemoryBytes != null ? bytes(m.gpuLive.inUseMemoryBytes) : "Unavailable"}</dd>
          <dt>Used by Wispflow</dt><dd>No. Speech recognition runs on the CPU.</dd>
        </dl>
        <p className="muted small">
          Low GPU load is expected. Whisper runs on the CPU by design: this GPU's Metal family lacks the SIMD-group operations
          whisper.cpp's GPU kernels need, so the heavy work would fall back to the CPU anyway, and the GPU would take about 1 GB
          of the shared system RAM. On this Mac the CPU path is both faster and lighter.
        </p>
        {m.gpuLive.raw.length > 0 && (
          <details className="raw">
            <summary>Raw IOKit statistics ({m.gpuLive.raw.length})</summary>
            <table>
              <tbody>
                {m.gpuLive.raw.map(([k, v]) => (
                  <tr key={k}><td>{k}</td><td>{v.toLocaleString()}</td></tr>
                ))}
              </tbody>
            </table>
          </details>
        )}
      </div>

      <h2>Storage</h2>
      <div className="card">
        <dl className="kv kv--wide">
          <dt>History</dt><dd>{m.historyCount} entries · database {bytes(m.dbBytes)}</dd>
          <dt>Model</dt><dd>{bytes(m.model.fileBytes)}</dd>
          <dt>Recordings on disk</dt><dd>None. Audio stays in memory and is discarded after transcription.</dd>
        </dl>
      </div>
    </section>
  );
}

function Tile(props: { title: string; value: string; sub: string; children?: ReactNode }) {
  return (
    <div className="card tile">
      <div className="tile__title">{props.title}</div>
      <div className="tile__value">{props.value}</div>
      <div className="muted small">{props.sub}</div>
      {props.children}
    </div>
  );
}
