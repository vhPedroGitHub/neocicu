//! Structural electrical-rule checks over extracted schematic connectivity.
//!
//! ERC findings are diagnostics, not changes to the design. The rules are
//! deliberately conservative: pin-kind declarations are metadata and no
//! undocumented electrical behavior is inferred.

use std::collections::BTreeMap;

use neocicu_model::netlist::{ComponentRef, Design, NetId, NetlistError};
use neocicu_model::{Component, Model, PinKind};

use crate::WiringGraph;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Severity {
    Warning,
    Error,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ErcIssue {
    pub severity: Severity,
    pub code: &'static str,
    pub message: String,
    pub component: Option<ComponentRef>,
    pub pin_id: Option<String>,
    pub net: Option<NetId>,
}

#[derive(Debug)]
pub enum ErcError {
    Netlist(NetlistError),
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ErcReport {
    pub issues: Vec<ErcIssue>,
}

impl ErcReport {
    pub fn error_count(&self) -> usize {
        self.issues
            .iter()
            .filter(|issue| issue.severity == Severity::Error)
            .count()
    }
    pub fn warning_count(&self) -> usize {
        self.issues
            .iter()
            .filter(|issue| issue.severity == Severity::Warning)
            .count()
    }
    pub fn is_clean(&self) -> bool {
        self.issues.is_empty()
    }
}

/// Extract connectivity, then check unconnected terminals, output conflicts,
/// unpowered inputs and accidental single-terminal signal nets.
pub fn check(model: &Model, wiring: &WiringGraph) -> Result<ErcReport, ErcError> {
    let sheet = wiring.to_sheet(model);
    let mut design = Design::default();
    design.sheets.insert("root".into(), sheet);
    let netlist = design.flatten("root").map_err(ErcError::Netlist)?;
    let mut report = ErcReport::default();
    let mut pins_by_net: BTreeMap<NetId, Vec<(ComponentRef, String, PinKind)>> = BTreeMap::new();
    for (component_ref, component) in netlist.components() {
        collect_component_issues(
            component_ref,
            component,
            wiring,
            &netlist,
            &mut report,
            &mut pins_by_net,
        );
    }
    for (net, pins) in &pins_by_net {
        let drivers: Vec<_> = pins
            .iter()
            .filter(|(_, _, kind)| matches!(kind, PinKind::Output | PinKind::PowerOut))
            .collect();
        if drivers.len() > 1 {
            report.issues.push(ErcIssue {
                severity: Severity::Error,
                code: "multiple_drivers",
                message: format!("net {net:?} has {} declared output pins", drivers.len()),
                component: None,
                pin_id: None,
                net: Some(net.clone()),
            });
        }
        if pins.iter().any(|(_, _, kind)| *kind == PinKind::PowerIn)
            && !pins.iter().any(|(_, _, kind)| *kind == PinKind::PowerOut)
            && *net != NetId::Ground
        {
            report.issues.push(ErcIssue {
                severity: Severity::Warning,
                code: "unpowered_input",
                message: format!(
                    "net {net:?} contains a power input without a declared power output"
                ),
                component: None,
                pin_id: None,
                net: Some(net.clone()),
            });
        }
        if pins.len() == 1 && *net != NetId::Ground {
            let (component, pin, _) = &pins[0];
            report.issues.push(ErcIssue {
                severity: Severity::Warning,
                code: "single_terminal_net",
                message: "connected net contains only one component pin".into(),
                component: Some(component.clone()),
                pin_id: Some(pin.clone()),
                net: Some(net.clone()),
            });
        }
    }
    report
        .issues
        .sort_by(|a, b| a.code.cmp(b.code).then(a.message.cmp(&b.message)));
    Ok(report)
}

fn collect_component_issues(
    component_ref: &ComponentRef,
    component: &Component,
    wiring: &WiringGraph,
    netlist: &neocicu_model::netlist::FlatNetlist<'_>,
    report: &mut ErcReport,
    pins_by_net: &mut BTreeMap<NetId, Vec<(ComponentRef, String, PinKind)>>,
) {
    for pin in &component.pins {
        let no_connect = wiring
            .no_connect
            .contains(&(component.id.clone(), pin.id.clone()));
        let net = netlist.net_for_pin(component_ref, &pin.id).cloned();
        match (&net, no_connect) {
            (None, false) if pin.kind != PinKind::NoConnect => report.issues.push(ErcIssue {
                severity: Severity::Warning,
                code: "unconnected_pin",
                message: format!("pin {} ({}) is not connected", pin.id, pin.display_name()),
                component: Some(component_ref.clone()),
                pin_id: Some(pin.id.to_string()),
                net: None,
            }),
            (Some(net_id), true) => report.issues.push(ErcIssue {
                severity: Severity::Error,
                code: "no_connect_wired",
                message: format!("pin {} is both marked no-connect and connected", pin.id),
                component: Some(component_ref.clone()),
                pin_id: Some(pin.id.to_string()),
                net: Some(net_id.clone()),
            }),
            (Some(net_id), false) if pin.kind == PinKind::NoConnect => {
                report.issues.push(ErcIssue {
                    severity: Severity::Error,
                    code: "no_connect_pin_wired",
                    message: format!("pin {} is typed no-connect but belongs to a net", pin.id),
                    component: Some(component_ref.clone()),
                    pin_id: Some(pin.id.to_string()),
                    net: Some(net_id.clone()),
                })
            }
            _ => {}
        }
        if let Some(net_id) = net {
            pins_by_net.entry(net_id).or_default().push((
                component_ref.clone(),
                pin.id.to_string(),
                pin.kind,
            ));
        }
    }
}
