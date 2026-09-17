use std::collections::HashMap;
use std::io;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use adh_windows_bindings::ControlOverlay;

pub const CONTROL_INDICATOR_IDLE_TIMEOUT: Duration = Duration::from_secs(5 * 60);

trait IndicatorSurface: Send + Sync {
    fn show(&self) -> io::Result<()>;
    fn hide(&self) -> io::Result<()>;
    fn stop_requested(&self) -> bool {
        false
    }
}

impl IndicatorSurface for ControlOverlay {
    fn stop_requested(&self) -> bool {
        self.stop_requested()
    }
    fn show(&self) -> io::Result<()> {
        self.show()
    }

    fn hide(&self) -> io::Result<()> {
        self.hide()
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum IndicatorTransition {
    None,
    Shown,
    Hidden,
}

#[derive(Debug, Eq, PartialEq)]
pub struct IndicatorSweep {
    pub expired_sessions: Vec<String>,
    pub transition: IndicatorTransition,
}

pub struct ControlIndicator {
    surface: Box<dyn IndicatorSurface>,
    sessions: Mutex<HashMap<String, Instant>>,
    idle_timeout: Duration,
}

impl ControlIndicator {
    pub fn stop_requested(&self) -> bool {
        self.surface.stop_requested()
    }
    pub fn new() -> io::Result<Self> {
        Ok(Self {
            surface: Box::new(ControlOverlay::new()?),
            sessions: Mutex::new(HashMap::new()),
            idle_timeout: CONTROL_INDICATOR_IDLE_TIMEOUT,
        })
    }

    pub fn activate(&self, session_id: &str) -> io::Result<IndicatorTransition> {
        self.activate_at(session_id, Instant::now())
    }

    pub fn touch(&self, session_id: &str) -> io::Result<()> {
        self.touch_at(session_id, Instant::now())
    }

    fn touch_at(&self, session_id: &str, now: Instant) -> io::Result<()> {
        let mut sessions = self.sessions.lock().map_err(lock_error)?;
        if let Some(last_activity) = sessions.get_mut(session_id) {
            *last_activity = now;
        }
        Ok(())
    }

    pub fn end(&self, session_id: &str) -> io::Result<IndicatorTransition> {
        let mut sessions = self.sessions.lock().map_err(lock_error)?;
        if sessions.remove(session_id).is_none() || !sessions.is_empty() {
            return Ok(IndicatorTransition::None);
        }
        self.surface.hide()?;
        Ok(IndicatorTransition::Hidden)
    }

    pub fn sweep_idle(
        &self,
        mut session_is_busy: impl FnMut(&str) -> bool,
    ) -> io::Result<IndicatorSweep> {
        self.sweep_at(Instant::now(), &mut session_is_busy)
    }

    fn activate_at(&self, session_id: &str, now: Instant) -> io::Result<IndicatorTransition> {
        let mut sessions = self.sessions.lock().map_err(lock_error)?;
        let became_visible = sessions.is_empty();
        if became_visible {
            self.surface.show()?;
        }
        sessions.insert(session_id.to_owned(), now);
        Ok(if became_visible {
            IndicatorTransition::Shown
        } else {
            IndicatorTransition::None
        })
    }

    fn sweep_at(
        &self,
        now: Instant,
        session_is_busy: &mut impl FnMut(&str) -> bool,
    ) -> io::Result<IndicatorSweep> {
        let mut sessions = self.sessions.lock().map_err(lock_error)?;
        let was_visible = !sessions.is_empty();
        let mut expired_sessions = Vec::new();
        sessions.retain(|session_id, last_activity| {
            let expired = now.saturating_duration_since(*last_activity) >= self.idle_timeout
                && !session_is_busy(session_id);
            if expired {
                expired_sessions.push(session_id.clone());
            }
            !expired
        });
        expired_sessions.sort();
        let transition = if was_visible && sessions.is_empty() {
            self.surface.hide()?;
            IndicatorTransition::Hidden
        } else {
            IndicatorTransition::None
        };
        Ok(IndicatorSweep {
            expired_sessions,
            transition,
        })
    }

    #[cfg(test)]
    fn with_surface(surface: Box<dyn IndicatorSurface>, idle_timeout: Duration) -> Self {
        Self {
            surface,
            sessions: Mutex::new(HashMap::new()),
            idle_timeout,
        }
    }
}

fn lock_error<T>(error: std::sync::PoisonError<T>) -> io::Error {
    io::Error::other(error.to_string())
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use super::{
        ControlIndicator, IndicatorSurface, IndicatorTransition, CONTROL_INDICATOR_IDLE_TIMEOUT,
    };

    #[derive(Clone, Default)]
    struct FakeSurface {
        calls: Arc<Mutex<Vec<&'static str>>>,
    }

    impl IndicatorSurface for FakeSurface {
        fn show(&self) -> std::io::Result<()> {
            self.calls.lock().unwrap().push("show");
            Ok(())
        }

        fn hide(&self) -> std::io::Result<()> {
            self.calls.lock().unwrap().push("hide");
            Ok(())
        }
    }

    #[test]
    fn one_surface_stays_visible_across_multiple_sessions() {
        let surface = FakeSurface::default();
        let calls = Arc::clone(&surface.calls);
        let indicator =
            ControlIndicator::with_surface(Box::new(surface), CONTROL_INDICATOR_IDLE_TIMEOUT);
        assert_eq!(indicator.activate("a").unwrap(), IndicatorTransition::Shown);
        assert_eq!(indicator.activate("b").unwrap(), IndicatorTransition::None);
        assert_eq!(indicator.end("a").unwrap(), IndicatorTransition::None);
        assert_eq!(indicator.end("b").unwrap(), IndicatorTransition::Hidden);
        assert_eq!(*calls.lock().unwrap(), ["show", "hide"]);
    }

    #[test]
    fn idle_sweep_waits_for_busy_work_and_does_not_destroy_session_state() {
        let surface = FakeSurface::default();
        let calls = Arc::clone(&surface.calls);
        let indicator =
            ControlIndicator::with_surface(Box::new(surface), CONTROL_INDICATOR_IDLE_TIMEOUT);
        let started = std::time::Instant::now();
        indicator.activate_at("session", started).unwrap();
        let expired = started + CONTROL_INDICATOR_IDLE_TIMEOUT;
        let busy = indicator.sweep_at(expired, &mut |_| true).unwrap();
        assert!(busy.expired_sessions.is_empty());
        let idle = indicator.sweep_at(expired, &mut |_| false).unwrap();
        assert_eq!(idle.expired_sessions, ["session"]);
        assert_eq!(idle.transition, IndicatorTransition::Hidden);
        assert_eq!(*calls.lock().unwrap(), ["show", "hide"]);
    }

    #[test]
    fn any_session_activity_extends_the_visible_episode() {
        let surface = FakeSurface::default();
        let calls = Arc::clone(&surface.calls);
        let indicator =
            ControlIndicator::with_surface(Box::new(surface), CONTROL_INDICATOR_IDLE_TIMEOUT);
        let started = std::time::Instant::now();
        indicator.activate_at("session", started).unwrap();
        let refreshed = started + CONTROL_INDICATOR_IDLE_TIMEOUT;
        indicator.touch_at("session", refreshed).unwrap();
        let before_new_deadline =
            refreshed + CONTROL_INDICATOR_IDLE_TIMEOUT - std::time::Duration::from_millis(1);
        let active = indicator
            .sweep_at(before_new_deadline, &mut |_| false)
            .unwrap();
        assert!(active.expired_sessions.is_empty());
        assert_eq!(*calls.lock().unwrap(), ["show"]);
    }
}
