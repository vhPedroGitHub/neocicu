# Project persistence (.ncic)

The persistence crate defines the first published project format: UTF-8 JSON with
`format: "neocicu-project/1"`, `root` (sheet definition ID), and `design`
(`sheets` and `custom_classes`). Sheet maps and sets are sorted by ID; vector
order (components, pins, parameters, wires and endpoints) is preserved. Each
sheet stores its model, junctions, ports, child instances, wires and net
declarations. Endpoints have a `type` of `pin`, `junction`, `port` or
`child_port`; custom net classes use a `type` and `id`. Component data follows
the versioned model component schema. Flattened netlists and generated net IDs
are never saved; call `Design::flatten` to derive them.

There is no historical project format to migrate: the old `FORMAT_ID` constant
was a scaffold, not a reader or a published older schema. Unknown format IDs,
including hypothetical older and future versions, are rejected rather than
inventing a migration. Version 1 rejects unknown fields and unrecognized
component variants rather than silently dropping them on a subsequent save;
known model defaults may be omitted.

When the first real schema change requires migration, retain a version-specific
DTO and fixture for version 1, dispatch by the envelope before decoding,
convert explicitly to the current in-memory source graph, and validate the
result before returning it. Tests must cover preserved IDs and values, old-to-new
round trips and rejected future versions; the writer emits only the current
format. Do not infer migrations for versions that were never published.

Reads are limited to 16 MiB, hierarchy depth to 64 and expanded instances per
sheet to 1024. All sheet definitions, including unused ones, are checked for
component validity, references, connectivity and recursion. These limits do not
constitute a general CPU or memory sandbox for hostile input. Writes validate
first and enforce the same byte limit.

`save` serializes before touching the destination, creates a unique temporary
file in the same directory, writes and syncs it, then uses tempfile's persist
operation to replace the destination. On Unix this is rename; on Windows the
crate uses the platform replacement API, whose behavior can differ when files
are open or on unsupported filesystems. Replacement is not promised atomic on
all filesystems. After a successful replacement (or backup creation), the
parent directory is fsynced on Unix so the directory entry is durable across a
crash; syncing only the file contents is not sufficient. This is a Unix-only
operation: on non-Unix targets it is a no-op and directory durability is not
guaranteed. Some filesystems do not support directory fsync and may reject it;
there is no fallback that would make the entry durable. A failure of this
final sync is returned as the distinct `Error::DurabilitySync`, which means the
destination was *already* replaced/created but its directory entry may not
survive a crash. It must not be interpreted as a pre-replacement failure: the
original is no longer intact after a `save`. By contrast, failures before the
persist step (validation, temporary-file write/sync, replacement itself) use
the ordinary error variants (for example `Error::Invalid`, `Error::Io`) and
leave the original untouched. Replacement may
change permissions and does not follow destination symlinks on Unix.
`save_backup` explicitly creates a separate caller-selected backup and refuses
to overwrite an existing path; the caller must choose a path independent of
the original. `load_backup` validates and returns its contents without touching
the original: recovery requires an explicit subsequent `save` by the caller.
There is no automatic backup, rotation, discovery or recovery. A failed backup
creation leaves an existing backup untouched; cleanup of temporary files and
no-clobber semantics depend on the filesystem and tempfile implementation.
The replacement and backup tests run without OS gating in the existing Linux,
Windows and macOS CI matrix; local results alone only demonstrate Linux behavior.

## Workspace directories and assemblies

A project directory can contain a `project.ncic-workspace` manifest. The
workspace API reads and writes the manifest in an existing directory. It uses
the same temporary-file replacement as `save`. A single manifest keeps the
schematic and assembly data together. The directory can also hold
user-managed files, which the workspace API does not scan or change.

The manifest has `format: "neocicu-workspace/1"`, an embedded `project`
using the standalone v1 schema above, named `variants`, and named
`bom_groups`. A standalone `.ncic` file imports through
`Workspace::new(load(path)?)` and starts without assembly metadata. The
standalone file format and `Project` API remain unchanged.

Sheets and reusable blocks follow the source hierarchy. One sheet definition
can be instantiated multiple times. Each assembly occurrence uses a
`path` array of instance IDs from the root plus the stable `component` ID.
For example, `{"path":["left"],"component":"r1"}` refers only to the
`r1` component in the `left` instance. An empty path refers to the root sheet.

A named variant supplies an `unpopulated` set. The baseline returned by
`Workspace::assembly(None)` includes all occurrences. A BOM group lists
occurrences, and an occurrence can have at most one group. Grouping applies
across variants and the selected variant filters out unpopulated components
from the assembly view. Variants and groups never modify the source or its
electrical netlist. Missing occurrences, ambiguous groups, blank group and
variant names, and unsupported format versions are reported as errors.
