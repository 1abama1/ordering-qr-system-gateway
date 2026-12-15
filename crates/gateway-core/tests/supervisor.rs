use gateway_core::{
    backend::{CredentialStore, DeviceCredentials},
    domain::*,
    runtime::UiAction,
    simulator::{Scenario, SimControl},
    GatewayHandle, GatewaySupervisor,
};
use std::sync::Arc;
struct EmptyVault;
impl CredentialStore for EmptyVault {
    fn load(&self, _: &str) -> Result<Option<DeviceCredentials>> {
        Ok(None)
    }
    fn save(&self, _: &DeviceCredentials) -> Result<()> {
        Err(Error::Credentials)
    }
}
async fn wait(handle: &GatewayHandle, predicate: impl Fn(&GatewayStatus) -> bool) {
    let mut status = handle.status.clone();
    tokio::time::timeout(std::time::Duration::from_secs(6), async {
        loop {
            if predicate(&status.borrow()) {
                break;
            }
            status.changed().await.expect("running");
        }
    })
    .await
    .expect("state timeout");
}
#[tokio::test]
async fn simulator_buttons_motion_loss_reconnect_inspection_and_shutdown() {
    let temp = tempfile::tempdir().expect("temp");
    let (handle, task) =
        GatewaySupervisor::start(temp.path().join("runtime.db"), Arc::new(EmptyVault))
            .expect("start");
    handle
        .execute(UiAction::Simulation { enabled: true })
        .await
        .expect("sim");
    wait(&handle, |s| s.state == ConveyorState::AwaitingHome).await;
    handle
        .execute(UiAction::ConfirmHome { confirmed: true })
        .await
        .expect("home");
    wait(&handle, |s| s.home_confirmed).await;
    for button in [HardwareButton::Up, HardwareButton::Yes] {
        handle
            .execute(UiAction::Simulate {
                control: SimControl::Button { button },
            })
            .await
            .expect("button");
        wait(&handle, |s| {
            s.buttons
                .iter()
                .any(|e| e.button == button && e.edge == ButtonEdge::Release)
        })
        .await;
    }
    assert!(!handle.snapshot().backend_connected);
    assert!(handle.snapshot().buttons.iter().all(|e| e.simulation));
    let before = handle.snapshot().statistics.button_events;
    for button in [
        HardwareButton::Up,
        HardwareButton::Down,
        HardwareButton::Left,
        HardwareButton::Right,
        HardwareButton::Yes,
        HardwareButton::No,
    ] {
        handle
            .execute(UiAction::Simulate {
                control: SimControl::Button { button },
            })
            .await
            .expect("independent simultaneous buttons");
    }
    wait(&handle, |s| s.statistics.button_events == before + 12).await;
    assert!(handle
        .execute(UiAction::Pause { paused: false })
        .await
        .is_err());
    handle
        .execute(UiAction::ManualMove {
            station: 4,
            confirmed: true,
        })
        .await
        .expect("move");
    wait(&handle, |s| s.state == ConveyorState::Moving).await;
    handle
        .execute(UiAction::Simulate {
            control: SimControl::Button {
                button: HardwareButton::Left,
            },
        })
        .await
        .expect("button during motion");
    wait(&handle, |s| {
        s.statistics.button_events == before + 14 && s.state == ConveyorState::Moving
    })
    .await;
    wait(&handle, |s| s.state == ConveyorState::TimedDone).await;
    assert_eq!(handle.snapshot().position, None);
    assert_eq!(handle.snapshot().estimated_position, Some(4));
    assert!(!handle.snapshot().safe);
    assert!(handle
        .execute(UiAction::ManualMove {
            station: 1,
            confirmed: true
        })
        .await
        .is_err());
    tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    handle
        .execute(UiAction::ConfirmHome { confirmed: true })
        .await
        .expect("home");
    wait(&handle, |s| s.home_confirmed).await;

    handle
        .execute(UiAction::Simulate {
            control: SimControl::Scenario {
                kind: Scenario::LostAck,
            },
        })
        .await
        .expect("lost ack");
    handle
        .execute(UiAction::ManualMove {
            station: 2,
            confirmed: true,
        })
        .await
        .expect("move");
    wait(&handle, |s| {
        s.history.iter().any(|e| e.kind == "NEEDS_INSPECTION")
    })
    .await;
    assert!(!handle.snapshot().safe);
    handle
        .execute(UiAction::Disconnect {})
        .await
        .expect("disconnect");
    handle
        .execute(UiAction::Simulation { enabled: true })
        .await
        .expect("reconnect");
    wait(&handle, |s| {
        s.handshake_complete && s.state == ConveyorState::NeedsInspection
    })
    .await;
    handle
        .execute(UiAction::ConfirmHome { confirmed: true })
        .await
        .expect("home");
    wait(&handle, |s| s.home_confirmed).await;

    assert_eq!(handle.snapshot().state, ConveyorState::NeedsInspection);
    assert!(handle
        .execute(UiAction::ManualMove {
            station: 3,
            confirmed: true
        })
        .await
        .is_err());
    handle
        .execute(UiAction::Inspect { confirmed: true })
        .await
        .expect("inspect");
    wait(&handle, |s| s.state == ConveyorState::Ready).await;
    handle
        .execute(UiAction::Shutdown {})
        .await
        .expect("shutdown");
    assert!(task.await.expect("join").is_ok());
}
#[test]
fn ipc_rejects_arbitrary_serial_and_unknown_actions() {
    for text in [
        r#"{"type":"serial_write","data":"MOVE_TO"}"#,
        r#"{"type":"stop","extra":true}"#,
        r#"{"type":"manual_move","station":999,"confirmed":true}"#,
    ] {
        assert!(serde_json::from_str::<UiAction>(text).is_err());
    }
}

#[tokio::test]
async fn reset_during_calibration_latches_inspection_without_replay() {
    let temp = tempfile::tempdir().unwrap();
    let (handle, task) =
        GatewaySupervisor::start(temp.path().join("reset.db"), Arc::new(EmptyVault)).unwrap();
    handle
        .execute(UiAction::Simulation { enabled: true })
        .await
        .unwrap();
    wait(&handle, |s| s.state == ConveyorState::AwaitingHome).await;
    handle
        .execute(UiAction::ConfirmHome { confirmed: true })
        .await
        .unwrap();
    wait(&handle, |s| s.safe).await;
    let old = handle.snapshot().session_id;
    handle
        .execute(UiAction::Calibrate {
            pulse: false,
            station: 6,
            duration_ms: 8000,
            pwm: 160,
            confirmed: true,
        })
        .await
        .unwrap();
    wait(&handle, |s| s.state == ConveyorState::Calibrating).await;
    handle
        .execute(UiAction::Simulate {
            control: SimControl::Scenario {
                kind: Scenario::Reset,
            },
        })
        .await
        .unwrap();
    wait(&handle, |s| {
        s.handshake_complete && s.session_id != old && s.state == ConveyorState::NeedsInspection
    })
    .await;
    let s = handle.snapshot();
    assert!(s.active_command.is_none() && !s.safe && !s.home_confirmed);
    assert_eq!(s.history.iter().filter(|e| e.kind == "SENT").count(), 1);
    handle.execute(UiAction::Shutdown {}).await.unwrap();
    task.await.unwrap().unwrap();
}
