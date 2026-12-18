//! Scheduled tasks (Ustawienia → Zadania): a question the app asks the model by itself at set
//! times. Every run is a new chat. Without the user at the keyboard the rules are strict: a task
//! only reads unless the user lets it change things, and then every change still waits for consent —
//! a scheduled run is never autonomous. Tasks start only while the app runs (the tray is enough);
//! times missed while it was off are made up with one run.

use crate::db::{now_ms, Db, RusqliteError};
use chrono::{DateTime, Datelike, Duration, Local, NaiveTime, TimeZone};
use rusqlite::{params, OptionalExtension, Row};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

pub const SCHEMA: &str = r#"
CREATE TABLE IF NOT EXISTS scheduled_tasks (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    prompt TEXT NOT NULL,
    days TEXT NOT NULL,
    time TEXT NOT NULL,
    every_hours INTEGER NOT NULL DEFAULT 0,
    folder TEXT,
    read_only INTEGER NOT NULL DEFAULT 1,
    enabled INTEGER NOT NULL DEFAULT 1,
    since_ms INTEGER NOT NULL,
    last_run_ms INTEGER,
    last_session TEXT,
    last_error TEXT
);
"#;

/// Longest interval between runs (a week); longer ones are days of the week.
const MAX_EVERY_HOURS: u32 = 168;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ScheduledTask {
    /// Empty = a new task.
    pub id: String,
    pub name: String,
    pub prompt: String,
    /// Days of the week, 1 = Monday … 7 = Sunday.
    pub days: Vec<u8>,
    /// `HH:MM`, local time.
    pub time: String,
    /// Above 0: every so many hours instead of `days` and `time`.
    pub every_hours: u32,
    /// Project folder of the runs.
    pub folder: Option<String>,
    /// The agent only looks (default). Otherwise changes wait for the user's consent.
    pub read_only: bool,
    pub enabled: bool,
    #[serde(default)]
    #[ts(type = "number | null")]
    pub last_run_ms: Option<i64>,
    /// The chat of the last run.
    #[serde(default)]
    pub last_session: Option<String>,
    #[serde(default)]
    pub last_error: Option<String>,
    #[serde(default)]
    #[ts(type = "number | null")]
    pub next_run_ms: Option<i64>,
    /// A run is going on now.
    #[serde(default)]
    pub running: bool,
    /// Saved connection profile the runs use (`config::ConnectionProfile::id`); `None` = the active
    /// connection (also when the profile was deleted since).
    #[serde(default)]
    pub profile: Option<String>,
}

/// The profile a run uses and its model: the task's profile when it still exists (its own model,
/// else the settings' one), otherwise the active connection.
pub fn run_profile(settings: &crate::config::AppSettings, task: &ScheduledTask) -> (Option<String>, String) {
    let found = task.profile.as_deref().and_then(|id| settings.profiles.iter().find(|p| p.id == id));
    match found {
        Some(p) if !p.model.trim().is_empty() => (Some(p.id.clone()), p.model.trim().to_string()),
        Some(p) => (Some(p.id.clone()), settings.model.clone()),
        None => (None, settings.model.clone()),
    }
}

impl ScheduledTask {
    fn check(&self) -> Result<(), String> {
        if self.name.trim().is_empty() {
            return Err(tr!("schedule.no-name"));
        }
        if self.prompt.trim().is_empty() {
            return Err(tr!("schedule.no-prompt"));
        }
        if self.every_hours > MAX_EVERY_HOURS {
            return Err(tr!("schedule.bad-interval", max = MAX_EVERY_HOURS));
        }
        if self.every_hours == 0 && parse_time(&self.time).is_none() {
            return Err(tr!("schedule.bad-time"));
        }
        if self.every_hours == 0 && !self.days.iter().any(|d| (1..=7).contains(d)) {
            return Err(tr!("schedule.no-days"));
        }
        Ok(())
    }

    /// The first run after `from`.
    pub fn next_after(&self, from: DateTime<Local>) -> Option<DateTime<Local>> {
        if self.every_hours > 0 {
            return from.checked_add_signed(Duration::hours(self.every_hours.into()));
        }
        let time = parse_time(&self.time)?;
        // Eight days: today's hour may have passed and only this weekday may be chosen.
        (0..=7).find_map(|n| {
            let day = from.date_naive() + Duration::days(n);
            if !self.days.contains(&(day.weekday().number_from_monday() as u8)) {
                return None;
            }
            let at = day.and_time(time);
            // An hour skipped by the clock change: one hour later.
            let at = Local
                .from_local_datetime(&at)
                .earliest()
                .or_else(|| Local.from_local_datetime(&(at + Duration::hours(1))).earliest())?;
            (at > from).then_some(at)
        })
    }
}

fn parse_time(time: &str) -> Option<NaiveTime> {
    NaiveTime::parse_from_str(time.trim(), "%H:%M").ok()
}

fn local(ms: i64) -> Option<DateTime<Local>> {
    Local.timestamp_millis_opt(ms).single()
}

const COLUMNS: &str = "id, name, prompt, days, time, every_hours, folder, read_only, enabled, last_run_ms, \
                       last_session, last_error, since_ms, profile";

fn from_row(r: &Row) -> rusqlite::Result<ScheduledTask> {
    let days: String = r.get(3)?;
    let (last_run_ms, since_ms): (Option<i64>, i64) = (r.get(9)?, r.get(12)?);
    let mut task = ScheduledTask {
        id: r.get(0)?,
        name: r.get(1)?,
        prompt: r.get(2)?,
        days: days.split(',').filter_map(|d| d.parse().ok()).collect(),
        time: r.get(4)?,
        every_hours: r.get(5)?,
        folder: r.get(6)?,
        read_only: r.get(7)?,
        enabled: r.get(8)?,
        last_run_ms,
        last_session: r.get(10)?,
        last_error: r.get(11)?,
        next_run_ms: None,
        running: false,
        profile: r.get(13)?,
    };
    if task.enabled {
        let from = local(last_run_ms.unwrap_or(0).max(since_ms));
        task.next_run_ms = from.and_then(|f| task.next_after(f)).map(|t| t.timestamp_millis());
    }
    Ok(task)
}

impl Db {
    pub fn scheduled_tasks(&self) -> Result<Vec<ScheduledTask>, RusqliteError> {
        let conn = self.conn();
        let sql = format!("SELECT {COLUMNS} FROM scheduled_tasks ORDER BY name COLLATE NOCASE, id");
        let mut stmt = conn.prepare(&sql).map_err(|e| RusqliteError(e.to_string()))?;
        let rows = stmt.query_map([], from_row).map_err(|e| RusqliteError(e.to_string()))?;
        rows.collect::<rusqlite::Result<_>>().map_err(|e| RusqliteError(e.to_string()))
    }

    pub fn scheduled_task(&self, id: &str) -> Option<ScheduledTask> {
        let sql = format!("SELECT {COLUMNS} FROM scheduled_tasks WHERE id = ?1");
        self.conn().query_row(&sql, [id], from_row).optional().ok().flatten()
    }

    /// Creates or changes a task; returns its id. The clock starts now: nothing is made up for the
    /// time before the change.
    pub fn save_scheduled_task(&self, task: &ScheduledTask) -> Result<String, String> {
        task.check()?;
        let id = if task.id.is_empty() { uuid::Uuid::new_v4().to_string() } else { task.id.clone() };
        let mut days: Vec<u8> = task.days.iter().copied().filter(|d| (1..=7).contains(d)).collect();
        days.sort_unstable();
        days.dedup();
        let days = days.iter().map(u8::to_string).collect::<Vec<_>>().join(",");
        self.conn()
            .execute(
                "INSERT INTO scheduled_tasks
                   (id, name, prompt, days, time, every_hours, folder, read_only, enabled, since_ms, profile)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
                 ON CONFLICT(id) DO UPDATE SET name = ?2, prompt = ?3, days = ?4, time = ?5, every_hours = ?6,
                   folder = ?7, read_only = ?8, enabled = ?9, since_ms = ?10, profile = ?11",
                params![
                    id,
                    task.name.trim(),
                    task.prompt.trim(),
                    days,
                    task.time.trim(),
                    task.every_hours,
                    task.folder.as_deref().filter(|f| !f.trim().is_empty()),
                    task.read_only,
                    task.enabled,
                    now_ms(),
                    task.profile.as_deref().map(str::trim).filter(|p| !p.is_empty())
                ],
            )
            .map_err(|e| e.to_string())?;
        Ok(id)
    }

    pub fn delete_scheduled_task(&self, id: &str) -> Result<(), RusqliteError> {
        let done = self.conn().execute("DELETE FROM scheduled_tasks WHERE id = ?1", [id]);
        done.map(|_| ()).map_err(|e| RusqliteError(e.to_string()))
    }

    /// Enabled tasks whose time has come.
    pub fn due_tasks(&self, now_ms: i64) -> Vec<ScheduledTask> {
        let mut all = self.scheduled_tasks().unwrap_or_default();
        all.retain(|t| t.next_run_ms.is_some_and(|at| at <= now_ms));
        all
    }

    /// A run started at `at` in `session` (`None` = it could not even start).
    pub fn task_started(&self, id: &str, at: i64, session: Option<&str>) -> Result<(), RusqliteError> {
        self.conn()
            .execute(
                "UPDATE scheduled_tasks SET last_run_ms = ?2, last_session = COALESCE(?3, last_session),
                   last_error = NULL WHERE id = ?1",
                params![id, at, session],
            )
            .map(|_| ())
            .map_err(|e| RusqliteError(e.to_string()))
    }

    pub fn task_failed(&self, id: &str, error: &str) -> Result<(), RusqliteError> {
        self.conn()
            .execute("UPDATE scheduled_tasks SET last_error = ?2 WHERE id = ?1", params![id, error])
            .map(|_| ())
            .map_err(|e| RusqliteError(e.to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn task() -> ScheduledTask {
        ScheduledTask {
            id: String::new(),
            name: "Poranny przegląd".into(),
            prompt: "Co nowego w repozytorium?".into(),
            days: vec![1, 2, 3, 4, 5],
            time: "08:30".into(),
            every_hours: 0,
            folder: Some("D:/sklep".into()),
            read_only: true,
            enabled: true,
            last_run_ms: None,
            last_session: None,
            last_error: None,
            profile: None,
            next_run_ms: None,
            running: false,
        }
    }

    fn at(day: u32, h: u32, m: u32) -> DateTime<Local> {
        // December 2026: the 17th is a Thursday.
        Local.with_ymd_and_hms(2026, 12, day, h, m, 0).unwrap()
    }

    #[test]
    fn the_next_run_is_the_next_chosen_day_at_the_hour() {
        let t = task();
        assert_eq!(t.next_after(at(17, 7, 0)), Some(at(17, 8, 30)));
        assert_eq!(t.next_after(at(17, 8, 30)), Some(at(18, 8, 30)), "not the same minute again");
        assert_eq!(t.next_after(at(18, 9, 0)), Some(at(21, 8, 30)), "the weekend is skipped");
        let weekly = ScheduledTask { days: vec![4], ..task() };
        assert_eq!(weekly.next_after(at(17, 9, 0)), Some(at(24, 8, 30)), "a week later");
        let hourly = ScheduledTask { every_hours: 6, ..task() };
        assert_eq!(hourly.next_after(at(17, 9, 10)), Some(at(17, 15, 10)));
        assert_eq!(ScheduledTask { days: vec![], ..task() }.next_after(at(17, 9, 0)), None);
    }

    #[test]
    fn a_bad_task_is_refused_with_the_reason() {
        let db = Db::in_memory().unwrap();
        for (bad, reason) in [
            (ScheduledTask { name: " ".into(), ..task() }, tr!("schedule.no-name")),
            (ScheduledTask { prompt: "".into(), ..task() }, tr!("schedule.no-prompt")),
            (ScheduledTask { time: "25:00".into(), ..task() }, tr!("schedule.bad-time")),
            (ScheduledTask { days: vec![9], ..task() }, tr!("schedule.no-days")),
            (ScheduledTask { every_hours: 999, ..task() }, tr!("schedule.bad-interval", max = 168)),
        ] {
            assert_eq!(db.save_scheduled_task(&bad), Err(reason));
        }
        assert!(db.scheduled_tasks().unwrap().is_empty());
    }

    #[test]
    fn missed_runs_are_made_up_once_and_a_disabled_task_never_runs() {
        let db = Db::in_memory().unwrap();
        let id = db.save_scheduled_task(&ScheduledTask { days: vec![5, 1, 1], ..task() }).unwrap();
        let saved = db.scheduled_task(&id).unwrap();
        assert_eq!((saved.days.as_slice(), saved.read_only), (&[1, 5][..], true));
        assert!(saved.next_run_ms.unwrap() > now_ms());
        assert!(db.due_tasks(now_ms()).is_empty(), "a new task waits for its hour");

        // The app was off for three weeks: one run, then the normal times again.
        let later = now_ms() + Duration::weeks(3).num_milliseconds();
        assert_eq!(db.due_tasks(later).len(), 1);
        db.task_started(&id, later, Some("s1")).unwrap();
        assert!(db.due_tasks(later).is_empty());
        db.task_failed(&id, "serwer nie odpowiada").unwrap();
        let saved = db.scheduled_task(&id).unwrap();
        assert_eq!(saved.last_session.as_deref(), Some("s1"));
        assert_eq!(saved.last_error.as_deref(), Some("serwer nie odpowiada"));

        let id = db.save_scheduled_task(&ScheduledTask { enabled: false, ..saved }).unwrap();
        assert_eq!(db.scheduled_task(&id).unwrap().next_run_ms, None);
        assert!(db.due_tasks(later * 2).is_empty());
        db.delete_scheduled_task(&id).unwrap();
        assert!(db.scheduled_task(&id).is_none());
    }

    #[test]
    fn a_task_keeps_its_connection_profile_and_runs_with_that_profiles_model() {
        let db = Db::in_memory().unwrap();
        let id = db.save_scheduled_task(&ScheduledTask { profile: Some("lap".into()), ..task() }).unwrap();
        assert_eq!(db.scheduled_task(&id).unwrap().profile.as_deref(), Some("lap"));
        let id = db.save_scheduled_task(&ScheduledTask { profile: Some("  ".into()), ..task() }).unwrap();
        assert_eq!(db.scheduled_task(&id).unwrap().profile, None, "blank = the active connection");

        let mut s = crate::config::AppSettings { model: "qwen".into(), ..Default::default() };
        s.profiles = vec![
            crate::config::ConnectionProfile { id: "lap".into(), model: "gemma".into(), ..Default::default() },
            crate::config::ConnectionProfile { id: "pusty".into(), ..Default::default() },
        ];
        let on =
            |profile: Option<&str>| run_profile(&s, &ScheduledTask { profile: profile.map(String::from), ..task() });
        assert_eq!(on(Some("lap")), (Some("lap".to_string()), "gemma".to_string()));
        assert_eq!(on(Some("pusty")), (Some("pusty".to_string()), "qwen".to_string()), "no model of its own");
        assert_eq!(on(None), (None, "qwen".to_string()));
        assert_eq!(on(Some("usuniety")), (None, "qwen".to_string()), "a deleted profile: the active connection");
    }

    #[test]
    fn tasks_cross_the_bridge_in_camel_case() {
        let json = serde_json::to_value(task()).unwrap();
        assert_eq!(json["everyHours"], 0);
        assert_eq!(json["readOnly"], true);
        let back: ScheduledTask = serde_json::from_value(serde_json::json!({
            "id": "", "name": "x", "prompt": "y", "days": [1], "time": "08:00", "everyHours": 0,
            "folder": null, "readOnly": true, "enabled": true
        }))
        .unwrap();
        assert_eq!(back.folder, None);
        assert_eq!(back.profile, None, "a task saved before profiles");
    }
}
