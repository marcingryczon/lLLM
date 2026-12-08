//! Usage statistics (view "Statystyki"): conversations, messages, replies, tokens and speed per
//! model, replies per day. Built from the stored messages (`Db::usage_rows`); nothing extra is
//! recorded. `summarize` is pure so the numbers are tested without a database.

use chrono::{Duration, NaiveDate};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// One stored user/assistant message in the chosen period.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct UsageRow {
    pub session_id: String,
    pub role: String,
    /// Local day the message was written.
    pub day: NaiveDate,
    pub model: Option<String>,
    /// An assistant turn that only called tools (a step of the agent, not an answer).
    pub tool_step: bool,
    pub prompt_tokens: Option<i64>,
    pub completion_tokens: Option<i64>,
    pub first_token_ms: Option<i64>,
    pub gen_ms: Option<i64>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ModelUsage {
    /// Empty = replies stored before the model was recorded.
    pub model: String,
    pub replies: u32,
    #[ts(type = "number")]
    pub prompt_tokens: u64,
    #[ts(type = "number")]
    pub completion_tokens: u64,
    /// Generated tokens per second (calls that report both tokens and time).
    pub tokens_per_s: Option<f64>,
    /// Average time to the first token.
    pub first_token_ms: Option<f64>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct DayUsage {
    /// `YYYY-MM-DD` (local time).
    pub day: String,
    pub replies: u32,
    /// Prompt + generated tokens of that day's model calls.
    #[ts(type = "number")]
    pub tokens: u64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct UsageStats {
    /// Conversations with a message in the period.
    pub sessions: u32,
    /// User and assistant messages (agent tool steps not counted).
    pub messages: u32,
    /// Answers of the model (agent tool steps not counted).
    pub replies: u32,
    #[ts(type = "number")]
    pub prompt_tokens: u64,
    #[ts(type = "number")]
    pub completion_tokens: u64,
    pub tokens_per_s: Option<f64>,
    pub first_token_ms: Option<f64>,
    /// Most replies first.
    pub models: Vec<ModelUsage>,
    /// Every day of the period, oldest first (days without replies are 0).
    pub days: Vec<DayUsage>,
}

#[derive(Default)]
struct Acc {
    replies: u32,
    prompt: u64,
    completion: u64,
    speed_tokens: u64,
    speed_ms: u64,
    first_sum: u64,
    first_n: u64,
}

impl Acc {
    fn add(&mut self, r: &UsageRow) {
        if !r.tool_step {
            self.replies += 1;
        }
        let completion = r.completion_tokens.unwrap_or(0).max(0) as u64;
        self.prompt += r.prompt_tokens.unwrap_or(0).max(0) as u64;
        self.completion += completion;
        if let (Some(_), Some(ms)) = (r.completion_tokens, r.gen_ms.filter(|ms| *ms > 0)) {
            self.speed_tokens += completion;
            self.speed_ms += ms as u64;
        }
        if let Some(ms) = r.first_token_ms.filter(|ms| *ms >= 0) {
            self.first_sum += ms as u64;
            self.first_n += 1;
        }
    }
    fn tokens_per_s(&self) -> Option<f64> {
        (self.speed_ms > 0).then(|| self.speed_tokens as f64 * 1000.0 / self.speed_ms as f64)
    }
    fn first_token_ms(&self) -> Option<f64> {
        (self.first_n > 0).then(|| self.first_sum as f64 / self.first_n as f64)
    }
}

/// First day of a period of `days` days ending `today` (`None`/0 = everything).
pub fn first_day(days: Option<u32>, today: NaiveDate) -> Option<NaiveDate> {
    days.filter(|d| *d > 0).map(|d| today - Duration::days(d as i64 - 1))
}

/// Milliseconds of the local midnight starting `day` (the `since` of `Db::usage_rows`).
pub fn local_midnight_ms(day: NaiveDate) -> i64 {
    use chrono::TimeZone;
    let midnight = day.and_hms_opt(0, 0, 0).unwrap_or_default();
    chrono::Local
        .from_local_datetime(&midnight)
        .earliest()
        .map(|t| t.timestamp_millis())
        .unwrap_or_else(|| midnight.and_utc().timestamp_millis())
}

/// Sums `rows` up. `from`..=`today` are the days of the chart; `from = None` = from the first row
/// (or just today when there are none).
pub fn summarize(rows: &[UsageRow], from: Option<NaiveDate>, today: NaiveDate) -> UsageStats {
    let mut sessions = std::collections::HashSet::new();
    let mut messages = 0;
    let mut all = Acc::default();
    let mut per_model: Vec<(String, Acc)> = Vec::new();
    let mut per_day: std::collections::HashMap<NaiveDate, (u32, u64)> = std::collections::HashMap::new();
    for r in rows {
        sessions.insert(r.session_id.as_str());
        if r.role == "user" {
            messages += 1;
            continue;
        }
        if r.role != "assistant" {
            continue;
        }
        if !r.tool_step {
            messages += 1;
        }
        all.add(r);
        let name = r.model.clone().unwrap_or_default();
        match per_model.iter_mut().find(|(m, _)| *m == name) {
            Some((_, acc)) => acc.add(r),
            None => {
                let mut acc = Acc::default();
                acc.add(r);
                per_model.push((name, acc));
            }
        }
        let day = per_day.entry(r.day).or_default();
        if !r.tool_step {
            day.0 += 1;
        }
        day.1 += (r.prompt_tokens.unwrap_or(0).max(0) + r.completion_tokens.unwrap_or(0).max(0)) as u64;
    }
    let mut models: Vec<ModelUsage> = per_model
        .into_iter()
        .map(|(model, a)| ModelUsage {
            model,
            replies: a.replies,
            prompt_tokens: a.prompt,
            completion_tokens: a.completion,
            tokens_per_s: a.tokens_per_s(),
            first_token_ms: a.first_token_ms(),
        })
        .collect();
    models.sort_by(|a, b| b.replies.cmp(&a.replies).then(b.completion_tokens.cmp(&a.completion_tokens)));

    let start = from.or_else(|| rows.iter().map(|r| r.day).min()).unwrap_or(today).min(today);
    let mut days = Vec::new();
    let mut d = start;
    while d <= today {
        let (replies, tokens) = per_day.get(&d).copied().unwrap_or_default();
        days.push(DayUsage { day: d.format("%Y-%m-%d").to_string(), replies, tokens });
        d += Duration::days(1);
    }
    UsageStats {
        sessions: sessions.len() as u32,
        messages,
        replies: all.replies,
        prompt_tokens: all.prompt,
        completion_tokens: all.completion,
        tokens_per_s: all.tokens_per_s(),
        first_token_ms: all.first_token_ms(),
        models,
        days,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(s: &str) -> NaiveDate {
        NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
    }

    fn reply(session: &str, d: &str, model: &str, prompt: i64, completion: i64, first: i64, gen: i64) -> UsageRow {
        UsageRow {
            session_id: session.into(),
            role: "assistant".into(),
            day: day(d),
            model: Some(model.into()),
            prompt_tokens: Some(prompt),
            completion_tokens: Some(completion),
            first_token_ms: Some(first),
            gen_ms: Some(gen),
            ..Default::default()
        }
    }

    fn user(session: &str, d: &str) -> UsageRow {
        UsageRow { session_id: session.into(), role: "user".into(), day: day(d), ..Default::default() }
    }

    #[test]
    fn a_period_of_n_days_ends_today_and_starts_at_local_midnight() {
        assert_eq!(first_day(Some(7), day("2026-12-06")), Some(day("2026-11-30")));
        assert_eq!(first_day(Some(1), day("2026-12-06")), Some(day("2026-12-06")));
        assert_eq!(first_day(None, day("2026-12-06")), None);
        assert_eq!(first_day(Some(0), day("2026-12-06")), None, "0 = everything");
        let ms = local_midnight_ms(day("2026-12-06"));
        let back = chrono::DateTime::from_timestamp_millis(ms).unwrap().with_timezone(&chrono::Local);
        assert_eq!((back.date_naive(), back.format("%H:%M").to_string()), (day("2026-12-06"), "00:00".to_string()));
    }

    #[test]
    fn totals_count_answers_and_all_tokens_but_not_agent_steps_as_replies() {
        let mut step = reply("a", "2026-12-05", "qwen", 1000, 50, 200, 1000);
        step.tool_step = true;
        let rows = vec![
            user("a", "2026-12-05"),
            step,
            reply("a", "2026-12-05", "qwen", 1100, 150, 400, 3000),
            user("b", "2026-12-06"),
            reply("b", "2026-12-06", "gemma", 500, 100, 600, 1000),
        ];
        let s = summarize(&rows, Some(day("2026-12-04")), day("2026-12-06"));
        assert_eq!((s.sessions, s.messages, s.replies), (2, 4, 2));
        assert_eq!((s.prompt_tokens, s.completion_tokens), (2600, 300), "the agent step's tokens count too");
        // 300 tokens in 5 s of generation
        assert_eq!(s.tokens_per_s, Some(60.0));
        assert_eq!(s.first_token_ms, Some(400.0));
    }

    #[test]
    fn models_are_listed_by_replies_with_their_own_speed() {
        let rows = vec![
            reply("a", "2026-12-06", "gemma", 100, 100, 500, 2000),
            reply("a", "2026-12-06", "qwen", 100, 30, 100, 1000),
            reply("b", "2026-12-06", "qwen", 100, 30, 300, 1000),
        ];
        let s = summarize(&rows, None, day("2026-12-06"));
        assert_eq!(s.models.iter().map(|m| m.model.as_str()).collect::<Vec<_>>(), ["qwen", "gemma"]);
        let q = &s.models[0];
        assert_eq!((q.replies, q.prompt_tokens, q.completion_tokens), (2, 200, 60));
        assert_eq!((q.tokens_per_s, q.first_token_ms), (Some(30.0), Some(200.0)));
        assert_eq!(s.models[1].tokens_per_s, Some(50.0));
    }

    #[test]
    fn every_day_of_the_period_is_there_and_replies_without_numbers_still_count() {
        let mut old = reply("a", "2026-12-02", "", 0, 0, 0, 0);
        (old.prompt_tokens, old.completion_tokens, old.first_token_ms, old.gen_ms, old.model) =
            (None, None, None, None, None);
        let rows = vec![old, reply("a", "2026-12-04", "qwen", 10, 5, 100, 100)];
        let s = summarize(&rows, Some(day("2026-12-01")), day("2026-12-05"));
        let days: Vec<_> = s.days.iter().map(|d| (d.day.as_str(), d.replies, d.tokens)).collect();
        assert_eq!(
            days,
            [
                ("2026-12-01", 0, 0),
                ("2026-12-02", 1, 0),
                ("2026-12-03", 0, 0),
                ("2026-12-04", 1, 15),
                ("2026-12-05", 0, 0)
            ]
        );
        assert_eq!(s.models.last().unwrap().model, "", "stored before the model was recorded");
        assert_eq!(s.models.last().unwrap().tokens_per_s, None);

        let all = summarize(&rows, None, day("2026-12-05"));
        assert_eq!(all.days.first().unwrap().day, "2026-12-02", "\"all\" starts at the first reply");
        let empty = summarize(&[], None, day("2026-12-05"));
        assert_eq!((empty.replies, empty.days.len(), empty.tokens_per_s), (0, 1, None));
    }
}
