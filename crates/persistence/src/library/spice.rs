use std::io::Read;

use super::{read_source, Asset, Error, NamedAsset};

/// Import named `.model` records and balanced `.subckt` blocks from a SPICE
/// library file. The result is inert text. External includes, library sections
/// and interactive control blocks are outside this import format.
pub fn import_spice(reader: impl Read) -> Result<Vec<NamedAsset>, Error> {
    let source = read_source(reader)?;
    let source = source.strip_prefix('\u{feff}').unwrap_or(&source);
    let mut subcircuit: Option<(String, String)> = None;
    let mut assets: Vec<NamedAsset> = Vec::new();
    let mut model_continuation = false;
    for (index, raw) in source.lines().enumerate() {
        let line = raw.trim();
        let invalid = |reason: &str| Error::Invalid(format!("SPICE line {}: {reason}", index + 1));
        if line.is_empty() || line.starts_with('*') {
            if let Some((_, block)) = &mut subcircuit {
                append_line(block, raw);
            }
            continue;
        }
        let mut words = line.split_ascii_whitespace();
        let directive = words.next().unwrap().to_ascii_lowercase();
        if matches!(
            directive.as_str(),
            ".include" | ".inc" | ".lib" | ".endl" | ".control" | ".endc"
        ) {
            return Err(invalid(
                "external references, library sections and control blocks are unsupported",
            ));
        }
        if let Some((name, block)) = &mut subcircuit {
            // Continuation lines belong to the current block, not to a model
            // that happened to precede it. Clearing here also prevents a
            // stray '+' line after `.ends` from extending the subcircuit.
            model_continuation = false;
            if directive == ".subckt" || directive == ".end" {
                return Err(invalid("missing .ends for the current subcircuit"));
            }
            append_line(block, raw);
            if directive == ".ends" {
                if words
                    .next()
                    .is_some_and(|end_name| !end_name.eq_ignore_ascii_case(name))
                {
                    return Err(invalid("mismatched .ends name"));
                }
                let (name, block) = subcircuit.take().unwrap();
                assets.push(NamedAsset {
                    name,
                    asset: Asset::Spice(block),
                });
            }
            continue;
        }
        if line.starts_with('+') && model_continuation {
            if let Some(NamedAsset {
                asset: Asset::Spice(model),
                ..
            }) = assets.last_mut()
            {
                append_line(model, raw);
            }
            continue;
        }
        let is_model = directive == ".model";
        model_continuation = is_model;
        match directive.as_str() {
            ".model" | ".subckt" => {
                let label = if is_model { "model" } else { "subcircuit" };
                let name = words
                    .next()
                    .ok_or_else(|| invalid(&format!("missing {label} name")))?;
                if is_model && words.next().is_none() {
                    return Err(invalid("missing model type"));
                }
                let mut block = String::new();
                append_line(&mut block, raw);
                if is_model {
                    assets.push(NamedAsset {
                        name: name.into(),
                        asset: Asset::Spice(block),
                    });
                } else {
                    subcircuit = Some((name.into(), block));
                }
            }
            _ => return Err(invalid("expected a .model or .subckt declaration")),
        }
    }
    if let Some((name, _)) = subcircuit {
        return Err(Error::Invalid(format!("SPICE missing .ends for {name:?}")));
    }
    if assets.is_empty() {
        return Err(Error::Invalid("SPICE library contains no models".into()));
    }
    Ok(assets)
}

fn append_line(destination: &mut String, line: &str) {
    destination.push_str(line);
    destination.push('\n');
}
