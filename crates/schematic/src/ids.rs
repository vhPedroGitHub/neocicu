//! Stable-id and reference generation for copy/paste/duplicate and placement.
//! Produces ids/references that are unique in a [`Model`]; remap for paste is
//! `neocicu-schematic`, never touching `neocicu-model`.

use std::collections::BTreeSet;

use neocicu_model::{ComponentId, Model};

/// Collect existing component ids.
#[must_use]
pub fn existing_ids(model: &Model) -> BTreeSet<String> {
    model
        .components
        .iter()
        .map(|c| c.id.as_str().to_string())
        .collect()
}

/// Collect existing references.
#[must_use]
pub fn existing_references(model: &Model) -> BTreeSet<String> {
    model
        .components
        .iter()
        .map(|c| c.reference.clone())
        .collect()
}

/// `base`, or `base-2`, `base-3`, … first variant not in `taken`. Empty base
/// becomes `id`.
#[must_use]
pub fn fresh_id(taken: &BTreeSet<String>, base: &str) -> ComponentId {
    let base = if base.trim().is_empty() {
        "id"
    } else {
        base.trim()
    };
    if !taken.contains(base) {
        return ComponentId::new(base.to_string());
    }
    let mut n = 2;
    loop {
        let candidate = format!("{base}-{n}");
        if !taken.contains(&candidate) {
            return ComponentId::new(candidate);
        }
        n += 1;
    }
}

/// Unique stable id for `base` in `model`.
#[must_use]
pub fn unique_component_id(model: &Model, base: &str) -> ComponentId {
    fresh_id(&existing_ids(model), base)
}

/// Unique reference designator. Splits a trailing number (`R1` -> prefix `R`,
/// num `1`); finds the next free `prefix{n}`. `R1` copy -> `R2`; `R1-copy`
/// style is not used. References can't contain whitespace.
#[must_use]
pub fn unique_reference(model: &Model, reference: &str) -> String {
    unique_reference_with_taken(&existing_references(model), reference)
}

/// [`unique_reference`] against an explicit taken set (for batch remap).
#[must_use]
pub fn unique_reference_with_taken(taken: &BTreeSet<String>, reference: &str) -> String {
    let reference = reference.trim();
    if reference.is_empty() {
        return next_reference(taken, "X", 1);
    }
    if !taken.contains(reference) {
        return reference.to_string();
    }
    let (prefix, num) = split_reference(reference);
    next_reference(taken, &prefix, num.max(1))
}

fn next_reference(taken: &BTreeSet<String>, prefix: &str, start: u32) -> String {
    let mut n = start.max(1);
    loop {
        let candidate = format!("{prefix}{n}");
        if !taken.contains(&candidate) {
            return candidate;
        }
        n += 1;
    }
}

/// Split `R1` -> (`R`, 1); `Foo` -> (`Foo`, 0); `R1A` -> (`R1A`, 0).
fn split_reference(reference: &str) -> (String, u32) {
    let digits = reference
        .chars()
        .rev()
        .take_while(char::is_ascii_digit)
        .count();
    if digits == 0 || digits == reference.len() {
        return (reference.to_string(), 0);
    }
    let split = reference.len() - digits;
    let (prefix, num) = reference.split_at(split);
    (prefix.to_string(), num.parse().unwrap_or(0))
}

/// Next reference for a freshly placed `kind` letter, e.g. `R1`, `R2`. `letter`
/// = reference prefix. `taken` = existing references.
#[must_use]
pub fn next_reference_for(taken: &BTreeSet<String>, letter: &str) -> String {
    next_reference(taken, letter, 1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use neocicu_model::ComponentKind;

    #[test]
    fn fresh_id_suffixes() {
        let mut taken = BTreeSet::new();
        assert_eq!(fresh_id(&taken, "R1").as_str(), "R1");
        taken.insert("R1".to_string());
        assert_eq!(fresh_id(&taken, "R1").as_str(), "R1-2");
        taken.insert("R1-2".to_string());
        assert_eq!(fresh_id(&taken, "R1").as_str(), "R1-3");
    }

    #[test]
    fn unique_reference_increments_trailing_number() {
        let mut model = Model::new("t");
        model.add_component("R1", ComponentKind::Resistor, "1k");
        assert_eq!(unique_reference(&model, "R1"), "R2");
        model.add_component("R2", ComponentKind::Resistor, "1k");
        assert_eq!(unique_reference(&model, "R1"), "R3");
        assert_eq!(unique_reference(&model, "C1"), "C1");
    }
}
