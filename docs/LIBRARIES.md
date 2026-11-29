# Library import and resolution

The Rust API in `neocicu_persistence::library` imports KiCad and SPICE sources
from a reader and builds a catalog from caller-selected library releases. A
release has a scope (`Project` or `Global`), a namespace, and an exact version
label. Register an imported file under its release label and use `Catalog::resolve`
to look up an asset by kind and name. A component reference's `library` field
can supply the namespace.

Project matches take precedence over global matches. Include an exact version
in `Selection` to pin a lookup to that label. The resolver returns an error
if matching assets at the selected scope span multiple namespaces or versions.
SPICE names are ASCII case-insensitive. KiCad and other asset names, namespaces,
and version labels are case-sensitive. A catalog registration with duplicate
assets fails without inserting any part of that registration.

`Selection::symbol`, `Selection::footprint`, `Selection::model_3d`, and
`Selection::spice_model` build a selection from the corresponding
`neocicu-model` reference type, using its `library` field as the namespace.
`spice_model` rejects non-SPICE `ModelKind`s: this catalog stores no behavioral
or firmware assets. 3D lookups use the resource name only; the reference's
format hint is not part of the key, so callers should check the resolved
`Asset::Model3d` format when the format matters.

Supported inputs:

- KiCad 6+ `.kicad_sym` symbol libraries and `.kicad_mod` footprint files.
  Import retains source records, including nested units, properties, graphics,
  inherited-symbol names, and pads. Geometry interpretation and inheritance
  expansion are left to consumers. [KiCad file formats](https://dev-docs.kicad.org/en/file-formats/)
- Text SPICE libraries with named `.model` and `.subckt` declarations, including
  model continuation lines and matching `.ends` delimiters. Library sections,
  external includes, and interactive control blocks are outside the importer.
  Import is syntax recognition only: it preserves inert text and does not
  derive device equations, parameters, or netlists, and does not simulate any
  model. [ngspice documentation](https://ngspice.sourceforge.io/docs.html)
- Caller-supplied 3D bytes and their format label. The catalog does not parse
  mesh data.

Text import accepts up to 4 MiB per file and bounds KiCad nesting to 64.
The catalog holds source assets in memory. The caller chooses which sources
to open and how to store and reload its version selections. Import and
resolution do not execute SPICE text, load vendor paths, or fetch libraries.
Use sources whose license permits the intended use.

## Component bundles and browsing

`neocicu_model::library` defines the structure used to browse components. A
`Bundle` carries a stable id, display name, coarse `Category`, exact release
label, search metadata, and references to a symbol, footprint, 3D resources,
SPICE models, and documentation. Artifacts may be absent; the bundle stores
only references, never asset bodies or device parameters. `ComponentLibrary`
keys bundles by id and offers category counts, category listings and a
case-insensitive token search over metadata and reference names. Search terms
are matched as substrings and must all be present; an empty query returns all
bundles in id order.

`Catalog::resolve_bundle` resolves a bundle through the same `Catalog::resolve`
rules used by component references. It pins every lookup to the bundle's
version label, applies project/global shadowing, and fails as a whole if any
present reference is missing or ambiguous. Documentation is stored as inert
text in `Asset::Documentation` and selected with `Selection::documentation`.
No document path is opened or fetched by the library layer.

## Sources, signals and stimuli

`neocicu_model::source` adds an optional `Bundle::source` descriptor for source
and stimulus catalog entries. `SourceSpec` records the electrical quantity
(`voltage` or `current`), an application role (`independent`, `rail`, `battery`,
`solar`, or `other`), a stable terminal order (`pn` or `np`), and a waveform.
The default terminal convention is `pn`. Roles and categories are browsing
metadata; battery and solar/PV roles do not imply battery chemistry, an
irradiance model, or other electrical behavior. `ComponentLibrary::sources`
and `ComponentLibrary::search_sources` use the same deterministic id ordering
and token/category rules as ordinary bundle search. Waveform kind, quantity,
role, distribution, and file provenance are part of the searchable metadata.

Polarity defines which terminal receives each logical pin: `pn` maps the
positive terminal to pin `p` and negative to pin `n`; `np` maps positive to
`n` and negative to `p`. Thus voltage is always
`V(positive) - V(negative)`, and positive current flows from positive to
negative (p→n for `pn`, n→p for `np`). Changing `pn` to `np` swaps the physical
pin-to-positive/negative mapping; it does not change the waveform descriptor
or reinterpret its signed levels.

The optional `Bundle::source` field is wire-compatible: old serialized bundles
without it deserialize as `None`, and `None` is omitted when serializing. This
is a pre-1.0 Rust API, however; external exhaustive `Bundle` struct literals
and destructuring patterns must be updated to account for the new field.

Supported waveform descriptors are:

- `dc`: one constant `level`, in volts or amperes.
- `ac`: sinusoidal phasor with nonnegative `amplitude`, `frequency_hz`, and
  `phase_rad`.
- `sine`: time-domain sine with `amplitude`, `frequency_hz`, `phase_rad`, and
  signed `offset`; amplitude is nonnegative.
- `pulse`: `initial`/`pulsed` levels plus `delay_s`, `rise_s`, `fall_s`,
  `width_s`, and `period_s`. Field names carry the time unit.
- `pwl`: ordered `points` with `time_s` and `value`; equal consecutive times
  are allowed to describe a step.
- `noise`: a `distribution` (`uniform`, `gaussian`, or `other`), `amplitude`,
  and a `seed` for reproducible consumers.
- `file_driven`: a `FileSourceRef` naming a waveform file asset.

`FileSourceRef` stores a stable file name, optional catalog namespace, format
label, exact release label, and an optional SHA-256 digest. It names provenance
only: this layer does not open, parse, interpolate, or execute file contents.
The persistence catalog in this release has no waveform-file `AssetKind`, so
resolving that reference is not implemented. `Catalog::resolve_bundle` does not
attempt to resolve `Bundle::source`.

Validation is structural: values must be finite, pulse timing and noise
amplitude and AC/sine amplitudes and frequencies must not be negative, pulse
width and period must be positive, PWL times must be non-decreasing, and
required provenance fields must be non-empty. Zero AC/sine frequency is
permitted and means a zero-frequency descriptor; consumers decide its
interpretation. Zero amplitude is permitted. Levels, offsets, and PWL samples
may be signed. Units are volts or amperes according to quantity, seconds for
time, hertz for frequency, and radians for phase.
No numeric defaults or datasheet values are supplied. These descriptors do not
evaluate a waveform, generate samples, define a simulator model, or assert that
a source has been simulated. Unknown waveform kinds are retained as serde
fallbacks and rejected by validation rather than silently interpreted.
