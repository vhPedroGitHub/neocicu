//! Strict reader for a documented SPICE DC subset.
//!
//! Supported records are R, independent DC V/I sources, `.title`, `.end`, and
//! full-line `*` comments. Unsupported cards fail with line and token context;
//! they are never silently dropped from a circuit.

use std::collections::BTreeMap;

use crate::nonlinear;
use crate::nonlinear::{Device, NonlinearError, Options, Report};
use neocicu_model::netlist::{ComponentRef, NetId, Scoped, Terminal};
use neocicu_model::ComponentId;

#[derive(Clone, Debug, PartialEq)]
pub struct ParsedNetlist {
    pub devices: Vec<Device>,
    pub node_names: BTreeMap<String, NetId>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParseError {
    pub line: usize,
    pub message: String,
}

impl std::fmt::Display for ParseError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "SPICE line {}: {}", self.line, self.message)
    }
}
impl std::error::Error for ParseError {}

pub fn parse_dc(source: &str) -> Result<ParsedNetlist, ParseError> {
    let mut nodes = BTreeMap::<String, NetId>::new();
    let mut devices = Vec::new();
    let mut references = BTreeMap::<String, ()>::new();
    let mut ended = false;
    for (line_index, raw) in source.lines().enumerate() {
        let line_number = line_index + 1;
        let line = raw.split('$').next().unwrap_or("").trim();
        if line.is_empty() || line.starts_with('*') {
            continue;
        }
        let tokens: Vec<_> = line.split_whitespace().collect();
        if ended {
            return Err(error(line_number, "record appears after .end"));
        }
        if tokens[0].eq_ignore_ascii_case(".title") {
            continue;
        }
        if tokens[0].eq_ignore_ascii_case(".end") {
            if tokens.len() != 1 {
                return Err(error(line_number, ".end takes no arguments"));
            }
            ended = true;
            continue;
        }
        let reference = tokens[0];
        let prefix = reference.chars().next().unwrap_or(' ').to_ascii_uppercase();
        let needed = match prefix {
            'R' | 'V' | 'I' => 4,
            _ => {
                return Err(error(
                    line_number,
                    format!("unsupported card `{reference}`"),
                ))
            }
        };
        if tokens.len() != needed {
            return Err(error(
                line_number,
                format!("{reference} expects {} fields", needed - 1),
            ));
        }
        let normalized = reference.to_ascii_uppercase();
        if references.insert(normalized.clone(), ()).is_some() {
            return Err(error(
                line_number,
                format!("duplicate reference `{reference}`"),
            ));
        }
        let positive = node(tokens[1], &mut nodes, line_number)?;
        let negative = node(tokens[2], &mut nodes, line_number)?;
        if positive == negative {
            return Err(error(line_number, "device terminals must differ"));
        }
        let value = parse_number(tokens[3]).ok_or_else(|| {
            error(
                line_number,
                format!("invalid numeric value `{}`", tokens[3]),
            )
        })?;
        if !value.is_finite() {
            return Err(error(line_number, "numeric value is not finite"));
        }
        let id = ComponentRef {
            path: Vec::new(),
            local: ComponentId::new(normalized),
        };
        devices.push(match prefix {
            'R' if value > 0.0 => Device::Resistor {
                id,
                positive,
                negative,
                resistance_ohms: value,
            },
            'R' => return Err(error(line_number, "resistance must be positive")),
            'V' => Device::VoltageSource {
                id,
                positive,
                negative,
                voltage: value,
            },
            'I' => Device::CurrentSource {
                id,
                positive,
                negative,
                amperes: value,
            },
            _ => unreachable!(),
        });
    }
    if devices.is_empty() {
        return Err(error(1, "netlist has no supported device cards"));
    }
    Ok(ParsedNetlist {
        devices,
        node_names: nodes,
    })
}

impl ParsedNetlist {
    pub fn solve_dc(&self, options: Options) -> Result<Report, NonlinearError> {
        nonlinear::solve(&self.devices, options)
    }
}

fn node(name: &str, nodes: &mut BTreeMap<String, NetId>, line: usize) -> Result<NetId, ParseError> {
    let key = name.to_ascii_lowercase();
    if key == "0" || key == "gnd" {
        return Ok(NetId::Ground);
    }
    if key.is_empty() || key.chars().any(char::is_whitespace) {
        return Err(error(line, "invalid node name"));
    }
    if let Some(id) = nodes.get(&key) {
        return Ok(id.clone());
    }
    let id = NetId::Implicit(Scoped {
        path: Vec::new(),
        local: Terminal::Junction(format!("spice:{key}")),
    });
    nodes.insert(key, id.clone());
    Ok(id)
}

fn parse_number(text: &str) -> Option<f64> {
    if let Ok(value) = text.parse::<f64>() {
        return Some(value);
    }
    let split = text.find(|ch: char| ch.is_ascii_alphabetic() && ch != 'e' && ch != 'E')?;
    let (number, suffix) = text.split_at(split);
    let value = number.parse::<f64>().ok()?;
    let suffix = suffix.to_ascii_lowercase();
    let multiplier = match suffix.as_str() {
        "" => 1.0,
        "t" => 1e12,
        "g" => 1e9,
        "meg" => 1e6,
        "k" => 1e3,
        "m" => 1e-3,
        "u" => 1e-6,
        "n" => 1e-9,
        "p" => 1e-12,
        "f" => 1e-15,
        _ => return None,
    };
    Some(value * multiplier)
}

fn error(line: usize, message: impl Into<String>) -> ParseError {
    ParseError {
        line,
        message: message.into(),
    }
}
