# Local AutoEQ ParametricEQ import

Sonante accepts a user-selected Equalizer APO `ParametricEQ` text file. The
reader recognizes the format emitted by AutoEq's `write_eqapo_parametric_eq`
(`Preamp` and numbered `PK`, `LSC`, or `HSC` filters). It does not connect to
AutoEq, OPRA, or another catalog, and the application bundles no measurement
or headphone-profile database. The selected file remains user supplied; only
its filter values are copied into the existing local EQ preset store.

The AutoEq project code is published under MIT. That statement should not be
read as a blanket license for every measurement or profile distributed in the
project repository: this feature does not bundle or redistribute those data.
Users should follow the terms and attribution supplied with the particular
file they choose. The filename is used only as the suggested preset name; the
full path and a separate provenance field are not persisted because the
existing preset schema has no provenance field and this change does not add a
schema migration. AutoEq format reference: <https://github.com/jaakkopasanen/AutoEq/blob/master/autoeq/frequency_response.py>.

No OPRA records are included or fetched. The application has an isolated parser
for synthetic/schema-shaped OPRA JSONL fixtures only; it is not connected to a
catalog, network client, cache, preset store, or playback. OPRA states that its
manufacturer, product, and EQ data are CC BY-SA 4.0, while its code is MIT; any
future OPRA catalog integration would need its own attribution, licensing, and
distribution review before implementation. Reference:
<https://github.com/opra-project/OPRA>.

The online-catalog investigation remains blocked on record-level provenance.
OPRA's [consumption guide](https://github.com/opra-project/OPRA/blob/main/docs/CONSUMING.md)
describes the generated JSONL catalog and asks consumers to limit unnecessary
traffic. OPRA's README declares CC BY-SA 4.0 for its dataset and says it began
by ingesting AutoEq material. AutoEq's maintainer separately clarified that
AutoEq's MIT license was intended for code, not measurement data
([AutoEq issue #790](https://github.com/jaakkopasanen/AutoEq/issues/790)).
Those statements do not establish the rights/provenance of every upstream
measurement or preset row for Sonante's remote cache and presentation. Until a
source-specific basis is confirmed, Sonante does not redistribute measurements
or ready-made online profiles. The user-provided local-file importer above
remains available.

Since 0.9.0, "Meus fones" embeds only an index of headphone names and file
paths. When the user picks a headphone, and after an explicit consent, that
user's computer downloads the chosen curves from the AutoEq repository at a
fixed commit and keeps them in a local cache. No curve is part of Sonante or
of its test fixtures. See
[PLANNING-MEUS-FONES-0.9.0.md](PLANNING-MEUS-FONES-0.9.0.md).

The current Sonante preset editor has ten filter slots. Inputs with one through
ten numbered filters are preserved in order; unused editor slots are added as
disabled neutral bands. Files with more than ten filters, unknown filter types,
malformed lines, or values outside Sonante's existing limits are rejected, not
truncated or approximated. The requested preamp is retained and the existing
DSP headroom assessment remains responsible for deriving the safe applied
attenuation. Saving an import creates an unselected user-preset copy; it does
not change the active preset, enable EQ, or alter the current audio route.
