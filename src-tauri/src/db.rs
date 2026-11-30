//! SQLite storage for transcription history and settings.
//! One connection behind a mutex: writes are tiny and infrequent.

use std::path::Path;
use std::sync::{Mutex, MutexGuard};
use std::time::{SystemTime, UNIX_EPOCH};

use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;

use crate::settings::Settings;

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS transcriptions (
    id           INTEGER PRIMARY KEY,
    created_at   INTEGER NOT NULL,          -- unix ms
    text         TEXT    NOT NULL,
    audio_ms     INTEGER NOT NULL,
    inference_ms INTEGER NOT NULL,
    target_app   TEXT,
    outcome      TEXT    NOT NULL           -- pasted | inserted | copied
);
CREATE INDEX IF NOT EXISTS idx_transcriptions_created ON transcriptions(created_at DESC);
CREATE TABLE IF NOT EXISTS settings (
    key   TEXT PRIMARY KEY,
    value TEXT NOT NULL
);
";

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Transcription {
    pub id: i64,
    pub created_at: i64,
    pub text: String,
    pub audio_ms: i64,
    pub inference_ms: i64,
    pub target_app: Option<String>,
    pub outcome: String,
}

pub struct NewTranscription<'a> {
    pub text: &'a str,
    pub audio_ms: u64,
    pub inference_ms: u64,
    pub target_app: Option<&'a str>,
    pub outcome: &'a str,
}

/// Usage totals for the Home tab.
#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Stats {
    pub dictations: u64,
    pub words: u64,
    pub words_today: u64,
    /// Words per minute of recorded audio.
    pub wpm: f64,
    /// Typing the same words at 40 WPM, minus the time spent dictating.
    pub minutes_saved: f64,
}

/// Average typing speed used for "time saved".
const TYPING_WPM: f64 = 40.0;

pub struct Db(Mutex<Connection>);

pub fn now_ms() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}

impl Db {
    pub fn open(path: &Path) -> rusqlite::Result<Self> {
        let conn = Connection::open(path)?;
        conn.execute_batch(SCHEMA)?;
        Ok(Self(Mutex::new(conn)))
    }

    fn conn(&self) -> MutexGuard<'_, Connection> {
        self.0.lock().unwrap_or_else(|p| p.into_inner())
    }

    pub fn load_settings(&self) -> Option<Settings> {
        let json: Option<String> = self
            .conn()
            .query_row("SELECT value FROM settings WHERE key = 'settings'", [], |r| r.get(0))
            .optional()
            .ok()
            .flatten();
        json.and_then(|j| serde_json::from_str(&j).ok())
    }

    pub fn save_settings(&self, s: &Settings) -> Result<(), String> {
        let json = serde_json::to_string(s).map_err(|e| e.to_string())?;
        self.conn()
            .execute(
                "INSERT INTO settings(key, value) VALUES('settings', ?1)
                 ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                params![json],
            )
            .map(|_| ())
            .map_err(|e| e.to_string())
    }

    pub fn insert(&self, t: &NewTranscription) -> Result<i64, String> {
        let conn = self.conn();
        conn.execute(
            "INSERT INTO transcriptions(created_at, text, audio_ms, inference_ms, target_app, outcome)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![now_ms(), t.text, t.audio_ms as i64, t.inference_ms as i64, t.target_app, t.outcome],
        )
        .map_err(|e| e.to_string())?;
        Ok(conn.last_insert_rowid())
    }

    pub fn list(&self, query: Option<&str>, limit: u32, offset: u32) -> Result<Vec<Transcription>, String> {
        let conn = self.conn();
        let pattern = query.filter(|q| !q.trim().is_empty()).map(|q| format!("%{}%", q.trim()));
        let mut stmt = conn
            .prepare(
                "SELECT id, created_at, text, audio_ms, inference_ms, target_app, outcome
                 FROM transcriptions
                 WHERE ?1 IS NULL OR text LIKE ?1
                 ORDER BY created_at DESC LIMIT ?2 OFFSET ?3",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params![pattern, limit, offset], |r| {
                Ok(Transcription {
                    id: r.get(0)?,
                    created_at: r.get(1)?,
                    text: r.get(2)?,
                    audio_ms: r.get(3)?,
                    inference_ms: r.get(4)?,
                    target_app: r.get(5)?,
                    outcome: r.get(6)?,
                })
            })
            .map_err(|e| e.to_string())?;
        rows.collect::<Result<Vec<_>, _>>().map_err(|e| e.to_string())
    }

    /// One pass over history, reading only lengths and word counts (no text kept).
    pub fn stats(&self) -> Result<Stats, String> {
        let conn = self.conn();
        let today_start = {
            let now = now_ms();
            // Local midnight via SQLite, so "today" follows the user's time zone.
            conn.query_row("SELECT CAST(strftime('%s', 'now', 'localtime', 'start of day', 'utc') AS INTEGER) * 1000", [], |r| r.get::<_, i64>(0))
                .unwrap_or(now - now % 86_400_000)
        };
        let mut stmt = conn.prepare("SELECT created_at, text, audio_ms FROM transcriptions").map_err(|e| e.to_string())?;
        let mut rows = stmt.query([]).map_err(|e| e.to_string())?;
        let (mut st, mut audio_ms) = (Stats::default(), 0u64);
        while let Some(r) = rows.next().map_err(|e| e.to_string())? {
            let created: i64 = r.get(0).map_err(|e| e.to_string())?;
            let words = r.get_ref(1).map_err(|e| e.to_string())?.as_str().map(|t| t.split_whitespace().count()).unwrap_or(0) as u64;
            let ms: i64 = r.get(2).map_err(|e| e.to_string())?;
            st.dictations += 1;
            st.words += words;
            audio_ms += ms.max(0) as u64;
            if created >= today_start {
                st.words_today += words;
            }
        }
        let minutes = audio_ms as f64 / 60_000.0;
        if minutes > 0.0 {
            st.wpm = st.words as f64 / minutes;
        }
        st.minutes_saved = (st.words as f64 / TYPING_WPM - minutes).max(0.0);
        Ok(st)
    }

    pub fn count(&self) -> i64 {
        self.conn().query_row("SELECT COUNT(*) FROM transcriptions", [], |r| r.get(0)).unwrap_or(0)
    }

    pub fn delete(&self, id: i64) -> Result<(), String> {
        self.conn()
            .execute("DELETE FROM transcriptions WHERE id = ?1", params![id])
            .map(|_| ())
            .map_err(|e| e.to_string())
    }

    /// Deletes all history and returns the freed pages to the filesystem.
    pub fn clear(&self) -> Result<(), String> {
        self.conn()
            .execute_batch("DELETE FROM transcriptions; VACUUM;")
            .map_err(|e| e.to_string())
    }
}
