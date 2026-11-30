//! Performance snapshot for the dashboard. Sampled on demand (the UI polls only
//! while the Performance tab is open), so it costs nothing in the background.

use std::path::Path;
use std::sync::Mutex;

use serde::Serialize;
use tauri::{AppHandle, Manager};

use crate::controller::{Controller, Phase};
use crate::db::Db;
use crate::macos::gpu::{self, GpuLive, GpuStatic};
use crate::macos::system::{Sampler, SystemSample};
use crate::transcriber::{EngineStatus, ModelInfo, RunStats};

#[derive(Default)]
pub struct MetricsState {
    sampler: Mutex<Sampler>,
    gpu_static: Mutex<Option<GpuStatic>>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Metrics {
    pub system: SystemSample,
    pub gpu: GpuStatic,
    pub gpu_live: GpuLive,
    pub model: ModelInfo,
    pub last_run: Option<RunStats>,
    pub runs: u64,
    pub phase: Phase,
    pub history_count: i64,
    pub db_bytes: u64,
}

fn file_size(p: &Path) -> u64 {
    std::fs::metadata(p).map(|m| m.len()).unwrap_or(0)
}

pub fn snapshot(app: &AppHandle) -> Metrics {
    let state = app.state::<MetricsState>();
    let system = state.sampler.lock().unwrap_or_else(|p| p.into_inner()).sample();
    let gpu = state
        .gpu_static
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .get_or_insert_with(gpu::device_info)
        .clone();
    let engine = app.state::<EngineStatus>();
    let db_path = app.path().app_data_dir().map(|d| d.join(crate::DB_FILE)).unwrap_or_default();
    let last_run = engine.last_run.lock().unwrap_or_else(|p| p.into_inner()).clone();
    let runs = *engine.runs.lock().unwrap_or_else(|p| p.into_inner());
    Metrics {
        system,
        gpu,
        gpu_live: gpu::live_stats(),
        model: engine.model(),
        last_run,
        runs,
        phase: app.state::<Controller>().phase(),
        history_count: app.state::<Db>().count(),
        db_bytes: file_size(&db_path),
    }
}
