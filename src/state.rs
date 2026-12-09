//! UI-independent request and transcript state, shared with the CPUI view.
use crate::{api::Event, service::Message};
use std::time::Instant;

#[derive(Clone, Default)]
pub struct Entry {
    pub role: String,
    pub content: String,
    pub reasoning: String,
    pub expanded: bool,
}
impl Entry {
    pub fn user(s: String) -> Self {
        Self {
            role: "user".into(),
            content: s,
            ..Self::default()
        }
    }
}
pub struct PageState {
    pub result: String,
    pub reasoning: String,
    pub entries: Vec<Entry>,
    pub loading: bool,
    pub error: Option<String>,
    pub cached: bool,
    pub request_id: u64,
    pub include_context: bool,
    pub model: String,
    pub started: Option<Instant>,
    pub tokens: Option<u64>,
    pub completed_seconds: Option<f64>,
}
impl PageState {
    pub fn new(model: String) -> Self {
        Self {
            result: String::new(),
            reasoning: String::new(),
            entries: vec![],
            loading: false,
            error: None,
            cached: false,
            request_id: 0,
            include_context: true,
            model,
            started: None,
            tokens: None,
            completed_seconds: None,
        }
    }
    pub fn begin(&mut self, conversation: bool) -> u64 {
        self.cancel();
        self.request_id = self.request_id.wrapping_add(1);
        self.loading = true;
        self.error = None;
        self.cached = false;
        self.result.clear();
        self.reasoning.clear();
        self.tokens = None;
        self.completed_seconds = None;
        self.started = Some(Instant::now());
        if conversation {
            self.entries.push(Entry {
                role: "assistant".into(),
                ..Entry::default()
            });
        }
        self.request_id
    }
    pub fn apply(&mut self, id: u64, event: &Event) -> bool {
        if id != self.request_id || !self.loading {
            return false;
        }
        match event {
            Event::Delta(s) => {
                self.result.push_str(s);
                if let Some(m) = self.entries.last_mut().filter(|m| m.role == "assistant") {
                    m.content.push_str(s);
                }
            }
            Event::Reasoning(s) => {
                self.reasoning.push_str(s);
                if let Some(m) = self.entries.last_mut().filter(|m| m.role == "assistant") {
                    m.reasoning.push_str(s);
                    m.expanded = true;
                }
            }
            Event::Usage(v) => self.tokens = v.get("completion_tokens").and_then(|v| v.as_u64()),
            Event::Cached => self.cached = true,
            Event::Done => self.finish(),
            Event::Error(s) => {
                self.error = Some(s.clone());
                self.finish();
            }
        }
        true
    }
    fn finish(&mut self) {
        self.loading = false;
        self.completed_seconds = self.started.map(|t| t.elapsed().as_secs_f64());
        if let Some(m) = self.entries.last_mut() {
            m.expanded = false;
        }
        self.remove_empty_pending();
    }
    fn remove_empty_pending(&mut self) {
        if self.entries.last().is_some_and(|m| {
            m.role == "assistant" && m.content.is_empty() && m.reasoning.is_empty()
        }) {
            self.entries.pop();
        }
    }
    pub fn cancel(&mut self) {
        if self.loading {
            self.finish();
        }
        self.request_id = self.request_id.wrapping_add(1);
    }
    pub fn clear(&mut self) {
        self.cancel();
        self.entries.clear();
        self.result.clear();
        self.reasoning.clear();
        self.error = None;
        self.cached = false;
        self.tokens = None;
        self.started = None;
        self.completed_seconds = None;
    }
    pub fn history(&self) -> Vec<Message> {
        self.entries
            .iter()
            .filter(|m| !m.content.is_empty())
            .map(|m| Message {
                role: m.role.clone(),
                content: m.content.clone(),
            })
            .collect()
    }
    /// Retain the chosen user message and return history preceding it for replay.
    pub fn replay_from(
        &mut self,
        index: usize,
        replacement: Option<String>,
    ) -> Option<(Vec<Message>, String)> {
        let (history, input) = self.replay_request(index, replacement.as_deref())?;
        self.cancel();
        self.entries.truncate(index + 1);
        self.entries[index].content = input.clone();
        Some((history, input))
    }

    /// Prepare a replay without discarding replies before upload confirmation.
    pub fn replay_request(
        &self,
        index: usize,
        replacement: Option<&str>,
    ) -> Option<(Vec<Message>, String)> {
        let entry = self.entries.get(index)?;
        if entry.role != "user" {
            return None;
        }
        let input = replacement.unwrap_or(&entry.content).trim();
        if input.is_empty() {
            return None;
        }
        let history = self.entries[..index]
            .iter()
            .filter(|m| !m.content.is_empty())
            .map(|m| Message {
                role: m.role.clone(),
                content: m.content.clone(),
            })
            .collect();
        Some((history, input.to_owned()))
    }
    pub fn last_user(&self) -> Option<usize> {
        self.entries.iter().rposition(|m| m.role == "user")
    }
    pub fn speed_label(&self) -> String {
        if self.cached {
            return "本地缓存".into();
        }
        let elapsed = self
            .completed_seconds
            .or_else(|| self.started.map(|s| s.elapsed().as_secs_f64()))
            .unwrap_or_default();
        if let Some(n) = self.tokens {
            format!(
                "{n} tokens · {:.1} tok/s · {elapsed:.1}s",
                n as f64 / elapsed.max(0.01)
            )
        } else if elapsed > 0.0 {
            let n = self.result.chars().count();
            format!(
                "{n} 字 · {:.1} 字/s · {elapsed:.1}s",
                n as f64 / elapsed.max(0.01)
            )
        } else {
            String::new()
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn p() -> PageState {
        PageState::new("model".into())
    }
    #[test]
    fn stale_events_cannot_overwrite_new_request() {
        let mut p = p();
        let old = p.begin(false);
        p.cancel();
        let current = p.begin(false);
        assert!(!p.apply(old, &Event::Delta("stale".into())));
        assert!(p.apply(current, &Event::Delta("new".into())));
        assert_eq!(p.result, "new");
    }
    #[test]
    fn cancel_retains_partial_reply_and_discards_empty_placeholder() {
        let mut p = p();
        p.entries.push(Entry::user("hi".into()));
        p.begin(true);
        p.cancel();
        assert_eq!(p.entries.len(), 1);
        let id = p.begin(true);
        p.apply(id, &Event::Delta("partial".into()));
        p.cancel();
        assert_eq!(p.entries[1].content, "partial");
    }
    #[test]
    fn finished_reply_survives_cancel_and_settings_changes() {
        let mut p = p();
        let id = p.begin(true);
        p.apply(id, &Event::Delta("done".into()));
        p.apply(id, &Event::Done);
        p.cancel();
        p.model = "other".into();
        assert_eq!(p.entries[0].content, "done");
        assert!(!p.apply(id, &Event::Delta("late".into())));
    }
    #[test]
    fn edit_truncates_only_following_context() {
        let mut p = p();
        p.entries = vec![
            Entry::user("first".into()),
            Entry {
                role: "assistant".into(),
                content: "answer".into(),
                ..Entry::default()
            },
            Entry::user("second".into()),
        ];
        let (h, s) = p.replay_from(0, Some("edited".into())).unwrap();
        assert!(h.is_empty());
        assert_eq!(s, "edited");
        assert_eq!(p.entries.len(), 1);
    }
    #[test]
    fn regenerate_uses_history_before_last_user() {
        let mut p = p();
        p.entries = vec![
            Entry::user("first".into()),
            Entry {
                role: "assistant".into(),
                content: "answer".into(),
                ..Entry::default()
            },
            Entry::user("second".into()),
        ];
        let (h, s) = p.replay_from(p.last_user().unwrap(), None).unwrap();
        assert_eq!(h.len(), 2);
        assert_eq!(s, "second");
        assert_eq!(p.entries.len(), 3);
    }
    #[test]
    fn clear_resets_results_and_invalidates_request() {
        let mut p = p();
        let id = p.begin(true);
        p.apply(id, &Event::Delta("answer".into()));
        p.clear();
        assert!(p.entries.is_empty());
        assert!(p.result.is_empty());
        assert!(!p.apply(id, &Event::Done));
    }
    #[test]
    fn reasoning_auto_collapses_and_usage_is_counted() {
        let mut p = p();
        let id = p.begin(true);
        p.apply(id, &Event::Reasoning("think".into()));
        assert!(p.entries[0].expanded);
        p.apply(id, &Event::Delta("answer".into()));
        p.apply(
            id,
            &Event::Usage(serde_json::json!({"completion_tokens":42})),
        );
        p.apply(id, &Event::Done);
        assert!(!p.entries[0].expanded);
        assert!(p.speed_label().contains("42 tokens"));
    }
    #[test]
    fn errors_do_not_remove_existing_transcript() {
        let mut p = p();
        p.entries.push(Entry::user("question".into()));
        let id = p.begin(true);
        p.apply(id, &Event::Error("bad".into()));
        assert_eq!(p.entries.len(), 1);
        assert_eq!(p.error.as_deref(), Some("bad"));
    }
}
