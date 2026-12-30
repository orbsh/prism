//! THE PEER LEG SPEAKS THE VIEW VOCABULARY (the turn's exit from this repo).
//!
//! A program is a client like any other: it connects to `/ws`, gets a device, and puts an
//! application event on the plane by naming it with the marker (`ui:turn.submit`). The venue
//! adds nothing and invents no verb; delivery comes back on the same socket as the DATA shape —
//! `{ev: "<stripped name>", args: <payload>}` — because a program reads text, not operations
//! (gravity ADR-0009's two renderings).
//!
//! These tests replace `turn_e2e`: the turn itself lives in gravity, so what is left to prove
//! here is the TRANSPORT — one emit in, one emit out, with the device as the address and the
//! declaration gate in front of it.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::unwrap_in_result,
    clippy::panic_in_result_fn
)]

use aura_booth::{Body, BoothType, ReceiveDecl, RouteResolution};
use aura_engine::Engine;
use futures_util::{SinkExt, StreamExt};
use prism::{identity::Registry, Deployment, Gateway};
use serde_json::{json, Value};
use std::net::SocketAddr;
use std::sync::Arc;
use tokio::net::TcpListener;
use tokio_tungstenite::tungstenite::Message as Ws;

type WsClient =
    tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

/// A stub application: it answers `ui:turn.submit` with two `ui:turn.delta` events and one
/// `ui:turn.done`, addressed to the device that asked — the shape gravity's turn emits, without
/// a model or a store behind it.
async fn boot(app: &str) -> (SocketAddr, Arc<Gateway>) {
    let dir = tempfile::tempdir().unwrap();
    let registry = Registry::open(&dir.keep()).unwrap();
    let engine = Engine::start(&Default::default())
        .await
        .expect("engine boot");
    // The auth verbs ask the booth (a call), so the account case below signs up on this leg.
    Gateway::with_auth(&engine, &registry).await.unwrap();
    Gateway::with_echoes(&engine).await.unwrap();
    if app == "gated" {
        // A SCRIPT booth, because the near half of this test is the DECLARATION: `auth #t` rides
        // the very `on` that names the event, and the venue's gate reads the route that
        // declaration produced. (A Rust body can declare it with `.gated()` on its `on*`.)
        engine
            .register(BoothType::script(
                "turn_gate",
                "steel",
                r#"(define (turn_gate args) "gated")
(on "ui:turn.submit" (hash "auth" #t) turn_gate)"#,
            ))
            .await
            .unwrap();
    }
    if app == "stub" {
        let booth = BoothType {
            name: "turn_stub".into(),
            body: Body::Rust(Arc::new(|ctx, args| {
                Box::pin(async move {
                    let device = args
                        .get("device")
                        .and_then(Value::as_str)
                        .map(str::to_string);
                    for word in ["hel", "lo"] {
                        let mut envelope =
                            json!({ "name": "ui:turn.delta", "data": {"delta": word} });
                        if let Some(device) = &device {
                            envelope["device"] = json!(device);
                        }
                        ctx.emit("ui:turn.delta", envelope).await?;
                    }
                    let mut done = json!({ "name": "ui:turn.done", "data": {"reply": "hello"} });
                    if let Some(device) = &device {
                        done["device"] = json!(device);
                    }
                    ctx.emit("ui:turn.done", done).await?;
                    Ok(Value::Null)
                })
            })),
            idle_ttl: None,
            max_exec: None,
            hooks: std::collections::BTreeMap::new(),
            // The fixture's OWN event, not `ui:turn.submit`: that name is declared by the platform's
            // real turn booth, and a declaration gates the event for everyone routed to it — an
            // anonymous peer cannot put someone else's gated event on the plane (that is the next
            // test's subject). This one is about the transport.
            receives: vec![ReceiveDecl {
                event: "ui:peer.submit".into(),
                entry: None,
                resolution: RouteResolution::Singleton,
                wildcard: false,
                auth: false,
                delivery: aura_booth::Delivery::Durable,
                priority: 0,
            }],
            concurrency: aura_booth::Concurrency::Queued,
            emits: vec!["ui:turn.delta".into(), "ui:turn.done".into()],
            dispatches: Vec::new(),
        };
        engine.register(booth).await.unwrap();
    }
    let gw = Gateway::with_deployment(
        engine,
        registry,
        prism::nodes::Posture::Open,
        Deployment::default(),
    );
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let served = Arc::clone(&gw);
    tokio::spawn(async move { served.serve(listener).await.unwrap() });
    (addr, gw)
}

async fn open_peer(addr: SocketAddr) -> WsClient {
    let (ws, _) = tokio_tungstenite::connect_async(format!("ws://{addr}/ws?protocol=json"))
        .await
        .expect("/ws upgrades");
    ws
}

async fn recv_json(ws: &mut WsClient) -> Value {
    loop {
        match ws.next().await.expect("stream").expect("ws msg") {
            Ws::Text(t) => return serde_json::from_str(&t).expect("json frame"),
            Ws::Binary(b) => return serde_json::from_slice(&b).expect("json frame"),
            Ws::Close(_) => panic!("server closed"),
            _ => continue,
        }
    }
}

async fn send_json(ws: &mut WsClient, v: Value) {
    ws.send(Ws::Text(v.to_string().into())).await.expect("send");
}

/// A program's `ui:<name>` event reaches the booth that declared it, and the booth's answer
/// comes back as the same event name minus the marker — the CLI's whole contract in one test.
#[tokio::test]
async fn a_program_submits_a_view_event_and_reads_the_answer_back() {
    let (addr, _gw) = boot("stub").await;
    let mut ws = open_peer(addr).await;
    // The connect frame the peer leg always sends (identity for this socket).
    let first = recv_json(&mut ws).await;
    assert!(
        first.get("ev").is_some(),
        "peer leg frames carry `ev`: {first}"
    );

    send_json(
        &mut ws,
        json!({"ev": "ui:peer.submit", "args": {"content": "hi", "channel_id": 1}}),
    )
    .await;

    let mut deltas = Vec::new();
    let mut done = None;
    for _ in 0..20 {
        let frame = tokio::time::timeout(std::time::Duration::from_secs(5), recv_json(&mut ws))
            .await
            .expect("the stub must answer");
        match frame.get("ev").and_then(Value::as_str) {
            Some("turn.delta") => deltas.push(
                frame["args"]["delta"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string(),
            ),
            Some("turn.done") => {
                done = Some(frame.clone());
                break;
            }
            _ => {}
        }
    }
    assert_eq!(
        deltas,
        vec!["hel".to_string(), "lo".to_string()],
        "chunks in order"
    );
    let done = done.expect("the answer ends with turn.done");
    assert_eq!(done["args"]["reply"], "hello", "{done}");
}

/// The declaration still gates: an anonymous program gets the standard error value and the socket
/// stays up — a model call is not spent by someone who never logged in.
#[tokio::test]
async fn an_anonymous_program_cannot_put_a_gated_event_on_the_plane() {
    let (addr, _gw) = boot("gated").await;
    let mut ws = open_peer(addr).await;
    let _ = recv_json(&mut ws).await;
    send_json(
        &mut ws,
        json!({"ev": "ui:turn.submit", "args": {"content": "hi"}}),
    )
    .await;
    let frame = tokio::time::timeout(std::time::Duration::from_secs(5), recv_json(&mut ws))
        .await
        .expect("a refusal is an answer, not a silence");
    assert_eq!(frame["ev"], "error", "{frame}");
    assert_eq!(
        frame["args"]["message"], "authentication required",
        "{frame}"
    );

    // The socket is still usable: a plain booth call answers as always.
    send_json(
        &mut ws,
        json!({"ev": "echo_steel", "args": {"hello": true}}),
    )
    .await;
    let frame = tokio::time::timeout(std::time::Duration::from_secs(5), recv_json(&mut ws))
        .await
        .expect("the echo answers");
    // A bare `ev` is a CALL to the booth it names, and this leg answers `<ev>.result` (login and
    // signup do the same). A view event a booth EMITS comes back under its own bare name — the
    // two faces differ because one is a call and the other is an announcement.
    assert_eq!(frame["ev"], "echo_steel.result", "{frame}");
}

/// `echo_self` sanity: the stub's own registration did not eat the echo booths' routes.
#[tokio::test]
async fn the_peer_leg_still_dispatches_a_booth_named_by_the_event() {
    let (addr, _gw) = boot("stub").await;
    let mut ws = open_peer(addr).await;
    let _ = recv_json(&mut ws).await;
    send_json(&mut ws, json!({"ev": "echo_steel", "args": {"a": 1}})).await;
    let frame = tokio::time::timeout(std::time::Duration::from_secs(5), recv_json(&mut ws))
        .await
        .expect("echo answers");
    // A bare `ev` is a CALL to the booth it names, and this leg answers `<ev>.result` (login and
    // signup do the same). A view event a booth EMITS comes back under its own bare name — the
    // two faces differ because one is a call and the other is an announcement.
    assert_eq!(frame["ev"], "echo_steel.result", "{frame}");
}

/// The SAME address predicate on the programmatic leg: a `user` reaches every live connection of
/// that account, so a CLI and a browser cannot disagree about who "that person" is. A program
/// that never logged in is bound to no account and hears nothing.
#[tokio::test]
async fn a_user_address_reaches_the_programs_of_that_account() {
    let (addr, gw) = boot("stub").await;
    let mut one = open_peer(addr).await;
    let _ = recv_json(&mut one).await;
    send_json(
        &mut one,
        json!({"ev": "signup", "args": {"login_name": "ada", "password": "correct horse"}}),
    )
    .await;
    let landed = recv_json(&mut one).await;
    assert_eq!(landed["ev"], "signup.result", "{landed}");
    let user = landed["args"]["user_id"]
        .as_str()
        .expect("the account the signup bound")
        .to_string();

    let mut two = open_peer(addr).await;
    let _ = recv_json(&mut two).await;
    send_json(
        &mut two,
        json!({"ev": "login", "args": {"login_name": "ada", "password": "correct horse"}}),
    )
    .await;
    let landed = recv_json(&mut two).await;
    assert_eq!(
        landed["args"]["user_id"].as_str(),
        Some(user.as_str()),
        "one account, two sockets: {landed}"
    );

    let mut stranger = open_peer(addr).await;
    let _ = recv_json(&mut stranger).await;

    aura_realm::Realm::emit(
        &gw.engine.realm,
        None,
        "ui:sync",
        json!({"name": "ui:sync", "user": user, "data": {"mark": "for-ada"}}),
    )
    .await
    .expect("emit ui:sync");

    for (who, ws) in [("first", &mut one), ("second", &mut two)] {
        let given = tokio::time::timeout(std::time::Duration::from_secs(5), recv_json(ws)).await;
        let frame = given.unwrap_or_else(|_| panic!("{who}: the fan-out reaches this program"));
        assert_eq!(
            frame["ev"], "sync",
            "{who}: the address is not on the peer leg's frame"
        );
        assert_eq!(frame["args"]["mark"], "for-ada", "{who}: {frame}");
    }

    // The stranger's next frame is its own call's answer: nothing was delivered to it.
    send_json(&mut stranger, json!({"ev": "echo_steel", "args": {"a": 1}})).await;
    let frame = tokio::time::timeout(std::time::Duration::from_secs(5), recv_json(&mut stranger))
        .await
        .expect("the echo answers");
    assert_eq!(frame["ev"], "echo_steel.result", "{frame}");
}

/// The account's devices are the VENUE's to list (a booth cannot enumerate devices): both rows
/// arrive, the one asking is marked, an anonymous socket is refused with an error VALUE and keeps
/// its socket — and `alias` renames the caller's own device, display only.
#[tokio::test]
async fn a_device_list_belongs_to_the_account() {
    let (addr, _gw) = boot("stub").await;
    let mut one = open_peer(addr).await;
    let _ = recv_json(&mut one).await;
    send_json(&mut one, json!({"ev": "devices"})).await;
    let refused = tokio::time::timeout(std::time::Duration::from_secs(5), recv_json(&mut one))
        .await
        .expect("a refusal is an answer, not a silence");
    assert_eq!(refused["ev"], "error", "{refused}");
    assert!(
        refused["args"]["message"]
            .as_str()
            .unwrap_or_default()
            .contains("authentication required"),
        "{refused}"
    );

    send_json(
        &mut one,
        json!({"ev": "signup", "args": {"login_name": "ada", "password": "correct horse"}}),
    )
    .await;
    let _ = recv_json(&mut one).await;

    let mut two = open_peer(addr).await;
    let _ = recv_json(&mut two).await;
    send_json(
        &mut two,
        json!({"ev": "login", "args": {"login_name": "ada", "password": "correct horse"}}),
    )
    .await;
    let _ = recv_json(&mut two).await;

    // The name is the person's own, and the answer says the name back.
    send_json(
        &mut two,
        json!({"ev": "alias", "args": {"alias": "  phone  "}}),
    )
    .await;
    let named = recv_json(&mut two).await;
    assert_eq!(named["ev"], "alias.result", "{named}");
    assert_eq!(
        named["args"]["alias"], "phone",
        "trimmed on the way in: {named}"
    );

    send_json(&mut two, json!({"ev": "devices"})).await;
    let listed = recv_json(&mut two).await;
    assert_eq!(listed["ev"], "devices.result", "{listed}");
    let rows = listed["args"]["devices"].as_array().expect("rows");
    assert_eq!(rows.len(), 2, "both devices of the account: {listed}");
    let mine = rows
        .iter()
        .find(|r| r["current"] == true)
        .expect("the asking connection is marked");
    assert_eq!(mine["alias"], "phone", "{mine}");
    let other = rows
        .iter()
        .find(|r| r["current"] == false)
        .expect("the other device is listed too");
    assert!(
        other["device"].as_str().is_some_and(|d| d.len() == 36),
        "{other}"
    );
    assert!(other["first_seen"].as_u64().is_some(), "{other}");

    // A name is display only: an empty one is refused as an error value, not stored as the name.
    send_json(&mut two, json!({"ev": "alias", "args": {"alias": "   "}})).await;
    let refused = recv_json(&mut two).await;
    assert_eq!(refused["ev"], "error", "{refused}");
    assert_eq!(refused["args"]["ev"], "alias", "{refused}");
}
