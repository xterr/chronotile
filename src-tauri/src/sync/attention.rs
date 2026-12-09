//! What running sessions wait on, in memory only: pending permission
//! requests and questions (forms), and provider retries. Fed by the event
//! streams, re-read from the API whenever a stream (re)connects, and dropped
//! for a service whose stream ends.

use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};

use serde::Serialize;

use crate::api::events::AskKind;

#[derive(Debug, Default)]
struct Flags {
    /// Request id -> kind and when it was asked (`None` when it was already
    /// pending at connect time, so its wait is unknown).
    asks: HashMap<String, (AskKind, Option<i64>)>,
    retry: Option<i64>,
}

impl Flags {
    fn is_empty(&self) -> bool {
        self.asks.is_empty() && self.retry.is_none()
    }
}

/// A session's flags, as the tray shows them.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionFlags {
    /// What the session waits on the user for; a permission wins over a question.
    pub waiting: Option<&'static str>,
    /// The provider call is being retried (attempt number).
    pub retry: Option<i64>,
}

/// A request the user resolved.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Resolved {
    pub kind: AskKind,
    pub asked_at: Option<i64>,
}

type Sessions = HashMap<String, Flags>;

#[derive(Default)]
pub struct Attention {
    /// Service key -> session id -> flags.
    services: Mutex<HashMap<String, Sessions>>,
}

impl Attention {
    fn with<T>(&self, change: impl FnOnce(&mut HashMap<String, Sessions>) -> T) -> T {
        change(&mut self.services.lock().unwrap_or_else(PoisonError::into_inner))
    }

    /// Records a request; returns whether the session started waiting.
    pub fn ask(&self, service: &str, session: &str, id: &str, kind: AskKind, at: i64) -> bool {
        self.with(|services| {
            let flags = services
                .entry(service.to_string())
                .or_default()
                .entry(session.to_string())
                .or_default();
            let was_waiting = !flags.asks.is_empty();
            flags.asks.insert(id.to_string(), (kind, Some(at)));
            !was_waiting
        })
    }

    /// Drops an answered request and returns what it was, when known.
    pub fn answer(&self, service: &str, session: &str, id: &str) -> Option<Resolved> {
        self.with(|services| {
            let sessions = services.get_mut(service)?;
            let flags = sessions.get_mut(session)?;
            let (kind, asked_at) = flags.asks.remove(id)?;
            if flags.is_empty() {
                sessions.remove(session);
            }
            Some(Resolved { kind, asked_at })
        })
    }

    /// Sets or clears a retry; returns whether anything changed.
    pub fn retry(&self, service: &str, session: &str, attempt: Option<i64>) -> bool {
        self.with(|services| {
            let sessions = services.entry(service.to_string()).or_default();
            let flags = sessions.entry(session.to_string()).or_default();
            let changed = flags.retry != attempt;
            flags.retry = attempt;
            if flags.is_empty() {
                sessions.remove(session);
            }
            changed
        })
    }

    /// The session's run ended: nothing of it is pending any more.
    pub fn settle(&self, service: &str, session: &str) -> bool {
        self.with(|services| {
            services
                .get_mut(service)
                .and_then(|sessions| sessions.remove(session))
                .is_some()
        })
    }

    /// Replaces a service's pending requests with what the API reported
    /// when asked at `since`; requests seen before keep their ask time, and
    /// requests that arrived from `since` on are kept. Retries are kept.
    pub fn reset(&self, service: &str, since: i64, pending: Vec<(String, String, AskKind)>) {
        self.with(|services| {
            let old = services.remove(service).unwrap_or_default();
            let mut fresh = Sessions::new();
            for (session, flags) in &old {
                let entry = fresh.entry(session.clone()).or_default();
                entry.retry = flags.retry;
                entry.asks.extend(
                    flags
                        .asks
                        .iter()
                        .filter(|(_, (_, at))| at.is_some_and(|at| at >= since))
                        .map(|(id, ask)| (id.clone(), *ask)),
                );
            }
            fresh.retain(|_, flags| !flags.is_empty());
            for (session, id, kind) in pending {
                let asked_at = old
                    .get(&session)
                    .and_then(|flags| flags.asks.get(&id))
                    .and_then(|(_, at)| *at);
                fresh
                    .entry(session)
                    .or_default()
                    .asks
                    .insert(id, (kind, asked_at));
            }
            services.insert(service.to_string(), fresh);
        });
    }

    /// Forgets a service (its stream ended); returns whether it had anything.
    pub fn clear(&self, service: &str) -> bool {
        self.with(|services| {
            services
                .remove(service)
                .is_some_and(|sessions| !sessions.is_empty())
        })
    }

    /// Sessions waiting on the user, across every service.
    pub fn waiting(&self) -> usize {
        self.with(|services| {
            services
                .values()
                .flat_map(HashMap::values)
                .filter(|flags| !flags.asks.is_empty())
                .count()
        })
    }

    /// Flagged sessions of a service.
    pub fn flags(&self, service: &str) -> HashMap<String, SessionFlags> {
        self.with(|services| {
            services
                .get(service)
                .map(|sessions| {
                    sessions
                        .iter()
                        .map(|(id, flags)| {
                            let waiting = flags
                                .asks
                                .values()
                                .map(|(kind, _)| *kind)
                                .min_by_key(|kind| *kind != AskKind::Permission)
                                .map(AskKind::as_str);
                            let view = SessionFlags {
                                waiting,
                                retry: flags.retry,
                            };
                            (id.clone(), view)
                        })
                        .collect()
                })
                .unwrap_or_default()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_session_waits_until_its_last_request_is_answered() {
        // Given a session with a permission request and a question
        let attention = Attention::default();
        assert!(attention.ask("a", "s1", "p1", AskKind::Permission, 10));
        assert!(!attention.ask("a", "s1", "f1", AskKind::Question, 20));
        assert_eq!(attention.waiting(), 1);
        assert_eq!(attention.flags("a")["s1"].waiting, Some("permission"));
        // When the permission is answered
        let resolved = attention.answer("a", "s1", "p1");
        // Then it reports its ask time, and the question still holds the session
        assert_eq!(
            resolved,
            Some(Resolved {
                kind: AskKind::Permission,
                asked_at: Some(10)
            })
        );
        assert_eq!(attention.flags("a")["s1"].waiting, Some("question"));
        attention.answer("a", "s1", "f1");
        assert_eq!(attention.waiting(), 0);
        assert!(attention.flags("a").is_empty());
    }

    #[test]
    fn an_unknown_answer_resolves_nothing() {
        let attention = Attention::default();
        assert_eq!(attention.answer("a", "s1", "p1"), None);
    }

    #[test]
    fn retries_flag_a_session_without_counting_as_waiting() {
        let attention = Attention::default();
        assert!(attention.retry("a", "s1", Some(2)));
        assert!(!attention.retry("a", "s1", Some(2)));
        assert_eq!(attention.waiting(), 0);
        assert_eq!(attention.flags("a")["s1"].retry, Some(2));
        assert!(attention.retry("a", "s1", None));
        assert!(attention.flags("a").is_empty());
    }

    #[test]
    fn a_reset_keeps_known_ask_times_and_drops_stale_requests() {
        // Given a known request, a stale one and a retry
        let attention = Attention::default();
        attention.ask("a", "s1", "p1", AskKind::Permission, 10);
        attention.ask("a", "s2", "p2", AskKind::Permission, 11);
        attention.retry("a", "s3", Some(1));
        // When the API, asked later, reports p1 and a new question as pending
        attention.reset(
            "a",
            100,
            vec![
                ("s1".into(), "p1".into(), AskKind::Permission),
                ("s4".into(), "f1".into(), AskKind::Question),
            ],
        );
        // Then p1 keeps its time, the new one has none, p2 is gone, the retry stays
        let p1 = attention.answer("a", "s1", "p1").expect("p1");
        assert_eq!(p1.asked_at, Some(10));
        let f1 = attention.answer("a", "s4", "f1").expect("f1");
        assert_eq!(f1.asked_at, None);
        assert!(attention.answer("a", "s2", "p2").is_none());
        assert_eq!(attention.flags("a")["s3"].retry, Some(1));
    }

    #[test]
    fn a_reset_keeps_requests_that_arrived_while_it_ran() {
        let attention = Attention::default();
        attention.ask("a", "s1", "p1", AskKind::Permission, 20);
        attention.reset("a", 10, Vec::new());
        assert_eq!(attention.waiting(), 1);
    }

    #[test]
    fn settling_and_clearing_forget_sessions_and_services() {
        let attention = Attention::default();
        attention.ask("a", "s1", "p1", AskKind::Permission, 1);
        attention.ask("b", "s2", "p2", AskKind::Permission, 1);
        assert_eq!(attention.waiting(), 2);
        assert!(attention.settle("a", "s1"));
        assert!(!attention.settle("a", "s1"));
        assert!(attention.clear("b"));
        assert_eq!(attention.waiting(), 0);
    }
}
