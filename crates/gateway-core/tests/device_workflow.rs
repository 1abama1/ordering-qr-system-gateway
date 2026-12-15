//! Full supervisor with an injected serial fixture and a loopback mock backend.
//! The fixture cannot be selected by desktop IPC or production settings.
use async_trait::async_trait;
use chrono::Utc;
use gateway_core::{
    backend::{CredentialStore, DeviceCredentials},
    domain::*,
    persistence::LocalEventStore,
    ports::{SerialConnector, SerialTransport},
    runtime::UiAction,
    simulator::{self, SimControl, SimulatedSerialTransport},
    GatewayHandle, GatewaySupervisor,
};
use std::{sync::Arc, time::Duration};
use tokio::sync::{mpsc, watch};
use uuid::Uuid;
use wiremock::{
    matchers::{body_partial_json, header, method, path},
    Mock, MockServer, ResponseTemplate,
};
struct Vault {
    id: Uuid,
    origin: String,
}
impl CredentialStore for Vault {
    fn load(&self, _: &str) -> Result<Option<DeviceCredentials>> {
        Ok(Some(DeviceCredentials {
            device_id: self.id,
            origin: self.origin.clone(),
            secret: "mock-fixture-credential".into(),
        }))
    }
    fn save(&self, _: &DeviceCredentials) -> Result<()> {
        Err(Error::Credentials)
    }
}
struct Fixture {
    controls: watch::Sender<Option<mpsc::Sender<SimControl>>>,
}
struct Transport {
    serial: SimulatedSerialTransport,
    task: tokio::task::JoinHandle<Result<()>>,
}
impl Drop for Transport {
    fn drop(&mut self) {
        self.task.abort();
    }
}
#[async_trait]
impl SerialTransport for Transport {
    async fn read(&mut self, b: &mut [u8]) -> Result<usize> {
        self.serial.read(b).await
    }
    async fn write(&mut self, b: &[u8]) -> Result<()> {
        if let Ok(gateway_core::protocol::Frame::MoveTo {
            station,
            duration_ms,
            pwm,
            ..
        }) = gateway_core::protocol::parse(b)
        {
            assert_eq!((station, duration_ms, pwm), (3, 4350, 149));
        }
        self.serial.write(b).await
    }
}
#[async_trait]
impl SerialConnector for Fixture {
    async fn open(&self, _: &str, _: u32) -> Result<Box<dyn SerialTransport>> {
        let (serial, control, task) = simulator::connect();
        self.controls.send_replace(Some(control));
        Ok(Box::new(Transport { serial, task }))
    }
}
async fn wait(handle: &GatewayHandle, predicate: impl Fn(&GatewayStatus) -> bool) {
    let mut status = handle.status.clone();
    tokio::time::timeout(Duration::from_secs(12), async {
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
async fn authenticated_supervisor_routes_buttons_and_executes_duplicate_command_once() {
    workflow(false).await;
}

#[tokio::test]
#[ignore = "local loopback latency benchmark with a deliberately slow heartbeat"]
async fn button_latency() {
    workflow(true).await;
}

async fn workflow(benchmark: bool) {
    let server = MockServer::start().await;
    let device = Uuid::new_v4();
    let id = Uuid::new_v4();
    let browser = Uuid::new_v4();
    let command = RemoteCommand {
        contract: "hardware.v1".into(),
        command_id: id,
        device_id: device,
        action: "MOVE_TO".into(),
        target_station: 3,
        order_id: 42,
        issued_at: Utc::now() - chrono::Duration::seconds(1),
        expires_at: Utc::now() + chrono::Duration::seconds(60),
        lease_token: "fixture-fence".into(),
        attempt: 1,
        version: 1,
    };
    Mock::given(path("/api/device/auth/token")).and(body_partial_json(serde_json::json!({"deviceId":device,"deviceSecret":"mock-fixture-credential"}))).respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({"contract":"hardware.v1","accessToken":"fixture-access-token","expiresAt":Utc::now()+chrono::Duration::minutes(5),"scopes":["hardware.v1"]}))).mount(&server).await;
    Mock::given(path("/api/device/config")).and(header("Authorization","Bearer fixture-access-token")).respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({"contract":"hardware.v1","deviceId":device,"stationMapping":[2,1,3,4,5,6],"browserSessionId":browser,"browserSessionExpiresAt":Utc::now()+chrono::Duration::minutes(1)}))).mount(&server).await;
    let (beat_tx, mut beat_rx) = mpsc::unbounded_channel();
    Mock::given(path("/api/device/heartbeat"))
        .and(method("POST"))
        .respond_with(move |_: &wiremock::Request| {
            let _ = beat_tx.send(());
            ResponseTemplate::new(204).set_delay(Duration::from_millis(if benchmark {
                400
            } else {
                0
            }))
        })
        .mount(&server)
        .await;
    Mock::given(path("/api/device/telemetry"))
        .respond_with(ResponseTemplate::new(204))
        .mount(&server)
        .await;
    let (sample_tx, mut samples) = mpsc::unbounded_channel();
    Mock::given(path("/api/device/buttons/events"))
        .and(header("Authorization", "Bearer fixture-access-token"))
        .and(body_partial_json(
            serde_json::json!({"deviceId":device,"browserSessionId":browser,"simulation":false}),
        ))
        .respond_with(move |req: &wiremock::Request| {
            let e: HardwareEvent = serde_json::from_slice(&req.body).expect("event");
            let _ = sample_tx.send((e, std::time::Instant::now()));
            ResponseTemplate::new(204)
        })
        .expect(if benchmark { 80 } else { 2 })
        .mount(&server)
        .await;
    Mock::given(path("/api/device/commands/next"))
        .respond_with(ResponseTemplate::new(200).set_body_json(&command))
        .mount(&server)
        .await;
    Mock::given(path(format!("/api/device/commands/{id}/ack")))
        .and(body_partial_json(
            serde_json::json!({"version":1,"leaseToken":"fixture-fence"}),
        ))
        .respond_with(ResponseTemplate::new(204))
        .expect(if benchmark { 0 } else { 1 })
        .mount(&server)
        .await;
    Mock::given(path(format!("/api/device/commands/{id}/events")))
        .respond_with(ResponseTemplate::new(204))
        .mount(&server)
        .await;
    let temp = tempfile::tempdir().expect("temp");
    let db = temp.path().join("workflow.db");
    let settings = Settings {
        backend_url: server.uri(),
        allow_loopback_http: true,
        port: Some("FIXTURE".into()),
        auto_connect: true,
        ..Settings::default()
    };
    LocalEventStore::open(&db)
        .expect("store")
        .save_settings(&settings)
        .expect("settings");
    let config = ConveyorConfig {
        revision: 1,
        motor_pwm: 149,
        station_durations_ms: [2000, 2000, 4350, 5000, 8000, 8000],
        verified: [false, false, true, false, false, false],
    };

    if !benchmark {
        // Real actor path, no desktop simulation flag. Only the USB adapter is a fixture.
        let (controls, _) = watch::channel(None);
        let (h, task) = GatewaySupervisor::start_with_connector(
            db.clone(),
            Arc::new(Vault {
                id: device,
                origin: server.uri(),
            }),
            Arc::new(Fixture { controls }),
        )
        .unwrap();
        wait(&h, |s| s.stationary && s.backend_connected).await;
        let save = || UiAction::SaveConveyor {
            revision: 0,
            motor_pwm: 149,
            station_durations_ms: [2000, 2000, 4350, 5000, 8000, 8000],
        };
        let test = |duration_ms| UiAction::Calibrate {
            pulse: duration_ms == 100,
            station: 3,
            duration_ms,
            pwm: 149,
            confirmed: true,
        };
        assert!(h.execute(test(100)).await.is_err());
        for ms in [100, 4350] {
            h.execute(UiAction::ConfirmHome { confirmed: true })
                .await
                .unwrap();
            wait(&h, |s| s.safe).await;
            if ms == 100 {
                assert!(h.execute(test(4350)).await.is_err());
            }
            h.execute(test(ms)).await.unwrap();
            assert!(h.execute(save()).await.is_err());
            wait(&h, |s| {
                s.stationary
                    && s.last_tests[2]
                        .as_ref()
                        .is_some_and(|t| t.duration_ms == ms && t.elapsed_ms.is_some())
            })
            .await;
            let command_id = h.snapshot().last_motion.unwrap().command_id;
            h.execute(UiAction::ApproveTest {
                command_id,
                confirmed: true,
            })
            .await
            .unwrap();
        }
        h.execute(save()).await.unwrap();
        assert!(h.execute(save()).await.is_err());
        h.execute(UiAction::Shutdown {}).await.unwrap();
        task.await.unwrap().unwrap();
        let mut store = LocalEventStore::open(&db).unwrap();
        assert_eq!(store.conveyor().unwrap(), config);
        assert!(store
            .outbox(&format!("{}|{}", server.uri(), device))
            .unwrap()
            .is_empty());
    }
    let (control_tx, control_rx) = watch::channel(None);
    let (handle, task) = GatewaySupervisor::start_with_connector(
        db,
        Arc::new(Vault {
            id: device,
            origin: server.uri(),
        }),
        Arc::new(Fixture {
            controls: control_tx,
        }),
    )
    .expect("start");
    wait(&handle, |s| s.state == ConveyorState::AwaitingHome).await;
    handle
        .execute(UiAction::ConfirmHome { confirmed: true })
        .await
        .expect("home");
    wait(&handle, |s| s.home_confirmed).await;
    wait(&handle, |s| {
        s.backend_connected && s.safe && s.browser_session_id == Some(browser)
    })
    .await;
    assert_eq!(
        handle.snapshot().settings.station_mapping,
        [2, 1, 3, 4, 5, 6]
    );
    let control = control_rx.borrow().clone().expect("fixture");
    if benchmark {
        beat_rx.recv().await.expect("initial heartbeat");
        beat_rx.recv().await.expect("slow heartbeat");
        use HardwareButton::*;
        let mut starts = std::collections::VecDeque::new();
        let mut ms = vec![];
        let mut seq = 0;
        for button in [Up, Down, Left, Right, Yes, No]
            .into_iter()
            .cycle()
            .take(40)
        {
            starts.push_back(std::time::Instant::now());
            control
                .send(SimControl::Button { button })
                .await
                .expect("send");
            tokio::time::sleep(Duration::from_millis(48)).await;
            while let Ok((e, at)) = samples.try_recv() {
                assert_eq!(e.seq, seq + 1);
                seq = e.seq;
                if e.edge == ButtonEdge::Press {
                    ms.push((at - starts.pop_front().expect("press")).as_secs_f64() * 1000.);
                }
            }
        }
        tokio::time::sleep(Duration::from_millis(350)).await;
        while let Ok((event, _)) = samples.try_recv() {
            assert_eq!(event.seq, seq + 1);
            seq = event.seq;
            assert_eq!(event.edge, ButtonEdge::Release);
        }
        assert_eq!((seq, ms.len()), (80, 40));
        ms.sort_by(f64::total_cmp);
        println!("injection to HTTP receipt (ms) {ms:?}");
        handle.execute(UiAction::Shutdown {}).await.expect("stop");
        task.await.expect("join").expect("shutdown");
        server.verify().await;
        return;
    }
    control
        .send(SimControl::Button {
            button: HardwareButton::Yes,
        })
        .await
        .expect("button");
    wait(&handle, |s| s.statistics.button_events >= 2).await;
    handle
        .execute(UiAction::Pause { paused: false })
        .await
        .expect("resume");
    assert!(handle
        .execute(UiAction::SaveConveyor {
            revision: 1,
            motor_pwm: 150,
            station_durations_ms: [5000; 6]
        })
        .await
        .is_err());
    wait(&handle, |s| {
        s.history
            .iter()
            .any(|e| e.command_id == id && e.kind == "TIMED_DONE")
    })
    .await;
    let snapshot = handle.snapshot().last_motion.expect("motion");
    assert_eq!(
        (
            snapshot.target_station,
            snapshot.duration_ms,
            snapshot.motor_pwm,
            snapshot.revision
        ),
        (3, 4350, 149, 1)
    );
    assert!(!snapshot.test && !snapshot.simulation);
    tokio::time::timeout(Duration::from_secs(16), async {
        loop {
            let requests = server.received_requests().await.expect("requests");
            if requests.iter().any(|r| {
                r.url.path().ends_with("/events")
                    && serde_json::from_slice::<serde_json::Value>(&r.body)
                        .is_ok_and(|v| v["kind"] == "TIMED_DONE")
            }) {
                break;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    })
    .await
    .expect("durable result delivery");
    assert_eq!(
        handle
            .snapshot()
            .history
            .iter()
            .filter(|e| e.kind == "SENT" && e.command_id == id)
            .count(),
        1
    );
    assert!(handle
        .snapshot()
        .logs
        .iter()
        .any(|l| l.message.contains("Повтор команды")));
    handle
        .execute(UiAction::Shutdown {})
        .await
        .expect("shutdown");
    assert!(task.await.expect("join").is_ok());
    server.verify().await;
}
