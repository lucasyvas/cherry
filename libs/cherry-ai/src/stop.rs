// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Stop conditions for the agent loop, expressed against a neutral
//! [`StepState`] rather than any SDK type.

use std::sync::Arc;

/// A snapshot of the agent loop, passed to stop conditions.
#[derive(Debug, Clone, Default)]
pub struct StepState {
    /// How many model steps have completed.
    pub step_count: usize,
    /// The tool names requested in the most recent step.
    pub last_tool_calls: Vec<String>,
}

impl StepState {
    /// Build a state for a completed step.
    pub(crate) fn new(step_count: usize, last_tool_calls: Vec<String>) -> Self {
        Self {
            step_count,
            last_tool_calls,
        }
    }
}

/// A predicate that stops the agent loop when it returns `true`.
#[derive(Clone)]
pub struct StopWhen(pub(crate) Arc<dyn Fn(&StepState) -> bool + Send + Sync>);

impl StopWhen {
    /// Build a custom stop condition.
    pub fn new(f: impl Fn(&StepState) -> bool + Send + Sync + 'static) -> Self {
        Self(Arc::new(f))
    }
}

/// Stop once at least `step` steps have completed.
pub fn step_count_is(step: usize) -> StopWhen {
    StopWhen::new(move |state| state.step_count >= step)
}

/// Stop once the most recent step called the named tool.
pub fn has_tool_call(name: impl Into<String>) -> StopWhen {
    let name = name.into();
    StopWhen::new(move |state| state.last_tool_calls.iter().any(|called| called == &name))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state(step_count: usize, last_tool_calls: &[&str]) -> StepState {
        StepState {
            step_count,
            last_tool_calls: last_tool_calls.iter().map(|name| (*name).into()).collect(),
        }
    }

    #[test]
    fn step_count_stops_at_the_threshold() {
        let condition = step_count_is(2);

        assert!(!(condition.0)(&state(1, &[])));
        assert!((condition.0)(&state(2, &[])));
    }

    #[test]
    fn has_tool_call_matches_the_last_step() {
        let condition = has_tool_call("query_db");

        assert!((condition.0)(&state(1, &["get_db_schema", "query_db"])));
        assert!(!(condition.0)(&state(1, &["get_db_schema"])));
    }
}
