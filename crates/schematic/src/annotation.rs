//! Reference annotation and deterministic bill-of-materials grouping.

use std::collections::{BTreeMap, BTreeSet};

use neocicu_model::{ComponentId, ComponentKind, Model};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AnnotationError {
    DuplicateReference(String),
    InvalidReference(String),
}

/// Fill only blank reference designators, preserving every existing reference.
/// The model is changed only after all existing references pass validation.
pub fn annotate_missing(model: &mut Model) -> Result<usize, AnnotationError> {
    let mut used = BTreeSet::new();
    for component in &model.components {
        if component.reference.chars().any(char::is_whitespace) {
            return Err(AnnotationError::InvalidReference(
                component.reference.clone(),
            ));
        }
        if !component.reference.is_empty() && !used.insert(component.reference.clone()) {
            return Err(AnnotationError::DuplicateReference(
                component.reference.clone(),
            ));
        }
    }
    let mut replacements = Vec::new();
    for (index, component) in model.components.iter().enumerate() {
        if component.reference.is_empty() {
            let prefix = reference_prefix(component.kind);
            let mut number = 1u32;
            let reference = loop {
                let candidate = format!("{prefix}{number}");
                if used.insert(candidate.clone()) {
                    break candidate;
                }
                number = number.saturating_add(1);
            };
            replacements.push((index, reference));
        }
    }
    let count = replacements.len();
    for (index, reference) in replacements {
        model.components[index].reference = reference.clone();
        if model.components[index].id.as_str().is_empty() {
            model.components[index].id = ComponentId::new(reference);
        }
    }
    Ok(count)
}

fn reference_prefix(kind: ComponentKind) -> &'static str {
    match kind {
        ComponentKind::Resistor => "R",
        ComponentKind::Capacitor => "C",
        ComponentKind::Inductor => "L",
        ComponentKind::VoltageSource => "V",
        ComponentKind::CurrentSource => "I",
        ComponentKind::Diode => "D",
        ComponentKind::BjtNpn | ComponentKind::BjtPnp => "Q",
        ComponentKind::MosfetN | ComponentKind::MosfetP => "M",
        ComponentKind::OpAmp | ComponentKind::Microcontroller | ComponentKind::LogicGate => "U",
        ComponentKind::Connector => "J",
        ComponentKind::Other => "X",
        _ => "X",
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BomRow {
    pub kind: String,
    pub value: String,
    pub footprint: Option<String>,
    pub model: Option<String>,
    pub parameters: Vec<String>,
    pub references: Vec<String>,
}

impl BomRow {
    pub fn quantity(&self) -> usize {
        self.references.len()
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BillOfMaterials {
    pub rows: Vec<BomRow>,
}

impl BillOfMaterials {
    pub fn to_csv(&self) -> String {
        let mut csv = String::from("quantity,reference,kind,value,footprint,model,parameters\n");
        for row in &self.rows {
            let fields = [
                row.quantity().to_string(),
                row.references.join(" "),
                row.kind.clone(),
                row.value.clone(),
                row.footprint.clone().unwrap_or_default(),
                row.model.clone().unwrap_or_default(),
                row.parameters.join("; "),
            ];
            csv.push_str(
                &fields
                    .iter()
                    .map(|field| csv_field(field))
                    .collect::<Vec<_>>()
                    .join(","),
            );
            csv.push('\n');
        }
        csv
    }
}

fn csv_field(value: &str) -> String {
    if value
        .chars()
        .any(|character| matches!(character, ',' | '"' | '\n' | '\r'))
    {
        format!("\"{}\"", value.replace('"', "\"\""))
    } else {
        value.to_string()
    }
}

/// Group identical kind/value/model/footprint/parameter records and retain the
/// reference designators that contributed to each quantity.
pub fn bill_of_materials(model: &Model) -> BillOfMaterials {
    type Key = (String, String, Option<String>, Option<String>, Vec<String>);
    let mut rows: BTreeMap<Key, Vec<String>> = BTreeMap::new();
    for component in &model.components {
        let footprint = component.footprint.as_ref().map(|fp| match &fp.library {
            Some(library) => format!("{library}:{}", fp.name),
            None => fp.name.clone(),
        });
        let model_ref = component
            .models
            .first()
            .map(|reference| format!("{}:{}", reference.kind.name(), reference.name));
        let mut parameters: Vec<String> = component
            .parameters
            .iter()
            .map(|parameter| {
                format!(
                    "{}={:?} {}",
                    parameter.name,
                    parameter.value,
                    parameter.unit.name()
                )
            })
            .collect();
        parameters.sort();
        let key = (
            component.kind.serde_name().to_string(),
            component.value.clone(),
            footprint,
            model_ref,
            parameters,
        );
        rows.entry(key)
            .or_default()
            .push(component.reference.clone());
    }
    BillOfMaterials {
        rows: rows
            .into_iter()
            .map(
                |((kind, value, footprint, model, parameters), mut references)| {
                    references.sort();
                    BomRow {
                        kind,
                        value,
                        footprint,
                        model,
                        parameters,
                        references,
                    }
                },
            )
            .collect(),
    }
}
