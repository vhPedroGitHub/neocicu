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
