//! SQLite persistence for history, jobs, schedules, models and small key/value state.

use crate::types::*;
use rusqlite::{params, Connection, OptionalExtension};
use std::path::Path;
use std::sync::Mutex;

pub struct Db {
    conn: Mutex<Connection>,
}

fn map_job(row: &rusqlite::Row<'_>) -> rusqlite::Result<Job> {
    let params_json: String = row.get(3)?;
    let params: GenerationParams = serde_json::from_str(&params_json).unwrap_or_default();
    let status: String = row.get(1)?;
    Ok(Job {
        id: row.get(0)?,
        status: JobStatus::parse(&status),
        priority: row.get(2)?,
        params,
        created_at: row.get(4)?,
        started_at: row.get(5)?,
        finished_at: row.get(6)?,
        error: row.get(7)?,
        image_path: row.get(8)?,
        history_id: row.get(9)?,
        attempts: row.get::<_, i64>(10)? as u32,
        stage: row.get(11)?,
        progress_step: row.get::<_, i64>(12)? as u32,
        progress_total: row.get::<_, i64>(13)? as u32,
        elapsed_ms: row.get::<_, i64>(14)? as u64,
        worker_pid: None,
        wait_reasons: Vec::new(),
        stage_before_pause: String::new(),
        resume_override: false,
    })
}

fn map_history(row: &rusqlite::Row<'_>) -> rusqlite::Result<HistoryRecord> {
    Ok(HistoryRecord {
        id: row.get(0)?,
        job_id: row.get(1)?,
        prompt: row.get(2)?,
        negative_prompt: row.get(3)?,
        model_id: row.get(4)?,
        model_name: row.get(5)?,
        backend: row.get(6)?,
        device: row.get(7)?,
        seed: row.get(8)?,
        width: row.get::<_, i64>(9)? as u32,
        height: row.get::<_, i64>(10)? as u32,
        steps: row.get::<_, i64>(11)? as u32,
        cfg_scale: row.get(12)?,
        sampler: row.get(13)?,
        created_at: row.get(14)?,
        image_path: row.get(15)?,
        duration_ms: row.get::<_, i64>(16)? as u64,
        status: row.get(17)?,
        error: row.get(18)?,
    })
}

fn map_schedule(row: &rusqlite::Row<'_>) -> rusqlite::Result<Schedule> {
    let params_json: String = row.get(6)?;
    let params: ScheduleParams = serde_json::from_str(&params_json).unwrap_or_default();
    let mut schedule = Schedule {
        id: row.get(0)?,
        name: row.get(1)?,
        mode: row.get(2)?,
        enabled: row.get::<_, i64>(3)? != 0,
        prompt: row.get(4)?,
        negative_prompt: row.get(5)?,
        params,
        next_run_at: row.get(7)?,
        last_run_at: row.get(8)?,
        created_at: row.get(9)?,
    };
    // Old rows may still carry legacy prompt fields or the removed `random`
    // timing mode; migrate them defensively on every read so callers only see
    // the current model (random prompt choice lives in `prompt_list`).
    schedule.normalize_legacy();
    Ok(schedule)
}

fn map_model(row: &rusqlite::Row<'_>) -> rusqlite::Result<ModelRecord> {
    Ok(ModelRecord {
        id: row.get(0)?,
        file_name: row.get(1)?,
        path: row.get(2)?,
        size_bytes: row.get::<_, i64>(3)? as u64,
        family: row.get(4)?,
        status: row.get(5)?,
        message: row.get(6)?,
        added_at: row.get(7)?,
        is_default: false,
        loras: Vec::new(),
    })
}

/// LoRA adapters bound to a model, in their stored order (caller holds the lock).
fn read_model_loras(conn: &Connection, model_id: &str) -> Vec<LoraRef> {
    let Ok(mut stmt) = conn.prepare(
        "SELECT lora_id, weight FROM model_loras WHERE model_id=?1 ORDER BY position ASC, lora_id ASC",
    ) else {
        return Vec::new()
    };
    let Ok(rows) = stmt.query_map(params![model_id], |r| {
        Ok(LoraRef { lora_id: r.get(0)?, path: String::new(), weight: r.get(1)? })
    }) else {
        return Vec::new()
    };
    rows.filter_map(|r| r.ok()).collect()
}

fn map_lora(row: &rusqlite::Row<'_>) -> rusqlite::Result<LoraRecord> {
    Ok(LoraRecord {
        id: row.get(0)?,
        name: row.get(1)?,
        file_name: row.get(2)?,
        path: row.get(3)?,
        size_bytes: row.get::<_, i64>(4)? as u64,
        status: row.get(5)?,
        message: row.get(6)?,
        added_at: row.get(7)?,
    })
}

const JOB_COLS: &str = "id,status,priority,params_json,created_at,started_at,finished_at,error,image_path,history_id,attempts,stage,progress_step,progress_total,elapsed_ms";
const HISTORY_COLS: &str = "id,job_id,prompt,negative_prompt,model_id,model_name,backend,device,seed,width,height,steps,cfg_scale,sampler,created_at,image_path,duration_ms,status,error";
const SCHEDULE_COLS: &str = "id,name,mode,enabled,prompt,negative_prompt,params_json,next_run_at,last_run_at,created_at";
const MODEL_COLS: &str = "id,file_name,path,size_bytes,family,status,message,added_at";
const LORA_COLS: &str = "id,name,file_name,path,size_bytes,status,message,added_at";

impl Db {
    pub fn open(path: &Path) -> rusqlite::Result<Self> {
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let conn = Connection::open(path)?;
        let _ = conn.pragma_update(None, "journal_mode", "WAL");
        let _ = conn.pragma_update(None, "synchronous", "NORMAL");
        let db = Self { conn: Mutex::new(conn) };
        db.init()?;
        Ok(db)
    }

    pub fn open_in_memory() -> rusqlite::Result<Self> {
        let conn = Connection::open_in_memory()?;
        let db = Self { conn: Mutex::new(conn) };
        db.init()?;
        Ok(db)
    }

    fn init(&self) -> rusqlite::Result<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute_batch(
            r#"
            CREATE TABLE IF NOT EXISTS history (
                id TEXT PRIMARY KEY, job_id TEXT NOT NULL, prompt TEXT NOT NULL, negative_prompt TEXT NOT NULL,
                model_id TEXT NOT NULL, model_name TEXT NOT NULL, backend TEXT NOT NULL, device TEXT NOT NULL,
                seed INTEGER NOT NULL, width INTEGER NOT NULL, height INTEGER NOT NULL, steps INTEGER NOT NULL,
                cfg_scale REAL NOT NULL, sampler TEXT NOT NULL, created_at TEXT NOT NULL, image_path TEXT NOT NULL,
                duration_ms INTEGER NOT NULL, status TEXT NOT NULL, error TEXT NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_history_created ON history(created_at DESC);
            CREATE TABLE IF NOT EXISTS jobs (
                id TEXT PRIMARY KEY, status TEXT NOT NULL, priority INTEGER NOT NULL DEFAULT 0,
                params_json TEXT NOT NULL, created_at TEXT NOT NULL, started_at TEXT, finished_at TEXT,
                error TEXT, image_path TEXT, history_id TEXT, attempts INTEGER NOT NULL DEFAULT 0,
                stage TEXT NOT NULL DEFAULT '', progress_step INTEGER NOT NULL DEFAULT 0,
                progress_total INTEGER NOT NULL DEFAULT 0, elapsed_ms INTEGER NOT NULL DEFAULT 0
            );
            CREATE INDEX IF NOT EXISTS idx_jobs_status ON jobs(status);
            CREATE TABLE IF NOT EXISTS schedules (
                id TEXT PRIMARY KEY, name TEXT NOT NULL, mode TEXT NOT NULL, enabled INTEGER NOT NULL,
                prompt TEXT NOT NULL, negative_prompt TEXT NOT NULL, params_json TEXT NOT NULL,
                next_run_at TEXT, last_run_at TEXT, created_at TEXT NOT NULL
            );
            CREATE TABLE IF NOT EXISTS models (
                id TEXT PRIMARY KEY, file_name TEXT NOT NULL, path TEXT NOT NULL UNIQUE,
                size_bytes INTEGER NOT NULL, family TEXT NOT NULL, status TEXT NOT NULL,
                message TEXT NOT NULL, added_at TEXT NOT NULL
            );
            CREATE TABLE IF NOT EXISTS loras (
                id TEXT PRIMARY KEY, name TEXT NOT NULL, file_name TEXT NOT NULL, path TEXT NOT NULL UNIQUE,
                size_bytes INTEGER NOT NULL, status TEXT NOT NULL, message TEXT NOT NULL, added_at TEXT NOT NULL
            );
            CREATE TABLE IF NOT EXISTS model_loras (
                model_id TEXT NOT NULL, lora_id TEXT NOT NULL, weight REAL NOT NULL,
                position INTEGER NOT NULL, PRIMARY KEY (model_id, lora_id)
            );
            CREATE INDEX IF NOT EXISTS idx_model_loras_lora ON model_loras(lora_id);
            CREATE TABLE IF NOT EXISTS kv (key TEXT PRIMARY KEY, value TEXT NOT NULL);
            "#,
        )?;
        Ok(())
    }

    // ---------------- kv ----------------
    pub fn kv_get(&self, key: &str) -> Option<String> {
        let conn = self.conn.lock().unwrap();
        conn.query_row("SELECT value FROM kv WHERE key=?1", params![key], |r| r.get(0)).optional().ok().flatten()
    }

    pub fn kv_set(&self, key: &str, value: &str) {
        let conn = self.conn.lock().unwrap();
        let _ = conn.execute(
            "INSERT INTO kv(key,value) VALUES(?1,?2) ON CONFLICT(key) DO UPDATE SET value=excluded.value",
            params![key, value],
        );
    }

    pub fn kv_delete(&self, key: &str) {
        let conn = self.conn.lock().unwrap();
        let _ = conn.execute("DELETE FROM kv WHERE key=?1", params![key]);
    }

    // ---------------- jobs ----------------
    pub fn upsert_job(&self, job: &Job) -> rusqlite::Result<()> {
        let conn = self.conn.lock().unwrap();
        let params_json = serde_json::to_string(&job.params).unwrap_or_else(|_| "{}".into());
        conn.execute(
            "INSERT INTO jobs (id,status,priority,params_json,created_at,started_at,finished_at,error,image_path,history_id,attempts,stage,progress_step,progress_total,elapsed_ms)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15)
             ON CONFLICT(id) DO UPDATE SET status=excluded.status, priority=excluded.priority, params_json=excluded.params_json,
               started_at=excluded.started_at, finished_at=excluded.finished_at, error=excluded.error, image_path=excluded.image_path,
               history_id=excluded.history_id, attempts=excluded.attempts, stage=excluded.stage, progress_step=excluded.progress_step,
               progress_total=excluded.progress_total, elapsed_ms=excluded.elapsed_ms",
            params![
                job.id, job.status.as_str(), job.priority, params_json, job.created_at, job.started_at, job.finished_at,
                job.error, job.image_path, job.history_id, job.attempts as i64, job.stage, job.progress_step as i64,
                job.progress_total as i64, job.elapsed_ms as i64
            ],
        )?;
        Ok(())
    }

    pub fn get_job(&self, id: &str) -> Option<Job> {
        let conn = self.conn.lock().unwrap();
        conn.query_row(&format!("SELECT {JOB_COLS} FROM jobs WHERE id=?1"), params![id], map_job).optional().ok().flatten()
    }

    pub fn list_jobs(&self, status: &str) -> Vec<Job> {
        let conn = self.conn.lock().unwrap();
        let sql = format!("SELECT {JOB_COLS} FROM jobs WHERE status=?1 ORDER BY priority DESC, created_at ASC");
        let Ok(mut stmt) = conn.prepare(&sql) else { return Vec::new() };
        let Ok(rows) = stmt.query_map(params![status], map_job) else { return Vec::new() };
        rows.filter_map(|r| r.ok()).collect()
    }

    pub fn list_recent_jobs(&self, limit: u32) -> Vec<Job> {
        let conn = self.conn.lock().unwrap();
        let sql = format!("SELECT {JOB_COLS} FROM jobs ORDER BY created_at DESC LIMIT ?1");
        let Ok(mut stmt) = conn.prepare(&sql) else { return Vec::new() };
        let Ok(rows) = stmt.query_map(params![limit as i64], map_job) else { return Vec::new() };
        rows.filter_map(|r| r.ok()).collect()
    }

    /// Mark jobs left in `running` state by a previous process as interrupted.
    pub fn recover_interrupted_jobs(&self) -> usize {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "UPDATE jobs SET status='interrupted', finished_at=?1, error=COALESCE(error, 'The service or inference worker stopped unexpectedly') WHERE status='running'",
            params![now_rfc3339()],
        )
        .unwrap_or(0)
    }

    pub fn delete_job(&self, id: &str) {
        let conn = self.conn.lock().unwrap();
        let _ = conn.execute("DELETE FROM jobs WHERE id=?1", params![id]);
    }

    /// Drop old terminal jobs, keeping the newest `keep`.
    pub fn prune_finished_jobs(&self, keep: u32) {
        let conn = self.conn.lock().unwrap();
        let _ = conn.execute(
            "DELETE FROM jobs WHERE status NOT IN ('queued','running') AND id NOT IN (SELECT id FROM jobs WHERE status NOT IN ('queued','running') ORDER BY created_at DESC LIMIT ?1)",
            params![keep as i64],
        );
    }

    // ---------------- history ----------------
    pub fn insert_history(&self, h: &HistoryRecord) -> rusqlite::Result<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            &format!("INSERT OR REPLACE INTO history ({HISTORY_COLS}) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18,?19)"),
            params![
                h.id, h.job_id, h.prompt, h.negative_prompt, h.model_id, h.model_name, h.backend, h.device, h.seed,
                h.width as i64, h.height as i64, h.steps as i64, h.cfg_scale, h.sampler, h.created_at, h.image_path,
                h.duration_ms as i64, h.status, h.error
            ],
        )?;
        Ok(())
    }

    pub fn list_history(&self, q: &HistoryQuery) -> Vec<HistoryRecord> {
        let conn = self.conn.lock().unwrap();
        let limit = q.limit.clamp(1, 500) as i64;
        let offset = q.offset as i64;
        let text = format!("%{}%", q.text.trim());
        let sql = format!(
            "SELECT {HISTORY_COLS} FROM history WHERE status='completed' AND (?1='%%' OR prompt LIKE ?1) ORDER BY created_at DESC LIMIT ?2 OFFSET ?3"
        );
        let Ok(mut stmt) = conn.prepare(&sql) else { return Vec::new() };
        let Ok(rows) = stmt.query_map(params![text, limit, offset], map_history) else { return Vec::new() };
        rows.filter_map(|r| r.ok()).collect()
    }

    pub fn get_history(&self, id: &str) -> Option<HistoryRecord> {
        let conn = self.conn.lock().unwrap();
        conn.query_row(&format!("SELECT {HISTORY_COLS} FROM history WHERE id=?1"), params![id], map_history)
            .optional()
            .ok()
            .flatten()
    }

    pub fn delete_history(&self, id: &str) -> Option<HistoryRecord> {
        let rec = self.get_history(id);
        if rec.is_some() {
            let conn = self.conn.lock().unwrap();
            let _ = conn.execute("DELETE FROM history WHERE id=?1", params![id]);
        }
        rec
    }

    /// Delete the oldest history rows so at most `keep` newest remain,
    /// returning the removed records. `keep == 0` keeps everything.
    pub fn prune_history(&self, keep: u32) -> Vec<HistoryRecord> {
        if keep == 0 {
            return Vec::new();
        }
        let conn = self.conn.lock().unwrap();
        let sql = format!(
            "SELECT {HISTORY_COLS} FROM history ORDER BY created_at DESC, rowid DESC LIMIT -1 OFFSET ?1"
        );
        let Ok(mut stmt) = conn.prepare(&sql) else { return Vec::new() };
        let Ok(rows) = stmt.query_map(params![keep as i64], map_history) else { return Vec::new() };
        let removed: Vec<HistoryRecord> = rows.filter_map(|r| r.ok()).collect();
        for rec in &removed {
            let _ = conn.execute("DELETE FROM history WHERE id=?1", params![rec.id]);
        }
        removed
    }

    // ---------------- schedules ----------------
    pub fn upsert_schedule(&self, s: &Schedule) -> rusqlite::Result<()> {
        let conn = self.conn.lock().unwrap();
        let params_json = serde_json::to_string(&s.params).unwrap_or_else(|_| "{}".into());
        conn.execute(
            "INSERT INTO schedules (id,name,mode,enabled,prompt,negative_prompt,params_json,next_run_at,last_run_at,created_at)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10)
             ON CONFLICT(id) DO UPDATE SET name=excluded.name, mode=excluded.mode, enabled=excluded.enabled,
               prompt=excluded.prompt, negative_prompt=excluded.negative_prompt, params_json=excluded.params_json,
               next_run_at=excluded.next_run_at, last_run_at=excluded.last_run_at",
            params![
                s.id, s.name, s.mode, if s.enabled { 1 } else { 0 }, s.prompt, s.negative_prompt, params_json,
                s.next_run_at, s.last_run_at, s.created_at
            ],
        )?;
        Ok(())
    }

    pub fn list_schedules(&self) -> Vec<Schedule> {
        let conn = self.conn.lock().unwrap();
        let sql = format!("SELECT {SCHEDULE_COLS} FROM schedules ORDER BY created_at ASC");
        let Ok(mut stmt) = conn.prepare(&sql) else { return Vec::new() };
        let Ok(rows) = stmt.query_map([], map_schedule) else { return Vec::new() };
        rows.filter_map(|r| r.ok()).collect()
    }

    pub fn get_schedule(&self, id: &str) -> Option<Schedule> {
        let conn = self.conn.lock().unwrap();
        conn.query_row(&format!("SELECT {SCHEDULE_COLS} FROM schedules WHERE id=?1"), params![id], map_schedule)
            .optional()
            .ok()
            .flatten()
    }

    pub fn delete_schedule(&self, id: &str) {
        let conn = self.conn.lock().unwrap();
        let _ = conn.execute("DELETE FROM schedules WHERE id=?1", params![id]);
    }

    // ---------------- models ----------------
    pub fn upsert_model(&self, m: &ModelRecord) -> rusqlite::Result<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO models (id,file_name,path,size_bytes,family,status,message,added_at)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8)
             ON CONFLICT(id) DO UPDATE SET file_name=excluded.file_name, path=excluded.path, size_bytes=excluded.size_bytes,
               family=excluded.family, status=excluded.status, message=excluded.message",
            params![m.id, m.file_name, m.path, m.size_bytes as i64, m.family, m.status, m.message, m.added_at],
        )?;
        Ok(())
    }

    pub fn list_models(&self) -> Vec<ModelRecord> {
        let conn = self.conn.lock().unwrap();
        let sql = format!("SELECT {MODEL_COLS} FROM models ORDER BY added_at ASC");
        let Ok(mut stmt) = conn.prepare(&sql) else { return Vec::new() };
        let Ok(rows) = stmt.query_map([], map_model) else { return Vec::new() };
        let mut models: Vec<ModelRecord> = rows.filter_map(|r| r.ok()).collect();
        for m in &mut models {
            m.loras = read_model_loras(&conn, &m.id);
        }
        models
    }

    pub fn get_model(&self, id: &str) -> Option<ModelRecord> {
        let conn = self.conn.lock().unwrap();
        let mut m: ModelRecord = conn
            .query_row(&format!("SELECT {MODEL_COLS} FROM models WHERE id=?1"), params![id], map_model)
            .optional()
            .ok()
            .flatten()?;
        m.loras = read_model_loras(&conn, &m.id);
        Some(m)
    }

    pub fn get_model_by_path(&self, path: &str) -> Option<ModelRecord> {
        let conn = self.conn.lock().unwrap();
        let mut m: ModelRecord = conn
            .query_row(&format!("SELECT {MODEL_COLS} FROM models WHERE path=?1"), params![path], map_model)
            .optional()
            .ok()
            .flatten()?;
        m.loras = read_model_loras(&conn, &m.id);
        Some(m)
    }

    pub fn delete_model(&self, id: &str) {
        let conn = self.conn.lock().unwrap();
        let _ = conn.execute("DELETE FROM model_loras WHERE model_id=?1", params![id]);
        let _ = conn.execute("DELETE FROM models WHERE id=?1", params![id]);
    }

    /// LoRA adapters inherited by a model, ordered as stored.
    pub fn model_loras(&self, model_id: &str) -> Vec<LoraRef> {
        let conn = self.conn.lock().unwrap();
        read_model_loras(&conn, model_id)
    }

    /// Replace the LoRA adapters bound to a model. Blank ids are skipped,
    /// duplicates keep the first occurrence, at most 16 are stored and weights
    /// are clamped into the valid range.
    pub fn set_model_loras(&self, model_id: &str, loras: &[LoraRef]) -> rusqlite::Result<()> {
        let mut seen = std::collections::HashSet::new();
        let cleaned: Vec<(&str, f32)> = loras
            .iter()
            .filter_map(|l| {
                let id = l.lora_id.trim();
                if id.is_empty() || !seen.insert(id.to_string()) {
                    return None;
                }
                let w = if l.weight.is_finite() { l.weight.clamp(-4.0, 4.0) } else { 1.0 };
                Some((id, w))
            })
            .take(16)
            .collect();
        let mut conn = self.conn.lock().unwrap();
        let tx = conn.transaction()?;
        tx.execute("DELETE FROM model_loras WHERE model_id=?1", params![model_id])?;
        {
            let mut stmt = tx.prepare(
                "INSERT INTO model_loras (model_id, lora_id, weight, position) VALUES (?1,?2,?3,?4)",
            )?;
            for (pos, (lora_id, weight)) in cleaned.iter().enumerate() {
                stmt.execute(params![model_id, lora_id, weight, pos as i64])?;
            }
        }
        tx.commit()
    }

    // ---------------- loras ----------------
    pub fn upsert_lora(&self, l: &LoraRecord) -> rusqlite::Result<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO loras (id,name,file_name,path,size_bytes,status,message,added_at)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8)
             ON CONFLICT(id) DO UPDATE SET name=excluded.name, file_name=excluded.file_name, path=excluded.path,
               size_bytes=excluded.size_bytes, status=excluded.status, message=excluded.message",
            params![
                l.id,
                l.name,
                l.file_name,
                l.path,
                l.size_bytes as i64,
                l.status,
                l.message,
                l.added_at
            ],
        )?;
        Ok(())
    }

    pub fn list_loras(&self) -> Vec<LoraRecord> {
        let conn = self.conn.lock().unwrap();
        let sql = format!("SELECT {LORA_COLS} FROM loras ORDER BY added_at ASC, name ASC");
        let Ok(mut stmt) = conn.prepare(&sql) else { return Vec::new() };
        let Ok(rows) = stmt.query_map([], map_lora) else { return Vec::new() };
        rows.filter_map(|r| r.ok()).collect()
    }

    pub fn get_lora(&self, id: &str) -> Option<LoraRecord> {
        let conn = self.conn.lock().unwrap();
        conn.query_row(&format!("SELECT {LORA_COLS} FROM loras WHERE id=?1"), params![id], map_lora)
            .optional()
            .ok()
            .flatten()
    }

    pub fn get_lora_by_path(&self, path: &str) -> Option<LoraRecord> {
        let conn = self.conn.lock().unwrap();
        conn.query_row(&format!("SELECT {LORA_COLS} FROM loras WHERE path=?1"), params![path], map_lora)
            .optional()
            .ok()
            .flatten()
    }

    pub fn delete_lora(&self, id: &str) {
        let conn = self.conn.lock().unwrap();
        let _ = conn.execute("DELETE FROM model_loras WHERE lora_id=?1", params![id]);
        let _ = conn.execute("DELETE FROM loras WHERE id=?1", params![id]);
    }

    /// Rewrite stored absolute paths after the data root moved from `old_root`
    /// to `new_root` (legacy `<old_root>\images` maps to `new_images`).
    /// Covers library records, history, jobs and LoRA paths embedded in job or
    /// schedule parameters. Returns the number of updated rows.
    pub fn rewrite_legacy_paths(&self, old_root: &Path, new_root: &Path, new_images: &Path) -> usize {
        let rewrite = |p: &str| crate::paths::rewrite_legacy_path(p, old_root, new_root, new_images);
        let mut conn = self.conn.lock().unwrap();
        let Ok(tx) = conn.transaction() else { return 0 };
        let mut updated = 0usize;

        for table in ["models", "loras"] {
            let rows: Vec<(String, String)> = tx
                .prepare(&format!("SELECT id, path FROM {table}"))
                .and_then(|mut st| {
                    st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?
                        .collect::<rusqlite::Result<Vec<_>>>()
                })
                .unwrap_or_default();
            for (id, path) in rows {
                if let Some(new_path) = rewrite(&path) {
                    // A rescan may already have registered the file at its new
                    // path; drop the stale legacy row instead of failing UNIQUE.
                    let ok = tx
                        .execute(&format!("UPDATE {table} SET path=?1 WHERE id=?2"), params![new_path, id])
                        .is_ok();
                    if ok {
                        updated += 1;
                    } else {
                        let _ = tx.execute(&format!("DELETE FROM {table} WHERE id=?1"), params![id]);
                    }
                }
            }
        }

        let history: Vec<(String, String)> = tx
            .prepare("SELECT id, image_path FROM history")
            .and_then(|mut st| {
                st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?
                    .collect::<rusqlite::Result<Vec<_>>>()
            })
            .unwrap_or_default();
        for (id, path) in history {
            if let Some(new_path) = rewrite(&path) {
                if tx.execute("UPDATE history SET image_path=?1 WHERE id=?2", params![new_path, id]).is_ok() {
                    updated += 1;
                }
            }
        }

        let jobs: Vec<(String, Option<String>)> = tx
            .prepare("SELECT id, image_path FROM jobs")
            .and_then(|mut st| {
                st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, Option<String>>(1)?)))?
                    .collect::<rusqlite::Result<Vec<_>>>()
            })
            .unwrap_or_default();
        for (id, path) in jobs {
            if let Some(path) = path {
                if let Some(new_path) = rewrite(&path) {
                    if tx.execute("UPDATE jobs SET image_path=?1 WHERE id=?2", params![new_path, id]).is_ok() {
                        updated += 1;
                    }
                }
            }
        }

        for (table, key_col) in [("jobs", "params_json"), ("schedules", "params_json")] {
            let rows: Vec<(String, String)> = tx
                .prepare(&format!("SELECT id, {key_col} FROM {table}"))
                .and_then(|mut st| {
                    st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?
                        .collect::<rusqlite::Result<Vec<_>>>()
                })
                .unwrap_or_default();
            for (id, raw) in rows {
                let Ok(mut value) = serde_json::from_str::<serde_json::Value>(&raw) else { continue };
                if rewrite_json_paths(&mut value, &rewrite) {
                    if let Ok(new_raw) = serde_json::to_string(&value) {
                        if tx
                            .execute(&format!("UPDATE {table} SET {key_col}=?1 WHERE id=?2"), params![new_raw, id])
                            .is_ok()
                        {
                            updated += 1;
                        }
                    }
                }
            }
        }

        if tx.commit().is_ok() {
            updated
        } else {
            0
        }
    }
}

fn rewrite_json_paths(value: &mut serde_json::Value, rewrite: &impl Fn(&str) -> Option<String>) -> bool {
    match value {
        serde_json::Value::String(s) => {
            if let Some(new_path) = rewrite(s) {
                *s = new_path;
                true
            } else {
                false
            }
        }
        serde_json::Value::Array(items) => {
            let mut changed = false;
            for item in items {
                changed |= rewrite_json_paths(item, rewrite);
            }
            changed
        }
        serde_json::Value::Object(map) => {
            let mut changed = false;
            for (_, item) in map.iter_mut() {
                changed |= rewrite_json_paths(item, rewrite);
            }
            changed
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lora_crud_roundtrip() {
        let db = Db::open_in_memory().unwrap();
        assert!(db.list_loras().is_empty());
        let l = LoraRecord {
            id: "l1".into(),
            name: "style".into(),
            file_name: "style.safetensors".into(),
            path: "C:/data/style.safetensors".into(),
            size_bytes: 4096,
            status: "unverified".into(),
            message: "imported".into(),
            added_at: now_rfc3339(),
        };
        db.upsert_lora(&l).unwrap();
        assert_eq!(db.list_loras(), vec![l.clone()]);
        assert_eq!(db.get_lora("l1"), Some(l.clone()));
        assert_eq!(db.get_lora_by_path(&l.path), Some(l.clone()));
        let mut l2 = l.clone();
        l2.status = "ready".into();
        db.upsert_lora(&l2).unwrap();
        assert_eq!(db.get_lora("l1").unwrap().status, "ready");
        db.delete_lora("l1");
        assert!(db.list_loras().is_empty());
    }

    #[test]
    fn model_loras_roundtrip_and_cleanup() {
        let db = Db::open_in_memory().unwrap();
        let m = ModelRecord {
            id: "m1".into(),
            file_name: "m.gguf".into(),
            path: "C:/data/m.gguf".into(),
            size_bytes: 2048,
            family: "SD 1.x".into(),
            status: "ready".into(),
            message: String::new(),
            added_at: now_rfc3339(),
            is_default: false,
            loras: Vec::new(),
        };
        db.upsert_model(&m).unwrap();
        assert!(db.get_model("m1").unwrap().loras.is_empty());

        db.set_model_loras(
            "m1",
            &[
                LoraRef::new("l1", 0.8),
                LoraRef::new("l2", 9.0),
                LoraRef::new("l1", 0.1),
                LoraRef::new("  ", 1.0),
            ],
        )
        .unwrap();
        let got = db.get_model("m1").unwrap();
        assert_eq!(got.loras, vec![LoraRef::new("l1", 0.8), LoraRef::new("l2", 4.0)]);
        assert_eq!(db.list_models()[0].loras.len(), 2);
        assert_eq!(db.model_loras("m1").len(), 2);

        // Deleting a LoRA removes it from every model binding.
        db.delete_lora("l1");
        assert_eq!(db.get_model("m1").unwrap().loras, vec![LoraRef::new("l2", 4.0)]);

        // Replacing with an empty list clears bindings.
        db.set_model_loras("m1", &[]).unwrap();
        assert!(db.get_model("m1").unwrap().loras.is_empty());

        // Deleting the model drops its bindings.
        db.set_model_loras("m1", &[LoraRef::new("l2", 1.0)]).unwrap();
        db.delete_model("m1");
        assert!(db.model_loras("m1").is_empty());
        assert!(db.get_model("m1").is_none());
    }

    #[test]
    fn old_schedule_params_default_new_fields() {
        let db = Db::open_in_memory().unwrap();
        let s = Schedule {
            id: "s1".into(),
            name: "legacy".into(),
            mode: "daily".into(),
            enabled: true,
            prompt: "p".into(),
            negative_prompt: String::new(),
            params: ScheduleParams { time: "09:00".into(), ..Default::default() },
            next_run_at: None,
            last_run_at: None,
            created_at: now_rfc3339(),
        };
        db.upsert_schedule(&s).unwrap();
        let got = db.get_schedule("s1").unwrap();
        assert!(got.params.backend.is_none());
        assert!(got.params.loras.is_none());
        assert!(got.params.prompt_list.is_empty());
        assert!(got.params.categories.is_empty());
        assert!(got.params.custom_prompt.is_none());
        assert!(!got.params.require_idle);
        assert_eq!(got.params.max_cpu_percent, 0.0);
    }

    fn insert_legacy_schedule(db: &Db, id: &str, mode: &str, prompt: &str, params_json: &str) {
        let conn = db.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO schedules (id,name,mode,enabled,prompt,negative_prompt,params_json,next_run_at,last_run_at,created_at)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10)",
            params![id, "legacy", mode, 1, prompt, "", params_json, None::<String>, None::<String>, now_rfc3339()],
        )
        .unwrap();
    }

    #[test]
    fn legacy_random_schedule_categories_migrate_to_prompt_list_on_load() {
        let db = Db::open_in_memory().unwrap();
        insert_legacy_schedule(
            &db,
            "s-cats",
            "random",
            "",
            r#"{"time":"09:00","interval_minutes":60,"categories":["Space","custom:misty valley","custom:   ","custom:golden field"],"custom_prompt":null}"#,
        );
        let got = db.get_schedule("s-cats").unwrap();
        assert_eq!(got.mode, "interval");
        assert_eq!(got.prompt, "");
        assert_eq!(
            got.params.prompt_list,
            vec![
                SchedulePrompt {
                    prompt: "misty valley".into(),
                    negative_prompt: String::new(),
                },
                SchedulePrompt {
                    prompt: "golden field".into(),
                    negative_prompt: String::new(),
                },
            ]
        );
        assert!(got.params.categories.is_empty());
        assert!(got.params.custom_prompt.is_none());

        // Saving the migrated schedule never writes the legacy keys back.
        db.upsert_schedule(&got).unwrap();
        let raw: String = db
            .conn
            .lock()
            .unwrap()
            .query_row("SELECT params_json FROM schedules WHERE id='s-cats'", [], |r| r.get(0))
            .unwrap();
        assert!(raw.contains("prompt_list"));
        assert!(!raw.contains("categories"));
        assert!(!raw.contains("custom_prompt"));
        let reloaded = db.get_schedule("s-cats").unwrap();
        assert_eq!(reloaded.params.prompt_list, got.params.prompt_list);
    }

    #[test]
    fn legacy_random_schedule_custom_prompt_migrates_to_fixed_prompt() {
        let db = Db::open_in_memory().unwrap();
        insert_legacy_schedule(
            &db,
            "s-custom",
            "random",
            "",
            r#"{"time":"09:00","interval_minutes":60,"categories":["Space","custom:other"],"custom_prompt":"my fixed prompt"}"#,
        );
        let got = db.get_schedule("s-custom").unwrap();
        assert_eq!(got.mode, "interval");
        assert_eq!(got.prompt, "my fixed prompt");
        assert!(got.params.prompt_list.is_empty());
        assert!(got.params.categories.is_empty());
        assert!(got.params.custom_prompt.is_none());
        assert!(got.validate().is_ok());
    }

    #[test]
    fn prune_history_keeps_newest_and_returns_removed() {
        let dir = std::env::temp_dir().join(format!("wai-db-prune-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let db = Db::open(&dir.join("test.db")).unwrap();
        let make = |id: &str, created_at: &str| HistoryRecord {
            id: id.into(),
            job_id: format!("job-{id}"),
            prompt: format!("prompt {id}"),
            negative_prompt: String::new(),
            model_id: "m1".into(),
            model_name: "model".into(),
            backend: "cpu".into(),
            device: String::new(),
            seed: 1,
            width: 512,
            height: 512,
            steps: 20,
            cfg_scale: 7.0,
            sampler: "euler".into(),
            created_at: created_at.into(),
            image_path: format!("C:/images/{id}.png"),
            duration_ms: 100,
            status: "completed".into(),
            error: String::new(),
        };
        for (id, ts) in [
            ("h1", "2026-01-01T00:00:01Z"),
            ("h2", "2026-01-01T00:00:02Z"),
            ("h3", "2026-01-01T00:00:03Z"),
        ] {
            db.insert_history(&make(id, ts)).unwrap();
        }
        // keep >= count is a no-op.
        assert!(db.prune_history(3).is_empty());
        assert!(db.prune_history(10).is_empty());
        // keep == 0 is unlimited and returns nothing.
        assert!(db.prune_history(0).is_empty());
        // No limit applied yet: all 3 records remain.
        let q = HistoryQuery { text: String::new(), limit: 10, offset: 0 };
        assert_eq!(db.list_history(&q).len(), 3);
        // Pruning to 2 removes exactly the oldest record.
        let removed = db.prune_history(2);
        assert_eq!(removed.len(), 1);
        assert_eq!(removed[0].id, "h1");
        let remaining: Vec<String> = db.list_history(&q).into_iter().map(|r| r.id).collect();
        assert_eq!(remaining, vec!["h3".to_string(), "h2".to_string()]);
        assert!(db.get_history("h1").is_none());
        drop(db);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
