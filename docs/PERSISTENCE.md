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
all filesystems. Parent directories are not synced, so crash durability is not
guaranteed. Replacement may change permissions and does not follow destination
symlinks on Unix. Failed pre-replacement saves leave the original untouched;
replacement errors are reported without claiming universal filesystem behavior.
No backups are created, deleted, or automatically recovered; preserve and
inspect any existing backups manually. Only Linux behavior is exercised here.
