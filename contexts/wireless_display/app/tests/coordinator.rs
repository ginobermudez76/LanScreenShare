//! Integration-style lifecycle tests for `VirtualDisplayCoordinator`.

#![allow(clippy::unwrap_used)]

mod support;

use std::sync::atomic::Ordering;

use support::{TeardownEffects, harness, harness_with_options, has_event, has_transition};
use wireless_display_app::coordinator::{CoordinatorEvent, VirtualDisplayCoordinatorOptions};
use wireless_display_domain::mode::VirtualDisplayMode;
use wireless_display_domain::models::{VirtualDisplayErrorCode, VirtualDisplayState};
use wireless_display_domain::topology::DisplayTopologySnapshot;

#[test]
fn start_creates_monitor_and_streams() {
    let mut h = harness();
    let outcome = h
        .coordinator
        .start_extended_display(VirtualDisplayMode::default());

    assert_eq!(
        (
            outcome.result.success,
            h.coordinator.state(),
            h.coordinator.current_session().is_some(),
            has_transition(
                &outcome.events,
                VirtualDisplayState::Inactive,
                VirtualDisplayState::DriverCheck
            ),
            has_event(&outcome.events, |e| matches!(
                e,
                CoordinatorEvent::HeartbeatStarted { .. }
            )),
        ),
        (true, VirtualDisplayState::Streaming, true, true, true)
    );
    assert_eq!(
        (
            h.repository.saves.load(Ordering::SeqCst),
            h.watchdog.started.load(Ordering::SeqCst),
            h.topology.applied.lock().unwrap().len(),
        ),
        (1, 1, 1)
    );
    assert_eq!(
        (
            h.coordinator.heartbeat(),
            h.backend.heartbeats.load(Ordering::SeqCst)
        ),
        (true, 1)
    );
}

#[test]
fn start_rejects_invalid_mode_and_duplicate_sessions() {
    let mut h = harness();
    let bad = h.coordinator.start_extended_display(VirtualDisplayMode {
        width: 10,
        height: 10,
        refresh_rate_hz: 10,
    });
    assert_eq!(
        (
            bad.result.success,
            bad.result.error_code,
            h.coordinator.state()
        ),
        (
            false,
            VirtualDisplayErrorCode::InvalidMode,
            VirtualDisplayState::Inactive
        )
    );

    h.coordinator
        .start_extended_display(VirtualDisplayMode::default());
    let duplicate = h
        .coordinator
        .start_extended_display(VirtualDisplayMode::default());
    assert_eq!(
        (duplicate.result.success, duplicate.result.error_code),
        (false, VirtualDisplayErrorCode::DisplayBusy)
    );
}

#[test]
fn start_without_driver_transitions_to_error() {
    let mut h = harness();
    h.backend.installed.store(false, Ordering::SeqCst);
    let outcome = h
        .coordinator
        .start_extended_display(VirtualDisplayMode::default());
    assert_eq!(
        (
            outcome.result.success,
            outcome.result.error_code,
            h.coordinator.state()
        ),
        (
            false,
            VirtualDisplayErrorCode::DriverNotInstalled,
            VirtualDisplayState::Error
        )
    );
}

#[test]
fn start_aborts_when_create_fails() {
    let mut h = harness();
    h.backend.create_ok.store(false, Ordering::SeqCst);
    let outcome = h
        .coordinator
        .start_extended_display(VirtualDisplayMode::default());

    assert_eq!(
        (outcome.result.success, outcome.result.error_code),
        (false, VirtualDisplayErrorCode::CreateFailed)
    );
    assert_eq!(
        h.teardown_effects(),
        TeardownEffects {
            state: VirtualDisplayState::Inactive,
            has_session: false,
            destroyed: Vec::new(),
            restored_count: 1,
            deletes: 1,
            watchdog_stopped: 0,
        }
    );
}

#[test]
fn start_aborts_when_topology_or_snapshot_fails() {
    let mut h = harness();
    h.topology.apply_ok.store(false, Ordering::SeqCst);
    let outcome = h
        .coordinator
        .start_extended_display(VirtualDisplayMode::default());

    assert_eq!(
        (outcome.result.success, outcome.result.error_code),
        (false, VirtualDisplayErrorCode::TopologyFailed)
    );
    assert_eq!(
        h.teardown_effects(),
        TeardownEffects {
            state: VirtualDisplayState::Inactive,
            has_session: false,
            destroyed: vec!["mon-1".to_owned()],
            restored_count: 1,
            deletes: 1,
            watchdog_stopped: 1,
        }
    );

    let mut save_fail = harness();
    save_fail.repository.fail_save.store(true, Ordering::SeqCst);
    let outcome = save_fail
        .coordinator
        .start_extended_display(VirtualDisplayMode::default());
    assert_eq!(
        (
            outcome.result.success,
            outcome.result.error_code,
            save_fail.coordinator.state()
        ),
        (
            false,
            VirtualDisplayErrorCode::TopologyFailed,
            VirtualDisplayState::Inactive
        )
    );
}

#[test]
fn notify_stream_connected_without_session_fails() {
    let mut h = harness();
    let outcome = h.coordinator.notify_stream_connected();
    assert_eq!(
        (outcome.result.success, outcome.result.error_code),
        (false, VirtualDisplayErrorCode::NoSession)
    );
}

#[test]
fn network_disconnect_and_reconnect_manage_the_timer() {
    let mut h = harness();
    h.coordinator
        .start_extended_display(VirtualDisplayMode::default());

    let events = h.coordinator.handle_network_disconnected();
    assert_eq!(
        (
            h.coordinator.state(),
            has_transition(
                &events,
                VirtualDisplayState::Streaming,
                VirtualDisplayState::Reconnecting
            ),
            has_event(&events, |event| matches!(
                event,
                CoordinatorEvent::ReconnectTimerStarted { timeout_ms: 15_000 }
            )),
        ),
        (VirtualDisplayState::Reconnecting, true, true)
    );

    let events = h.coordinator.handle_network_reconnected();
    assert_eq!(
        (
            h.coordinator.state(),
            has_event(&events, |event| matches!(
                event,
                CoordinatorEvent::ReconnectTimerCancelled
            )),
        ),
        (VirtualDisplayState::Streaming, true)
    );
}

#[test]
fn stop_and_reconnect_timeout_tear_down_and_restore_idempotently() {
    let expected_teardown = TeardownEffects {
        state: VirtualDisplayState::Inactive,
        has_session: false,
        destroyed: vec!["mon-1".to_owned()],
        restored_count: 1,
        deletes: 1,
        watchdog_stopped: 1,
    };

    let mut timed_out = harness();
    timed_out
        .coordinator
        .start_extended_display(VirtualDisplayMode::default());
    timed_out.coordinator.handle_network_disconnected();
    let timeout_events = timed_out.coordinator.handle_reconnect_timeout();
    assert_eq!(
        (
            has_transition(
                &timeout_events,
                VirtualDisplayState::Reconnecting,
                VirtualDisplayState::Destroying
            ),
            timed_out.teardown_effects(),
            timed_out.coordinator.handle_reconnect_timeout().is_empty(),
        ),
        (true, expected_teardown, true)
    );

    let mut stopped = harness();
    stopped
        .coordinator
        .start_extended_display(VirtualDisplayMode::default());
    let stop_events = stopped.coordinator.stop_extended_display();
    assert_eq!(
        (
            has_transition(
                &stop_events,
                VirtualDisplayState::Streaming,
                VirtualDisplayState::Destroying
            ),
            stopped.teardown_effects().destroyed,
            stopped.coordinator.stop_extended_display().is_empty(),
        ),
        (true, vec!["mon-1".to_owned()], true)
    );
}

#[test]
fn suspend_and_resume_round_trip() {
    let mut h = harness();
    h.coordinator
        .start_extended_display(VirtualDisplayMode::default());

    h.coordinator.handle_system_suspend();
    let after_suspend = h.coordinator.state();

    h.coordinator.handle_system_resume();
    let after_resume = h.coordinator.state();

    // A failing resume tears down instead of hanging.
    h.coordinator.handle_system_suspend();
    h.topology.apply_ok.store(false, Ordering::SeqCst);
    h.coordinator.handle_system_resume();
    assert_eq!(
        (after_suspend, after_resume, h.coordinator.state()),
        (
            VirtualDisplayState::Suspended,
            VirtualDisplayState::Streaming,
            VirtualDisplayState::Inactive,
        )
    );
}

#[test]
fn change_mode_updates_instance_and_session() {
    let mut h = harness();
    h.coordinator
        .start_extended_display(VirtualDisplayMode::default());

    let new_mode = VirtualDisplayMode {
        width: 2560,
        height: 1440,
        refresh_rate_hz: 120,
    };
    let outcome = h.coordinator.change_display_mode(new_mode);

    assert_eq!(
        (
            outcome.result.success,
            h.coordinator.current_session().unwrap().active_mode,
            h.topology.applied.lock().unwrap().last().unwrap().1,
        ),
        (true, new_mode, new_mode)
    );
    assert_eq!(
        h.backend.updates.lock().unwrap().as_slice(),
        [("mon-1".to_owned(), new_mode)]
    );
}

#[test]
fn change_mode_reports_failures_and_missing_session() {
    let mut no_session = harness();
    assert_eq!(
        no_session
            .coordinator
            .change_display_mode(VirtualDisplayMode::default())
            .result
            .error_code,
        VirtualDisplayErrorCode::NoSession
    );

    let mut h = harness();
    h.coordinator
        .start_extended_display(VirtualDisplayMode::default());

    h.backend.update_ok.store(false, Ordering::SeqCst);
    let backend_err = h
        .coordinator
        .change_display_mode(VirtualDisplayMode::default())
        .result
        .error_code;

    h.backend.update_ok.store(true, Ordering::SeqCst);
    h.topology.apply_ok.store(false, Ordering::SeqCst);
    let topology_err = h
        .coordinator
        .change_display_mode(VirtualDisplayMode::default())
        .result
        .error_code;

    assert_eq!(
        (backend_err, topology_err),
        (
            VirtualDisplayErrorCode::ModeUpdateFailed,
            VirtualDisplayErrorCode::TopologyFailed,
        )
    );
}

#[test]
fn recover_orphaned_session_restores_and_deletes() {
    let mut h = harness();
    *h.repository.snapshot.lock().unwrap() = Some(DisplayTopologySnapshot {
        backend_id: Some("fake".to_owned()),
        virtual_monitor_id: Some("mon-orphan".to_owned()),
        ..DisplayTopologySnapshot::default()
    });

    h.coordinator.recover_orphaned_session_on_startup();

    assert_eq!(
        (
            h.backend.destroyed.lock().unwrap().clone(),
            h.topology.restored.lock().unwrap().len(),
            h.repository.snapshot.lock().unwrap().is_none(),
        ),
        (vec!["mon-orphan".to_owned()], 1, true)
    );
}

#[test]
fn auto_enter_streaming_state_can_be_disabled() {
    let mut h = harness_with_options(VirtualDisplayCoordinatorOptions {
        auto_enter_streaming_state: false,
        ..VirtualDisplayCoordinatorOptions::default()
    });
    h.coordinator
        .start_extended_display(VirtualDisplayMode::default());
    let initial_state = h.coordinator.state();
    let outcome = h.coordinator.notify_stream_connected();
    assert_eq!(
        (initial_state, outcome.result.success, h.coordinator.state()),
        (
            VirtualDisplayState::ConnectingStream,
            true,
            VirtualDisplayState::Streaming,
        )
    );
}
