//! The venue's facts (ADR-0061 §3): the UI namespace and the variant table a booth's SDK reads.
//!
//! The table maps a name a page writes (`muted`, `heading-1`, `card`) to ONE class string. One
//! class is the contract: the SDK puts each value into the wire's `attrs.class` as a single entry,
//! so a value with a space in it would silently become two classes and draw whatever those two
//! happen to mean.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use prism::ui::{facts, tokens, UI_PREFIX};
use serde_json::Value;

#[test]
fn the_facts_carry_the_namespace_and_the_table() {
    let facts = facts();
    assert_eq!(facts["ui"], Value::String(UI_PREFIX.into()), "the namespace rides the facts");
    assert_eq!(facts["tokens"], tokens(), "the table rides them too");
}

#[test]
fn every_variant_is_one_class_name() {
    let table = tokens();
    let table = table.as_object().expect("a table of types");
    assert!(!table.is_empty(), "a venue that declares no variants declares no table");
    for (node_type, variants) in table {
        let variants = variants.as_object().expect("a map of names to classes");
        for (name, class) in variants {
            let class = class.as_str().expect("a class string");
            assert!(!class.is_empty(), "{node_type}.{name} maps to nothing");
            assert!(
                class.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-'
                    || c == '_'),
                "{node_type}.{name} is ONE class, not a list: {class:?}"
            );
        }
    }
}

#[test]
fn the_sheets_vocabulary_is_what_the_table_names() {
    // fluxen's `core.css` declares these beside `.text` and as a frame's card (ADR 0057 there).
    // The table copies the sheet, so a rename on either side has to be a deliberate edit here.
    let table = tokens();
    let text = table["text"].as_object().expect("text variants");
    let mut names: Vec<&str> = text.keys().map(String::as_str).collect();
    names.sort_unstable();
    assert_eq!(names, ["danger", "heading-1", "heading-2", "heading-3", "muted"]);
    for name in &names {
        assert_eq!(text[*name], Value::String((*name).into()), "the sheet's class is the name");
    }
    assert_eq!(table["frame"]["card"], "is-card", "a card is the sheet's effect, not a name");
}