//! Versioned JSON persistence of the source design graph. See `docs/PERSISTENCE.md`.
pub mod library;
mod workspace;

pub use workspace::{AssemblyComponent, AssemblyVariant, Occurrence, Workspace, WORKSPACE_FILE};

use std::collections::{BTreeMap, BTreeSet};
use std::io::{Read, Write};
use std::path::Path;

use neocicu_model::netlist::{Design, Endpoint, NetClass, NetDeclaration, Sheet, Terminal, Wire};
use neocicu_model::Model;
use serde::{Deserialize, Serialize};
use thiserror::Error;

/// On-disk format identifier.
pub const FORMAT_ID: &str = "neocicu-project/1";
/// Largest accepted or emitted JSON document, in bytes.
pub const MAX_BYTES: usize = 16 * 1024 * 1024;
const MAX_INSTANCES: usize = 1024;
const MAX_DEPTH: usize = 64;

/// A source design and its root sheet definition ID.
#[derive(Debug, Clone, Default)]
pub struct Project {
    pub root: String,
    pub design: Design,
}

/// Persistence errors, including unsupported versions and invalid designs.
#[derive(Debug, Error)]
pub enum Error {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    /// A post-write durability sync of the parent directory failed. The file
    /// was already replaced (or, for a backup, created), so this is *not* a
    /// failure that leaves the original intact: the destination has changed
    /// but its directory entry may not survive a crash or power loss.
    #[error("parent directory durability sync failed: {0}; the destination was already updated")]
    DurabilitySync(std::io::Error),
    #[error("invalid JSON: {0}")]
    Json(#[from] serde_json::Error),
    #[error("document exceeds {MAX_BYTES} bytes")]
    TooLarge,
    #[error("unsupported project format: {0}")]
    UnsupportedFormat(String),
    #[error("invalid project: {0}")]
    Invalid(String),
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Document {
    format: String,
    root: String,
    design: DesignDto,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct DesignDto {
    sheets: BTreeMap<String, SheetDto>,
    custom_classes: BTreeSet<String>,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct SheetDto {
    model: Model,
    junctions: BTreeSet<String>,
    ports: BTreeSet<String>,
    instances: BTreeMap<String, String>,
    wires: Vec<(EndpointDto, EndpointDto)>,
    nets: BTreeMap<String, NetDto>,
}
#[derive(Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
enum EndpointDto {
    Pin { component: String, pin: String },
    Junction { id: String },
    Port { id: String },
    ChildPort { instance: String, port: String },
}
#[derive(Serialize, Deserialize)]
#[serde(tag = "type", content = "id", rename_all = "snake_case")]
enum ClassDto {
    Signal,
    Power,
    Custom(String),
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct NetDto {
    endpoints: Vec<EndpointDto>,
    name: Option<String>,
    class: Option<ClassDto>,
    ground: bool,
}

impl From<&Endpoint> for EndpointDto {
    fn from(e: &Endpoint) -> Self {
        match e {
            Endpoint::Local(Terminal::Pin { component, pin }) => Self::Pin {
                component: component.as_str().into(),
                pin: pin.as_str().into(),
            },
            Endpoint::Local(Terminal::Junction(id)) => Self::Junction { id: id.clone() },
            Endpoint::Local(Terminal::Port(id)) => Self::Port { id: id.clone() },
            Endpoint::ChildPort { instance, port } => Self::ChildPort {
                instance: instance.clone(),
                port: port.clone(),
            },
        }
    }
}
impl From<EndpointDto> for Endpoint {
    fn from(e: EndpointDto) -> Self {
        match e {
            EndpointDto::Pin { component, pin } => Endpoint::pin(component, pin),
            EndpointDto::Junction { id } => Terminal::Junction(id).into(),
            EndpointDto::Port { id } => Terminal::Port(id).into(),
            EndpointDto::ChildPort { instance, port } => Endpoint::ChildPort { instance, port },
        }
    }
}
impl From<&Project> for Document {
    fn from(p: &Project) -> Self {
        Self {
            format: FORMAT_ID.into(),
            root: p.root.clone(),
            design: DesignDto {
                custom_classes: p.design.custom_classes.clone(),
                sheets: p
                    .design
                    .sheets
                    .iter()
                    .map(|(id, s)| {
                        (
                            id.clone(),
                            SheetDto {
                                model: s.model.clone(),
                                junctions: s.junctions.clone(),
                                ports: s.ports.clone(),
                                instances: s.instances.clone(),
                                wires: s
                                    .wires
                                    .iter()
                                    .map(|w| ((&w.0).into(), (&w.1).into()))
                                    .collect(),
                                nets: s
                                    .nets
                                    .iter()
                                    .map(|(id, n)| {
                                        (
                                            id.clone(),
                                            NetDto {
                                                endpoints: n
                                                    .endpoints
                                                    .iter()
                                                    .map(Into::into)
                                                    .collect(),
                                                name: n.name.clone(),
                                                ground: n.ground,
                                                class: n.class.as_ref().map(|c| match c {
                                                    NetClass::Signal => ClassDto::Signal,
                                                    NetClass::Power => ClassDto::Power,
                                                    NetClass::Custom(id) => {
                                                        ClassDto::Custom(id.clone())
                                                    }
                                                }),
                                            },
                                        )
                                    })
                                    .collect(),
                            },
                        )
                    })
                    .collect(),
            },
        }
    }
}
impl From<Document> for Project {
    fn from(d: Document) -> Self {
        Self {
            root: d.root,
            design: Design {
                custom_classes: d.design.custom_classes,
                sheets: d
                    .design
                    .sheets
                    .into_iter()
                    .map(|(id, s)| {
                        (
                            id,
                            Sheet {
                                model: s.model,
                                junctions: s.junctions,
                                ports: s.ports,
                                instances: s.instances,
                                wires: s
                                    .wires
                                    .into_iter()
                                    .map(|(a, b)| Wire(a.into(), b.into()))
                                    .collect(),
                                nets: s
                                    .nets
                                    .into_iter()
                                    .map(|(id, n)| {
                                        (
                                            id,
                                            NetDeclaration {
                                                endpoints: n
                                                    .endpoints
                                                    .into_iter()
                                                    .map(Into::into)
                                                    .collect(),
                                                name: n.name,
                                                ground: n.ground,
                                                class: n.class.map(|c| match c {
                                                    ClassDto::Signal => NetClass::Signal,
                                                    ClassDto::Power => NetClass::Power,
                                                    ClassDto::Custom(id) => NetClass::Custom(id),
                                                }),
                                            },
                                        )
                                    })
                                    .collect(),
                            },
                        )
                    })
                    .collect(),
            },
        }
    }
}

impl Project {
    /// Validate all definitions, including unreachable ones, and bound hierarchy expansion.
    pub fn validate(&self) -> Result<(), Error> {
        fn visit(
            design: &Design,
            id: &str,
            stack: &mut Vec<String>,
            count: &mut usize,
        ) -> Result<(), Error> {
            if stack.len() >= MAX_DEPTH || *count >= MAX_INSTANCES {
                return Err(Error::Invalid(
                    "hierarchy exceeds depth or instance limit".into(),
                ));
            }
            if stack.iter().any(|s| s == id) {
                return Err(Error::Invalid(format!("recursive sheet {id:?}")));
            }
            let sheet = design
                .sheets
                .get(id)
                .ok_or_else(|| Error::Invalid(format!("unknown sheet {id:?}")))?;
            *count += 1;
            stack.push(id.into());
            for child in sheet.instances.values() {
                visit(design, child, stack, count)?;
            }
            stack.pop();
            Ok(())
        }
        if self.root.trim().is_empty() {
            return Err(Error::Invalid("blank root".into()));
        }
        for (id, sheet) in &self.design.sheets {
            if id.trim().is_empty() {
                return Err(Error::Invalid("blank sheet ID".into()));
            }
            sheet
                .model
                .validate()
                .map_err(|e| Error::Invalid(e.to_string()))?;
            visit(&self.design, id, &mut Vec::new(), &mut 0)?;
            self.design
                .flatten(id)
                .map_err(|e| Error::Invalid(e.to_string()))?;
        }
        visit(&self.design, &self.root, &mut Vec::new(), &mut 0)?;
        Ok(())
    }
}

fn read_document(reader: impl Read) -> Result<Vec<u8>, Error> {
    let mut bytes = Vec::new();
    reader
        .take((MAX_BYTES + 1) as u64)
        .read_to_end(&mut bytes)?;
    if bytes.len() > MAX_BYTES {
        return Err(Error::TooLarge);
    }
    Ok(bytes)
}

/// Decode a bounded JSON document and validate it before returning.
pub fn from_reader(reader: impl Read) -> Result<Project, Error> {
    let bytes = read_document(reader)?;
    decode_project(&bytes)
}

fn decode_project(bytes: &[u8]) -> Result<Project, Error> {
    // Inspect the envelope first so even a future schema receives a useful error.
    let value: serde_json::Value = serde_json::from_slice(bytes)?;
    let format = value
        .get("format")
        .and_then(|v| v.as_str())
        .ok_or_else(|| Error::Invalid("missing string format".into()))?;
    if format != FORMAT_ID {
        return Err(Error::UnsupportedFormat(format.into()));
    }
    let document: Document = serde_json::from_slice(bytes)?;
    // Model serde intentionally tolerates unknown fields and enum variants.
    // Reject anything it would discard or reinterpret when saving this format.
    fn preserved(input: &serde_json::Value, output: &serde_json::Value) -> bool {
        match (input, output) {
            (serde_json::Value::Object(a), serde_json::Value::Object(b)) => a
                .iter()
                .all(|(key, value)| b.get(key).is_some_and(|v| preserved(value, v))),
            (serde_json::Value::Array(a), serde_json::Value::Array(b)) => {
                a.len() == b.len() && a.iter().zip(b).all(|(x, y)| preserved(x, y))
            }
            (serde_json::Value::Number(a), serde_json::Value::Number(b)) => {
                a == b || a.as_f64().zip(b.as_f64()).is_some_and(|(x, y)| x == y)
            }
            _ => input == output,
        }
    }
    let normalized = serde_json::to_value(&document)?;
    if !preserved(&value, &normalized) {
        return Err(Error::Invalid("unrecognized or lossy project data".into()));
    }
    let project: Project = document.into();
    project.validate()?;
    Ok(project)
}

/// Open and validate a project file. No automatic backup recovery is attempted.
pub fn load(path: impl AsRef<Path>) -> Result<Project, Error> {
    from_reader(std::fs::File::open(path)?)
}

fn encode_document(value: &impl Serialize) -> Result<Vec<u8>, Error> {
    let mut bytes = serde_json::to_vec_pretty(value)?;
    bytes.push(b'\n');
    if bytes.len() > MAX_BYTES {
        return Err(Error::TooLarge);
    }
    Ok(bytes)
}

/// Encode deterministically, after validation.
pub fn to_vec(project: &Project) -> Result<Vec<u8>, Error> {
    project.validate()?;
    encode_document(&Document::from(project))
}

/// Replace a file using a uniquely created temporary file in the same directory.
/// The temporary file is synced before replacement, and on Unix the parent
/// directory is synced afterwards so the rename is durable across a crash.
/// A failure of that final sync is reported as [`Error::DurabilitySync`]: the
/// destination has already been replaced, so the original contents are gone.
pub fn save(path: impl AsRef<Path>, project: &Project) -> Result<(), Error> {
    let bytes = to_vec(project)?;
    overwrite_document(path.as_ref(), &bytes)
}

fn overwrite_document(path: &Path, bytes: &[u8]) -> Result<(), Error> {
    write_file(
        path,
        bytes,
        true,
        |file, bytes| {
            file.write_all(bytes)?;
            file.sync_all()
        },
        sync_parent_dir,
    )
}

/// Create a separate backup at an explicitly chosen, previously nonexistent path.
///
/// No existing file is overwritten, and no original is modified or discovered.
/// The caller must choose an independent path and retain it for recovery. The
/// backup file and its parent directory are synced on Unix; a final directory
/// sync failure is reported as [`Error::DurabilitySync`] and means the backup
/// was created but may not be durable.
pub fn save_backup(path: impl AsRef<Path>, project: &Project) -> Result<(), Error> {
    let bytes = to_vec(project)?;
    write_file(
        path.as_ref(),
        &bytes,
        false,
        |file, bytes| {
            file.write_all(bytes)?;
            file.sync_all()
        },
        sync_parent_dir,
    )
}

/// Flush the parent directory entry left by a successful `persist`.
///
/// On Unix, fsync-ing the directory after a rename/create is what makes the
/// entry itself durable across a crash; syncing only the file is not enough.
/// This is a no-op on non-Unix targets, where no portable equivalent exists
/// and directory durability is therefore not guaranteed. Filesystems that do
/// not support directory fsync may return an error here; the caller reports it
/// distinctly because the file operation has already taken effect.
#[cfg(unix)]
fn sync_parent_dir(parent: &Path) -> std::io::Result<()> {
    std::fs::File::open(parent)?.sync_all()
}

#[cfg(not(unix))]
fn sync_parent_dir(_parent: &Path) -> std::io::Result<()> {
    Ok(())
}

/// Load and validate a backup without modifying the original or the backup.
///
/// The caller explicitly decides whether and where to save the returned project.
pub fn load_backup(path: impl AsRef<Path>) -> Result<Project, Error> {
    load(path)
}

fn write_file(
    path: &Path,
    bytes: &[u8],
    replace: bool,
    write: impl FnOnce(&mut std::fs::File, &[u8]) -> std::io::Result<()>,
    sync_parent: impl FnOnce(&Path) -> std::io::Result<()>,
) -> Result<(), Error> {
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let mut temp = tempfile::NamedTempFile::new_in(parent)?;
    write(temp.as_file_mut(), bytes)?;
    if replace {
        temp.persist(path).map_err(|e| Error::Io(e.error))?;
    } else {
        temp.persist_noclobber(path)
            .map_err(|e| Error::Io(e.error))?;
    }
    // `persist` has already changed the destination. Report a sync failure
    // distinctly instead of implying a pre-replacement failure that would
    // leave the original intact; callers can still see the new contents.
    sync_parent(parent).map_err(Error::DurabilitySync)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn failed_write_after_temp_creation_leaves_original_untouched() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("original.ncic");
        std::fs::write(&path, b"original").unwrap();
        let result = write_file(
            &path,
            b"new",
            true,
            |file, _| {
                file.write_all(b"partial")?;
                Err(std::io::Error::other("injected failure"))
            },
            |_| panic!("no directory sync may run when the write failed"),
        );
        assert!(matches!(result, Err(Error::Io(_))));
        assert_eq!(std::fs::read(path).unwrap(), b"original");
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    #[test]
    fn failed_parent_sync_after_replace_reports_replacement_happened() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("original.ncic");
        std::fs::write(&path, b"original").unwrap();
        let calls = std::cell::Cell::new(0);
        let result = write_file(
            &path,
            b"replacement",
            true,
            |file, bytes| {
                file.write_all(bytes)?;
                file.sync_all()
            },
            |parent| {
                assert_eq!(parent, dir.path());
                calls.set(calls.get() + 1);
                Err(std::io::Error::other("injected directory sync failure"))
            },
        );
        assert!(matches!(result, Err(Error::DurabilitySync(_))));
        assert_eq!(calls.get(), 1);
        // A post-replacement sync error is distinct from a pre-replacement
        // failure: the new contents are already at the destination.
        assert_eq!(std::fs::read(&path).unwrap(), b"replacement");
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    #[test]
    fn failed_parent_sync_after_backup_creation_keeps_original() {
        let dir = tempfile::tempdir().unwrap();
        let original = dir.path().join("original.ncic");
        let backup = dir.path().join("backup.ncic");
        std::fs::write(&original, b"original").unwrap();
        let result = write_file(
            &backup,
            b"backup bytes",
            false,
            |file, bytes| {
                file.write_all(bytes)?;
                file.sync_all()
            },
            |_| Err(std::io::Error::other("injected directory sync failure")),
        );
        assert!(matches!(result, Err(Error::DurabilitySync(_))));
        assert_eq!(std::fs::read(&original).unwrap(), b"original");
        assert_eq!(std::fs::read(&backup).unwrap(), b"backup bytes");
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 2);
    }

    #[cfg(unix)]
    #[test]
    fn real_parent_directory_sync_succeeds() {
        let dir = tempfile::tempdir().unwrap();
        // Exercises the platform helper actually used by save/save_backup;
        // tempdirs on the CI filesystems support directory fsync.
        sync_parent_dir(dir.path()).unwrap();
    }
}
