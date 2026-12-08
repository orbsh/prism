//! The venue's own pages (ADR-0061): a page is a BOOTH's declaration, not a deployment setting.
//!
//! A page booth declares its paths with `@page`, and the SDK lowers that to the one location door
//! plus the claim its schema carries — the gateway routes and prefixes, and never learns a page
//! name. The source is embedded: a binary that was copied alone still serves its pages, and there
//! is no second path to keep in step with a mount.
//!
//! A venue with no python carrier ships no pages, which is a note at boot, not a failure — the
//! identity, turn and peer legs do not need one.

use std::collections::BTreeMap;

use aura_engine::Engine;
use serde_json::Value;

/// The booth's name. One page booth may declare many paths; the name is the type the venue
/// registers, not the page it draws.
pub const PAGE_BOOTH: &str = "page_hello";

/// One claim: a path and whether it needs a bound user (ADR-0060).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Claim {
    pub path: String,
    pub auth: bool,
}

/// The claim index: DERIVED from declarations, answering "what serves this path" (ADR-0060).
///
/// It is a cold-path view, not a router: the hot path is the booth's own location door. What it
/// answers is the two questions routing never asks — whether anyone serves a path, and whether two
/// booths claim one. The venue's own shell claims `/` beside the booths' claims, so one table says
/// what the venue serves.
#[derive(Debug, Clone, Default)]
pub struct Claims {
    /// path → (the booth that owns it, whether it needs a bound user). `BTreeMap` so a listing is
    /// in path order.
    paths: BTreeMap<String, (String, bool)>,
}

impl Claims {
    pub fn new() -> Self {
        // The venue's own shell is a page like any other: it answers `/` on every connection.
        // Written directly rather than through `add`: there is nothing it could collide with.
        let mut paths = BTreeMap::new();
        paths.insert("/".to_string(), ("shell".to_string(), false));
        Self { paths }
    }

    /// Add one booth's claims. A path already owned by another booth is an ERROR that names both:
    /// one path has one owner, and a silent second owner is a page that answers sometimes.
    pub fn add(&mut self, booth: &str, claims: &[Claim]) -> Result<(), String> {
        for claim in claims {
            if let Some((owner, auth)) = self.paths.get(&claim.path) {
                if owner != booth {
                    return Err(format!(
                        "`{}` is claimed by both `{owner}` and `{booth}`",
                        claim.path
                    ));
                }
                if *auth != claim.auth {
                    return Err(format!(
                        "`{}` is declared by `{booth}` both with and without auth",
                        claim.path
                    ));
                }
                continue;
            }
            self.paths
                .insert(claim.path.clone(), (booth.to_string(), claim.auth));
        }
        Ok(())
    }

    /// Who serves a path, if anyone. A miss is the venue's 404.
    pub fn serves(&self, path: &str) -> Option<&str> {
        self.paths.get(path).map(|(booth, _)| booth.as_str())
    }

    /// Whether serving a path needs a bound user (the claim's `auth`, ADR-0060).
    pub fn requires_user(&self, path: &str) -> bool {
        self.paths.get(path).map(|(_, auth)| *auth).unwrap_or(false)
    }

    /// The paths in order — for a listing, never for the hot path.
    pub fn paths(&self) -> impl Iterator<Item = (&str, &str)> {
        self.paths
            .iter()
            .map(|(path, (booth, _))| (path.as_str(), booth.as_str()))
    }
}

/// Read the claims out of an introspected schema (ADR-0060: the SDK declares them).
pub fn claims_of(schema: &Value) -> Vec<Claim> {
    schema
        .get("claims")
        .and_then(Value::as_array)
        .map(|entries| {
            entries
                .iter()
                .filter_map(|entry| {
                    let path = entry.get("path")?.as_str()?.to_string();
                    let auth = entry.get("auth").and_then(Value::as_bool).unwrap_or(false);
                    Some(Claim { path, auth })
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Every page booth this binary carries: (booth, language, source). Adding a page is this one
/// line — the venue registers exactly what is listed here, so "which pages does this build serve"
/// is answered by reading the table, not by grepping for `install` calls.
#[cfg(feature = "python")]
pub const PAGES: &[(&str, &str, &str)] = &[(PAGE_BOOTH, "python", include_str!("../pages/hello.py"))];

/// Register the shipped page booths.
///
/// Each source is introspected HERE, before registering: a script booth registers without its
/// schema being read, so a page that cannot even load would otherwise be a quiet success and a
/// silent 404 at the first navigation. The venue that ships the pages is the one that can check
/// them, and it has the facts the check needs. Claims from every page go into one index, so two
/// booths claiming one path is a boot error that names both.
#[cfg(feature = "python")]
pub async fn install(engine: &Engine, facts: &serde_json::Value) -> anyhow::Result<Claims> {
    let mut claims = Claims::new();
    for (booth, _language, source) in PAGES {
        let schema = effector_runtime::carrier::python::introspect(source, Some(facts))
            .map_err(|e| anyhow::anyhow!("page booth `{booth}` does not load: {e:#}"))?;
        claims
            .add(booth, &claims_of(&schema))
            .map_err(|e| anyhow::anyhow!("page booth `{booth}` cannot claim its paths: {e}"))?;
    }
    for (booth, language, source) in PAGES {
        match engine
            .register(aura_booth::BoothType::script(*booth, *language, *source))
            .await
        {
            Ok(()) => println!(
                "prism: page booth live (`{booth}`: {})",
                claims
                    .paths()
                    .filter(|(_, owner)| owner == booth)
                    .map(|(path, _)| path)
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
            Err(e) => eprintln!(
                "prism: page booth `{booth}` did not register: {e} — its paths answer nothing"
            ),
        }
    }
    Ok(claims)
}

#[cfg(not(feature = "python"))]
pub async fn install(_engine: &Engine, _facts: &serde_json::Value) -> anyhow::Result<Claims> {
    println!("prism: no python carrier in this build — no pages");
    Ok(Claims::new())
}