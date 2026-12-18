//! Runs of scheduled tasks (`schedule.rs`): the clock, a run as a chat of its own, the commands.

use super::agent::{answer_as_agent, SubtaskLink};
use super::*;
use crate::schedule::ScheduledTask;
use crate::sync::LockExt;
use std::collections::BTreeSet;
use std::sync::Mutex;
use std::time::Duration;

/// How often the clock looks for due tasks. The first look waits too: the model server often
/// starts together with the app.
const CHECK_EVERY: Duration = Duration::from_secs(30);

/// Tasks running now: one never overlaps itself.
static RUNNING: Mutex<BTreeSet<String>> = Mutex::new(BTreeSet::new());

/// Starts due tasks while the app runs.
pub fn task_scheduler(app: &AppHandle) {
    let app = app.clone();
    std::thread::spawn(move || loop {
        std::thread::sleep(CHECK_EVERY);
        for task in app.state::<AppState>().db.due_tasks(crate::db::now_ms()) {
            start(&app, task);
        }
    });
}

/// Starts a run in the background; `false` = the task is already running.
fn start(app: &AppHandle, task: ScheduledTask) -> bool {
    if !RUNNING.lock_ok().insert(task.id.clone()) {
        return false;
    }
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        log::info!("scheduled task started");
        if let Err(message) = run(&app, &task).await {
            log::warn!("scheduled task failed: {message}");
            let _ = app.state::<AppState>().db.task_failed(&task.id, &message);
            crate::notify::send(&app, crate::notify::task_failed(&task.name, &message));
        }
        RUNNING.lock_ok().remove(&task.id);
        // After `RUNNING`: the settings window reads the tasks again on this event.
        let _ = app.emit(events::TASKS_CHANGED, ());
    });
    true
}

/// The run as a chat: named after the task and the day, with the task's folder; only reading
/// unless the task may change things (and then every change asks, see `approval.rs`).
fn open_chat(st: &AppState, task: &ScheduledTask, profile: Option<&str>, model: &str) -> Result<String, String> {
    let when = chrono::Local::now().format("%d.%m, %H:%M");
    let session = st.db.create_session(&format!("{} · {when}", task.name)).map_err(|e| e.0)?;
    let dirs: Vec<String> = task.folder.iter().cloned().collect();
    st.db.set_folders(&session.id, &dirs).map_err(|e| e.0)?;
    st.db.set_session_agent(&session.id, Some(true)).map_err(|e| e.0)?;
    st.db.set_session_read_only(&session.id, task.read_only).map_err(|e| e.0)?;
    st.db.set_session_model(&session.id, model).map_err(|e| e.0)?;
    // The run's chat stays on the task's connection (none = it takes the active one).
    st.db.set_session_profile(&session.id, profile).map_err(|e| e.0)?;
    Ok(session.id)
}

async fn run(app: &AppHandle, task: &ScheduledTask) -> Result<(), String> {
    let st = app.state::<AppState>();
    let (profile, model) = crate::schedule::run_profile(&st.settings.get(), task);
    let session_id =
        if model.trim().is_empty() { None } else { Some(open_chat(&st, task, profile.as_deref(), &model)?) };
    st.db.task_started(&task.id, crate::db::now_ms(), session_id.as_deref()).map_err(|e| e.0)?;
    let session_id = session_id.ok_or_else(|| tr!("schedule.no-model"))?;
    let _ = app.emit(events::TASKS_CHANGED, ());
    // Panes and the sidebar follow the run like a subtask's (it has no parent chat).
    let link = SubtaskLink { parent_id: String::new(), call_id: task.id.clone(), title: task.name.clone() };
    link.emit(app, &session_id, "running", 0, None);
    let req = ChatRequest {
        session_id: session_id.clone(),
        message: task.prompt.clone(),
        model,
        attachments: None,
        regenerate: None,
        compare: None,
    };
    let result = answer_as_agent(app, &req, Some(link.clone())).await;
    let status = match &result {
        Ok(run) if run.cancelled => "cancelled",
        Ok(_) => "done",
        Err(_) => "error",
    };
    link.emit(app, &session_id, status, 0, None);
    match result {
        Ok(run) => {
            emit_done(app, session_id, Reply { content: run.text, ..Default::default() }, run.cancelled);
            Ok(())
        }
        Err(message) => {
            emit_error(app, session_id, message.clone());
            Err(message)
        }
    }
}

#[tauri::command]
pub fn scheduled_tasks(state: State<'_, AppState>) -> Result<Vec<ScheduledTask>, String> {
    let mut all = state.db.scheduled_tasks().map_err(|e| e.0)?;
    let running = RUNNING.lock_ok();
    for task in &mut all {
        task.running = running.contains(&task.id);
    }
    Ok(all)
}

/// Creates (empty id) or changes a task; returns its id.
#[tauri::command]
pub fn save_scheduled_task(state: State<'_, AppState>, task: ScheduledTask) -> Result<String, String> {
    state.db.save_scheduled_task(&task)
}

#[tauri::command]
pub fn delete_scheduled_task(state: State<'_, AppState>, id: String) -> Result<(), String> {
    state.db.delete_scheduled_task(&id).map_err(|e| e.0)
}

/// "Uruchom teraz"; `false` = it is already running.
#[tauri::command]
pub fn run_scheduled_task(app: AppHandle, id: String) -> bool {
    app.state::<AppState>().db.scheduled_task(&id).is_some_and(|task| start(&app, task))
}
