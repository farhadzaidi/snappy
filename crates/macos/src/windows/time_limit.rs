//! A limit on a run of Accessibility round trips taken together. Each round trip is bounded
//! only by its own timeout, so a run of many of them to a slow app is stopped once it has
//! taken too long in all, as if the app hadn't answered.

use std::time::{Duration, Instant};

use crate::ax::AxError;

pub(super) struct TimeLimit(Option<Instant>);

impl TimeLimit {
    /// For a run that must finish whatever it takes, such as a complete list of windows.
    pub const NONE: Self = Self(None);

    pub fn starting_now(limit: Duration) -> Self {
        Self(Instant::now().checked_add(limit))
    }

    /// A timeout once the limit has passed, so callers stop as for an app that didn't answer.
    pub fn check(&self) -> Result<(), AxError> {
        match self.0 {
            Some(ends) if Instant::now() > ends => Err(AxError::CANNOT_COMPLETE),
            _ => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_run_past_its_limit_reads_as_a_timeout_and_one_without_a_limit_never_does() {
        let limit = TimeLimit::starting_now(Duration::ZERO);
        std::thread::sleep(Duration::from_millis(1));
        assert!(limit.check().is_err_and(AxError::is_timeout));
        assert_eq!(TimeLimit::starting_now(Duration::from_secs(60)).check(), Ok(()));
        assert_eq!(TimeLimit::NONE.check(), Ok(()));
    }
}
