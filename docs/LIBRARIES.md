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
label, exact release label, and an optional SHA-256 digest. Register the bytes
explicitly as `Asset::WaveformCsv`. `Catalog::waveform_bytes` selects a
waveform at its exact version using the same project-before-global precedence
as other assets. `Catalog::prepare_waveform` also parses and validates the
selected bytes. These lookups are separate from `Catalog::resolve_bundle`.

`neocicu_model::source_evaluator::evaluate` prepares deterministic values for
valid DC, sine, pulse and PWL descriptors at a finite non-negative time in
seconds. It preserves signed values and does not apply polarity to terminal
voltages/currents. Sine uses `offset + amplitude*sin(2π f t + phase)`. PWL
holds the endpoint values outside the knot range, interpolates linearly, and
uses the last value at duplicate-time steps. Pulses use linear ramps, an
instantaneous edge for zero ramp duration, delay before the first edge, and
periodic phases; pulse width includes the rise and the falling ramp begins at
`delay + width`. Width must be at least the rise duration, and width plus fall
must fit within the period; these relationships are validated using
overflow-safe comparisons. Exact ramp boundaries are inclusive at the start
and exclusive at the end, while zero-duration ramps are instantaneous edges.

The scalar evaluator handles ideal time-domain values. AC phasors are data for
small-signal analysis. File data can be
prepared explicitly with `PreparedWaveform::from_csv(&FileSourceRef,
SourceQuantity, bytes)`: only caller-provided bytes are read, CSV must be UTF-8
with the exact header `time_s,value_v` for voltage or `time_s,value_a` for
current, followed by exactly two comma-separated finite numeric columns. Times
must be non-decreasing; duplicate knots are permitted and the last sample at a
knot wins. Sampling linearly interpolates between knots and holds endpoint
values outside the sample range. Input is limited to 1 MiB and 65,536 rows.
The parser accepts plain numeric CSV. Callers supply the bytes without
implicit path or network access. When the reference includes a SHA-256 digest,
the parser verifies the exact bytes before interpreting them.

`neocicu_sim_core::transient::sources::solve_with_sources` binds a descriptor
to each ideal voltage or current source in a linear transient circuit.
For a file-driven binding, supply the bytes resolved by
`Catalog::waveform_bytes`. The solver steps on PWL and CSV knots, pulse
transitions, and seeded noise sample boundaries. Callers choose the noise
sample interval and bind the circuit terminals in the descriptor's polarity
order.

Validation is structural: values must be finite, pulse timing and noise
amplitude and AC/sine amplitudes and frequencies must not be negative, pulse
width and period must be positive, PWL times must be non-decreasing, and
required provenance fields must be non-empty. Zero AC/sine frequency is
permitted and means a zero-frequency descriptor; consumers decide its
interpretation. Zero amplitude is permitted. Levels, offsets, and PWL samples
may be signed. Units are volts or amperes according to quantity, seconds for
time, hertz for frequency, and radians for phase.
Source values are supplied by the descriptor. Battery, rail and solar roles
classify a source, whose ideal behavior is defined by its waveform. Unknown
waveform kinds are retained as serde fallbacks and rejected by validation.

## Connectors, switches, relays and protection descriptors

A bundle may carry an optional `neocicu_model::library::DeviceDescriptor`
(`Bundle::device`). It declares structural metadata for connectors, switches,
buttons, relays, fuses, TVS diodes, MOVs, ESD suppressors and breakers:

The optional `device` field has a serde default: older bundle JSON without it
deserializes with `None`, and `None` is omitted when serialized. `Bundle::source`
has the same compatibility behavior. This is a pre-1.0 Rust API, not a promise
of source compatibility: external exhaustive `Bundle` struct literals and
destructuring patterns must account for both optional fields, and code that
assumes the old fixed length of `Category::ALL` must be updated when the known
taxonomy grows.

- `DeviceClass`: `connector`, `switch`, `button`, `relay`, `fuse`, `tvs`, `mov`,
  `esd`, `breaker`, or the forward-compatible `other`.
- `Directionality`: `not_applicable`, `unidirectional` or `bidirectional`.
  Only TVS, MOV and ESD entries carry a declared orientation. The value says
  how a part is intended to be placed; it is **not** an I-V curve or a
  simulated conduction direction.
- `NormalState`: `not_applicable`, `normally_open` or `normally_closed`.
  Switches, buttons and relays declare their unactuated contact form; fuses
  and breakers declare their intact conducting path as `normally_closed`.
  It is a static contact description, not a switch event model.
- `protection`: an optional `ProtectionFunction`, either `overcurrent`
  (fuse, breaker) or `transient_suppression` (TVS, MOV, ESD). This is a
  functional label for browsing, not a trip threshold, clamp voltage, energy
  rating or waveform.

`DeviceClass::category()` maps connectors to `Category::Connector`, switches
and buttons to `Category::Switch`, relays to `Category::Relay`, and all five
protection families to `Category::Protection`. `ComponentLibrary::in_class`
lists bundles declaring a given class in stable id order, and the descriptor
terms are included in `Bundle::matches`, so searches such as
`transient_suppression` or `bidirectional` are deterministic. `validate()`
checks structural consistency: a class must declare the expected protection
intent (or none for non-protection classes), only shunt suppression families
may declare orientation, only contact-bearing families may declare a normal
state, and the bundle category must agree with the class. Unknown serde names
read as `other` and are accepted without semantic checks so newer catalogues
remain readable.

Unknown enum names use explicit `Other`/`other` serde fallbacks. Validation
accepts those fallback values without assigning meaning to them; unknown device
classes skip class-specific checks, while a known class still rejects known,
contradictory values. This favors forward-readable catalog data over silently
reinterpreting a future value or rejecting the entire catalog.

Catalog descriptors supply the classification. Explicitly parameterized
behavior is available in `neocicu_model::protection`:

- `Contact` selects the open or closed conductance from the resting state and
  the caller's actuation signal.
- `Clamp` gives branch current and differential conductance with independent
  forward and reverse knees for idealized TVS, MOV and ESD shunts.
- `Overcurrent` integrates excess squared branch current with exponential
  cooling. A tripped fuse latches open. A manual breaker can reclose after its
  thermal load drops below the trip threshold.

Parameters must come from the caller. A circuit integrator supplies the
terminal order, commits overload state for accepted intervals, and chooses
event step sizes. The models treat each committed interval as constant-current
and omit contact bounce, arcing and junction capacitance.
