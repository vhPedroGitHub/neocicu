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

## Connectors, switches, relays and protection descriptors

A bundle may carry an optional `neocicu_model::library::DeviceDescriptor`
(`Bundle::device`). It declares structural metadata for connectors, switches,
buttons, relays, fuses, TVS diodes, MOVs, ESD suppressors and breakers:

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

The persistence catalog is unchanged: `Catalog::resolve_bundle` still resolves
only symbol, footprint, 3D, SPICE and documentation references at the bundle's
exact version. A descriptor is not an asset and adds no SPICE models. This
layer stores no numeric ratings, datasheet curves or simulation results, and
it does not claim that a protection device has been simulated. Simulation of
fuse opening, breaker tripping or transient clamping is outside this task.
