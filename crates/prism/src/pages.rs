//! The venue's own pages (ADR-0061): a page is a BOOTH's declaration, not a deployment setting.
//!
//! A page booth declares its paths with `@page`, and the SDK lowers that to the one location door
//! plus the claim its schema carries — the gateway routes and prefixes, and never learns a page
//! name. The source is embedded: a binary that was copied alone still serves its pages, and there
//! is no second path to keep in step with a mount.
//!
//! A venue with no python carrier ships no pages, which is a note at boot, not a failure — the
//! identity, turn and peer legs do not need one.

use aura_engine::Engine;

/// The booth's name. One page booth may declare many paths; the name is the type the venue
/// registers, not the page it draws.
pub const PAGE_BOOTH: &str = "page_hello";

/// The embedded page source: one booth may declare many paths.
#[cfg(feature = "python")]
pub const SOURCE: &str = include_str!("../pages/hello.py");

/// Register the shipped page booth.
///
/// The source is introspected HERE, before registering: a script booth registers without its
/// schema being read, so a page that cannot even load would otherwise be a quiet success and a
/// silent 404 at the first navigation. The venue that ships the page is the one that can check it,
/// and it has the facts the check needs.
#[cfg(feature = "python")]
pub async fn install(engine: &Engine, facts: &serde_json::Value) -> anyhow::Result<()> {
    effector_runtime::carrier::python::introspect(SOURCE, Some(facts))
        .map_err(|e| anyhow::anyhow!("the shipped page does not load: {e:#}"))?;
    match engine
        .register(aura_booth::BoothType::script(PAGE_BOOTH, "python", SOURCE))
        .await
    {
        Ok(()) => println!("prism: page booth live (`{PAGE_BOOTH}`: /hello)"),
        Err(e) => eprintln!("prism: the page booth did not register: {e} — /hello answers nothing"),
    }
    Ok(())
}

#[cfg(not(feature = "python"))]
pub async fn install(_engine: &Engine, _facts: &serde_json::Value) -> anyhow::Result<()> {
    println!("prism: no python carrier in this build — no pages");
    Ok(())
}