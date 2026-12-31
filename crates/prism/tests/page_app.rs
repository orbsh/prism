//! ADR-0061: the venue's pages are booths. The shipped page claims `/hello` and draws it when the
//! location fact names that path — through the real engine, with the venue's own facts (namespace
//! and variant table) arriving the way prism hands them over.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::unwrap_in_result,
    clippy::panic_in_result_fn
)]

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use aura_booth::{Body, BoothType, Concurrency, Delivery, ReceiveDecl, RouteResolution};
use aura_engine::Engine;
use serde_json::{json, Value};

/// What the renderer's leg would receive: the ops a page answers with, addressed to one screen.
fn sink(seen: Arc<Mutex<Vec<Value>>>) -> BoothType {
    BoothType {
        name: "sink_view".into(),
        body: Body::Rust(Arc::new(move |_ctx, args| {
            let seen = seen.clone();
            Box::pin(async move {
                seen.lock().unwrap().push(args);
                Ok(json!(null))
            })
        })),
        idle_ttl: None,
        max_exec: None,
        hooks: BTreeMap::new(),
        receives: vec![ReceiveDecl {
            event: "ui:view".into(),
            entry: None,
            resolution: RouteResolution::Field("device".into()),
            wildcard: false,
            auth: false,
            delivery: Delivery::Durable,
            priority: 0,
        }],
        concurrency: Concurrency::Queued,
        emits: Vec::new(),
        dispatches: Vec::new(),
    }
}

fn config() -> aura_config::EngineConfig {
    aura_config::EngineConfig {
        venue: Some(prism::ui::facts()),
        ..Default::default()
    }
}

async fn settle(seen: &Arc<Mutex<Vec<Value>>>, want: usize) {
    for _ in 0..100 {
        if seen.lock().unwrap().len() >= want {
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    panic!("the page never answered: {:?}", seen.lock().unwrap());
}

#[cfg(feature = "python")]
#[tokio::test]
async fn the_shipped_page_draws_the_path_it_claims() {
    let engine = Engine::start(&config()).await.unwrap();
    prism::pages::install(&engine, &prism::ui::facts()).await.unwrap();
    let seen = Arc::new(Mutex::new(Vec::new()));
    engine.register(sink(seen.clone())).await.unwrap();

    aura_realm::Realm::emit(
        &engine.realm,
        None,
        "ui:location",
        json!({"device": "d1", "data": {"path": "/hello"}}),
    )
    .await
    .unwrap();
    settle(&seen, 1).await;

    let seen = seen.lock().unwrap();
    assert_eq!(seen[0]["device"], "d1", "the answer is addressed to the screen that asked");
    let ops = seen[0]["data"].as_array().expect("an action list");
    assert_eq!(ops[0]["action"], "create");
    let tree = &ops[0]["data"];
    assert_eq!(tree["type"], "frame");
    let heading = &tree["children"][0];
    assert_eq!(heading["type"], "text");
    assert_eq!(heading["slot"], json!({"value": {"default": "hello from a booth"}}));
    assert_eq!(
        heading["attrs"]["class"],
        json!(["heading-1"]),
        "the variant came from the venue's table: {heading}"
    );
}

/// A path the page booth did not claim answers nothing: no layout, no error drawn into the page.
#[cfg(feature = "python")]
#[tokio::test]
async fn a_path_no_page_claims_answers_nothing() {
    let engine = Engine::start(&config()).await.unwrap();
    prism::pages::install(&engine, &prism::ui::facts()).await.unwrap();
    let seen = Arc::new(Mutex::new(Vec::new()));
    engine.register(sink(seen.clone())).await.unwrap();

    aura_realm::Realm::emit(
        &engine.realm,
        None,
        "ui:location",
        json!({"device": "d1", "data": {"path": "/nowhere"}}),
    )
    .await
    .unwrap();
    tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    assert!(
        seen.lock().unwrap().is_empty(),
        "an unknown path draws nothing: {:?}",
        seen.lock().unwrap()
    );
}
/// The declaration itself: one claim, one door, no baked prefix or class.
#[cfg(feature = "python")]
#[test]
fn the_page_declares_its_claim_and_its_door() {
    let schema = effector_runtime::carrier::python::introspect(
        include_str!("../pages/hello.py"),
        Some(&json!({"ui": "ui:", "tokens": {"text": {"heading-1": "heading-1"}}})),
    )
    .unwrap();
    assert_eq!(schema["claims"], json!([{"path": "/hello", "auth": false}]));
    let door = &schema["receives"]["ui:location"];
    assert!(door.is_object(), "the door is declared beside the claim: {schema}");
    assert_eq!(door["key"], "device", "one instance per screen: {door}");
}

/// The claim index (ADR-0060): one owner per path, derived from declarations, and the venue's own
/// shell claims `/` beside them so one table answers what the venue serves.
#[test]
fn the_index_names_one_owner_per_path() {
    use prism::pages::{Claim, Claims};

    let mut index = Claims::new();
    assert_eq!(index.serves("/"), Some("shell"), "the venue's own page claims /");
    assert_eq!(index.serves("/hello"), None);
    index
        .add("pages", &[Claim { path: "/hello".into(), auth: false }])
        .unwrap();
    assert_eq!(index.serves("/hello"), Some("pages"));
    assert_eq!(index.serves("/nowhere"), None, "a miss is the venue's 404");

    let dup = index.add("other", &[Claim { path: "/hello".into(), auth: false }]);
    assert!(dup.is_err(), "a second owner is reported, never silently taken");
    // A boot replay re-declares the same booth's own path: not a collision.
    index
        .add("pages", &[Claim { path: "/hello".into(), auth: false }])
        .unwrap();
}

#[cfg(feature = "python")]
#[tokio::test]
async fn the_shipped_pages_claims_reach_the_index() {
    let engine = Engine::start(&config()).await.unwrap();
    let index = prism::pages::install(&engine, &prism::ui::facts())
        .await
        .unwrap();
    assert_eq!(index.serves("/hello"), Some(prism::pages::PAGE_BOOTH));
    assert_eq!(index.serves("/"), Some("shell"), "and the shell keeps /");
}
