//! Control protocol between the GUI / user agent and the Wallpaper AI service.
//!
//! Messages are JSON encoded and framed with a 4-byte little-endian length
//! prefix. Large binary data (images) is never embedded: only validated local
//! file paths or history ids cross the pipe.

use serde::{Deserialize, Serialize};
use wallpaper_core::*;

fn default_true() -> bool {
    true
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "cmd", rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Request {
    Ping,
    GetStatus,
    GetModels,
    /// Validate a model file and either copy it into the library or register
    /// the original path for in-place use (`copy_to_library: false`).
    ImportModel {
        path: String,
        #[serde(default = "default_true")]
        copy_to_library: bool,
    },
    RemoveModel {
        model_id: String,
        #[serde(default)]
        delete_loras: bool,
    },
    GetDevices,
    GetSettings,
    UpdateSettings { settings: Settings },
    GenerateImage {
        params: GenerationParams,
        #[serde(default)]
        priority: Option<i32>,
    },
    CancelGeneration { job_id: String },
    RetryJob { job_id: String },
    RemoveJob { job_id: String },
    GetJobs {
        #[serde(default)]
        limit: Option<u32>,
    },
    PauseScheduling { paused: bool },
    GetHistory {
        query: HistoryQuery,
    },
    DeleteHistory {
        id: String,
        #[serde(default)]
        delete_file: bool,
    },
    GetSchedules,
    CreateSchedule { schedule: Schedule },
    UpdateSchedule { schedule: Schedule },
    DeleteSchedule { id: String },
    RunScheduleNow { id: String },
    ApplyWallpaper {
        path: String,
        #[serde(default)]
        fit: Option<String>,
        #[serde(default)]
        monitor_id: Option<String>,
        #[serde(default)]
        target: Option<String>,
    },
    RestorePreviousWallpaper,
    /// Apply the generated image of a completed job to the desktop and, when
    /// desktop notifications are enabled, replace its completion toast with a
    /// localized "wallpaper updated" notification carrying an undo action.
    ApplyJobWallpaper { job_id: String },
    RestartWorker,
    /// Unload the inference model from memory immediately (used when the GUI
    /// window closes/hides; an active generation is cancelled first).
    ReleaseMemory,
    /// Resource usage of the backend processes (service + worker) for the
    /// bottom monitor bar; not whole-PC metrics.
    GetAppMetrics,
    GetLogs {
        #[serde(default)]
        lines: Option<u32>,
    },
    GetSystemMetrics,
    /// Periodic polling from the per-user agent running in the interactive session.
    AgentPoll { poll: AgentPoll },
    /// Validate that a model can be loaded by the default engine build.
    ProbeModel { model_id: String },
    GetMonitors,
    /// List imported LoRA adapters.
    GetLoras,
    /// Copy/register a LoRA adapter file into the LoRA library, or register
    /// the original path for in-place use (`copy_to_library: false`).
    ImportLora {
        path: String,
        #[serde(default = "default_true")]
        copy_to_library: bool,
    },
    RemoveLora { lora_id: String },
    /// Replace the LoRA adapters inherited by a model (an empty list clears
    /// them). Responds with the updated `Response::Models` catalog.
    SetModelLoras {
        model_id: String,
        #[serde(default)]
        loras: Vec<LoraRef>,
    },
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Response {
    Ok,
    Pong { version: String },
    Status { status: ServiceStatus },
    Models { models: Vec<ModelRecord>, models_dir: String },
    Devices { devices: Vec<DeviceInfo> },
    Settings { settings: Settings },
    Job { job: Job },
    Jobs { jobs: Vec<Job> },
    History { items: Vec<HistoryRecord> },
    Schedules { schedules: Vec<Schedule> },
    Logs { lines: Vec<String> },
    Metrics { metrics: SystemMetrics },
    AppMetrics { metrics: AppMetrics },
    AgentActions {
        actions: Vec<WallpaperAction>,
        scheduler_paused: bool,
        /// Quiet/background job to describe in the agent's live progress
        /// notification (with Cancel), when notifications are enabled.
        #[serde(default)]
        notification_job: Option<Job>,
        /// Resolved notification language code (`"ru"` or `"en"`) for the
        /// agent-side live progress toast.
        #[serde(default)]
        notification_language: String,
    },
    Monitors { monitors: Vec<MonitorInfo> },
    ProbeResult { ok: bool, model_name: String, message: String },
    Loras { loras: Vec<LoraRecord>, loras_dir: String },
    Error { code: String, message: String },
}

impl Response {
    pub fn error(code: &str, message: impl Into<String>) -> Self {
        Response::Error { code: code.to_string(), message: message.into() }
    }
    pub fn is_error(&self) -> bool {
        matches!(self, Response::Error { .. })
    }
}

/// Convenience trait for turning `Response::Error` into `Err(String)`.
pub trait ResponseExt {
    fn into_result(self) -> Result<Response, String>;
}

impl ResponseExt for Response {
    fn into_result(self) -> Result<Response, String> {
        match self {
            Response::Error { message, .. } => Err(message),
            other => Ok(other),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn import_requests_default_to_copying_and_accept_in_place() {
        let m: Request =
            serde_json::from_str(r#"{"cmd":"IMPORT_MODEL","path":"D:\\m.gguf"}"#).unwrap();
        assert!(matches!(m, Request::ImportModel { copy_to_library: true, .. }));
        let m: Request = serde_json::from_str(
            r#"{"cmd":"IMPORT_MODEL","path":"D:\\m.gguf","copy_to_library":false}"#,
        )
        .unwrap();
        assert!(matches!(m, Request::ImportModel { copy_to_library: false, .. }));
        let l: Request =
            serde_json::from_str(r#"{"cmd":"IMPORT_LORA","path":"D:\\l.safetensors"}"#).unwrap();
        assert!(matches!(l, Request::ImportLora { copy_to_library: true, .. }));
        let l: Request = serde_json::from_str(
            r#"{"cmd":"IMPORT_LORA","path":"D:\\l.safetensors","copy_to_library":false}"#,
        )
        .unwrap();
        assert!(matches!(l, Request::ImportLora { copy_to_library: false, .. }));
    }

    #[test]
    fn set_model_loras_parses_and_defaults_weight() {
        let r: Request = serde_json::from_str(
            r#"{"cmd":"SET_MODEL_LORAS","model_id":"m1","loras":[{"lora_id":"l1","weight":0.8},{"lora_id":"l2"}]}"#,
        )
        .unwrap();
        match r {
            Request::SetModelLoras { model_id, loras } => {
                assert_eq!(model_id, "m1");
                assert_eq!(loras, vec![LoraRef::new("l1", 0.8), LoraRef::new("l2", 1.0)]);
            }
            other => panic!("unexpected request: {other:?}"),
        }
        let cleared: Request =
            serde_json::from_str(r#"{"cmd":"SET_MODEL_LORAS","model_id":"m1","loras":[]}"#).unwrap();
        assert!(matches!(cleared, Request::SetModelLoras { loras, .. } if loras.is_empty()));
        let omitted: Request =
            serde_json::from_str(r#"{"cmd":"SET_MODEL_LORAS","model_id":"m1"}"#).unwrap();
        assert!(matches!(omitted, Request::SetModelLoras { loras, .. } if loras.is_empty()));
    }

    #[test]
    fn generation_params_use_model_loras_defaults_false() {
        let p: GenerationParams = serde_json::from_str(
            r#"{"prompt":"p","width":512,"height":512,"steps":8,"cfg_scale":7.0,"seed":-1}"#,
        )
        .unwrap();
        assert!(!p.use_model_loras);
        assert!(p.loras.is_empty());
    }

    #[test]
    fn apply_job_wallpaper_request_roundtrips() {
        let req: Request = serde_json::from_str(
            r#"{"cmd":"APPLY_JOB_WALLPAPER","job_id":"job-1"}"#,
        )
        .unwrap();
        assert!(matches!(req, Request::ApplyJobWallpaper { job_id } if job_id == "job-1"));
        let json = serde_json::to_string(&Request::ApplyJobWallpaper { job_id: "job-1".into() })
            .unwrap();
        assert_eq!(json, r#"{"cmd":"APPLY_JOB_WALLPAPER","job_id":"job-1"}"#);
    }

    #[test]
    fn agent_actions_defaults_notification_language_for_older_payloads() {
        let resp: Response = serde_json::from_str(
            r#"{"kind":"AGENT_ACTIONS","actions":[],"scheduler_paused":false}"#,
        )
        .unwrap();
        match resp {
            Response::AgentActions {
                notification_language,
                notification_job,
                ..
            } => {
                assert!(notification_language.is_empty());
                assert!(notification_job.is_none());
            }
            other => panic!("unexpected response: {other:?}"),
        }

        let resp: Response = serde_json::from_str(
            r#"{"kind":"AGENT_ACTIONS","actions":[],"scheduler_paused":true,"notification_language":"ru"}"#,
        )
        .unwrap();
        match resp {
            Response::AgentActions {
                notification_language,
                scheduler_paused,
                ..
            } => {
                assert_eq!(notification_language, "ru");
                assert!(scheduler_paused);
            }
            other => panic!("unexpected response: {other:?}"),
        }
    }
}
