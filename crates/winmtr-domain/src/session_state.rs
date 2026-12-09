// SPDX-License-Identifier: GPL-2.0-only
//! The main window's state machine (upstream `WinMTRDialog::Transit`).
//!
//! Upstream polls a mutex from a 100 ms timer to notice that the trace thread
//! has ended. Here that is an explicit [`Event::TraceEnded`], and every
//! transition returns the side effects the shell must perform.

/// Lifecycle of the main window.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum State {
    #[default]
    Idle,
    Tracing,
    /// Stop requested; waiting for in-flight probes to return.
    Stopping,
    /// Close requested; `trace_running` says whether we still wait for the trace.
    Exiting {
        trace_running: bool,
    },
}

/// Inputs to the state machine.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Event {
    /// The Start/Stop button (only meaningful after host validation succeeded).
    StartStop,
    /// The trace worker has finished.
    TraceEnded,
    /// Exit button or window close.
    Exit,
}

/// Side effects requested by a transition.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Effect {
    BeginTrace,
    StopTrace,
    CloseWindow,
}

/// What the main window's controls should show (pure function of state).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Controls {
    pub start_label: &'static str,
    pub start_enabled: bool,
    pub host_enabled: bool,
    pub options_enabled: bool,
    pub status: Status,
}

/// Status bar text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    /// The product line (upstream `IDS_STRING_SB_NAME`).
    Product,
    DoubleClickHint,
    WaitingForLastPackets,
}

impl Status {
    /// Fixed upstream texts; `Product` is supplied by the shell.
    pub fn text(self, product: &str) -> &str {
        match self {
            Self::Product => product,
            Self::DoubleClickHint => "Double click on host name for more information.",
            Self::WaitingForLastPackets => "Waiting for last packets in order to stop trace ...",
        }
    }
}

impl State {
    /// Applies an event. Events that make no sense in a state are ignored.
    #[must_use]
    pub fn on(self, event: Event) -> (State, Option<Effect>) {
        use Effect::{BeginTrace, CloseWindow, StopTrace};
        use State::{Exiting, Idle, Stopping, Tracing};
        match (self, event) {
            (Idle, Event::StartStop) => (Tracing, Some(BeginTrace)),
            (Tracing, Event::StartStop) => (Stopping, Some(StopTrace)),
            (Stopping, Event::TraceEnded) => (Idle, None),
            (Tracing, Event::Exit) => (Exiting { trace_running: true }, Some(StopTrace)),
            (Stopping, Event::Exit) => (Exiting { trace_running: true }, None),
            (Idle, Event::Exit) | (Exiting { trace_running: true }, Event::TraceEnded) => {
                (Exiting { trace_running: false }, Some(CloseWindow))
            }
            (state, _) => (state, None),
        }
    }

    /// Control states for this state.
    pub fn controls(self) -> Controls {
        let (start_label, start_enabled, editable, status) = match self {
            State::Idle => ("Start", true, true, Status::Product),
            State::Tracing => ("Stop", true, false, Status::DoubleClickHint),
            State::Stopping | State::Exiting { trace_running: true } => {
                ("Stop", false, false, Status::WaitingForLastPackets)
            }
            State::Exiting { trace_running: false } => ("Start", false, false, Status::Product),
        };
        Controls { start_label, start_enabled, host_enabled: editable, options_enabled: editable, status }
    }

    /// Upstream only opens "Host properties" while tracing.
    pub fn can_show_properties(self) -> bool {
        self == State::Tracing
    }

    /// Upstream redraws the table once a second while a trace runs.
    pub fn refreshes_table(self) -> bool {
        matches!(self, State::Tracing | State::Stopping | State::Exiting { trace_running: true })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Effect::*;
    use Event::*;
    use State::*;

    #[test]
    fn start_from_idle_begins_trace() {
        assert_eq!(Idle.on(StartStop), (Tracing, Some(BeginTrace)));
    }

    #[test]
    fn stop_while_tracing_waits_for_last_packets() {
        assert_eq!(Tracing.on(StartStop), (Stopping, Some(StopTrace)));
        assert_eq!(Stopping.on(TraceEnded), (Idle, None));
    }

    #[test]
    fn start_stop_is_ignored_while_stopping() {
        assert_eq!(Stopping.on(StartStop), (Stopping, None));
    }

    #[test]
    fn trace_ended_while_tracing_is_ignored_like_upstream() {
        assert_eq!(Tracing.on(TraceEnded), (Tracing, None));
        assert_eq!(Idle.on(TraceEnded), (Idle, None));
    }

    #[test]
    fn exit_when_idle_closes_immediately() {
        assert_eq!(Idle.on(Exit), (Exiting { trace_running: false }, Some(CloseWindow)));
    }

    #[test]
    fn exit_while_tracing_stops_then_closes_when_trace_ends() {
        let (s, e) = Tracing.on(Exit);
        assert_eq!((s, e), (Exiting { trace_running: true }, Some(StopTrace)));
        assert_eq!(s.on(TraceEnded), (Exiting { trace_running: false }, Some(CloseWindow)));
    }

    #[test]
    fn exit_while_stopping_closes_when_trace_ends() {
        let (s, e) = Stopping.on(Exit);
        assert_eq!((s, e), (Exiting { trace_running: true }, None));
        assert_eq!(s.on(TraceEnded).1, Some(CloseWindow));
    }

    #[test]
    fn exiting_ignores_further_input() {
        let s = Exiting { trace_running: true };
        assert_eq!(s.on(StartStop), (s, None));
        assert_eq!(s.on(Exit), (s, None));
    }

    #[test]
    fn idle_controls() {
        let c = Idle.controls();
        assert_eq!(c.start_label, "Start");
        assert!(c.start_enabled && c.host_enabled && c.options_enabled);
        assert_eq!(c.status, Status::Product);
    }

    #[test]
    fn tracing_controls() {
        let c = Tracing.controls();
        assert_eq!(c.start_label, "Stop");
        assert!(c.start_enabled && !c.host_enabled && !c.options_enabled);
        assert_eq!(c.status.text("P"), "Double click on host name for more information.");
    }

    #[test]
    fn stopping_controls() {
        let c = Stopping.controls();
        assert_eq!(c.start_label, "Stop");
        assert!(!c.start_enabled && !c.host_enabled && !c.options_enabled);
        assert_eq!(c.status, Status::WaitingForLastPackets);
    }

    #[test]
    fn exiting_disables_everything() {
        let c = Exiting { trace_running: true }.controls();
        assert!(!c.start_enabled && !c.host_enabled && !c.options_enabled);
        assert_eq!(c.status, Status::WaitingForLastPackets);
        assert_eq!(Exiting { trace_running: false }.controls().status, Status::Product);
    }

    #[test]
    fn properties_only_while_tracing() {
        assert!(Tracing.can_show_properties());
        assert!(!Idle.can_show_properties());
        assert!(!Stopping.can_show_properties());
    }
}
