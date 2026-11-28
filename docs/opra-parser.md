# Isolated OPRA JSONL parser

src-tauri/src/opra_catalog.rs parses the documented OPRA dump envelope
(type, id, data) for vendor, product, and eq records. The parser remains pure
and in-memory. `src-tauri/src/opra_online.rs` is a separate, on-demand,
read-only catalog client used by the Linux AutoEQ browser. It does not connect
to the preset store or EQ activation. Regression fixtures remain synthetic; a
bounded official snapshot was also parsed from a temporary file during this
diagnostic and was not written to the application cache.

The record payloads follow OPRA's vendor, product, and EQ schemas. Schema
optional fields remain Option values instead of being silently replaced by
schema defaults. EQ records preserve the record ID, optional product ID,
author, details, source link, global gain, and ordered bands. Product/vendor
identifiers and optional artwork paths are retained as data; no artwork is
loaded or executed. Duplicate JSON object keys, duplicate record IDs, unknown
fields, malformed records, and supplied references to missing records reject
the whole catalog. Records may refer to a vendor/product appearing later in
the JSONL stream.

Every input is bounded: 64 MiB/catalog, 256 KiB/line, 50,000 records,
4,096 UTF-8 bytes/string, depth 16, 8,192 JSON nodes/record, and 256
bands/profile. Identifiers use a conservative 1–128 character ASCII set
(letters, digits, underscore, hyphen, period, colon, and ampersand), matching
separators observed in the generated OPRA IDs. Text, URIs, and relative
asset names receive syntax and size checks; they remain untrusted display data.
The parser does not fetch URLs or assets. The browser ignores artwork URLs and
shows profile HTTP(S) links only as inert text (credential-bearing URLs are
hidden); record links are never opened automatically.

All seven schema filter kinds are preserved without conversion:
peak_dip, high_shelf, low_shelf, low_pass, high_pass, band_pass,
and band_stop. The read-only compatibility assessment reports supported
filter kinds, the editor's ten-band capacity, parameter-range compatibility,
and unresolved semantics independently. It does not truncate bands or make a
preset applicable. In particular, OPRA's Q definition and overall gain
semantics have not been established as equivalent to Sonante's controls.

## Read-only OPRA-to-Sonante assessment (AUTOEQ-071-04)

`src-tauri/src/opra_compat.rs` consumes the parsed `Catalog` and assesses an
individual EQ record in memory. It does not fetch a record, persist a preset,
or enable EQ. Its result distinguishes `compatible`, `incompatible`, and
`unverified`, with typed reasons that do not echo untrusted descriptions or
URLs.

The Sonante EQ editor passes peak/dip, low shelf, and high shelf parameters
through to CamillaDSP. The frontend response preview uses RBJ biquad formulas.
However, the OPRA schema describes Q only as a generic width value and does
not specify a coefficient equation or Q convention. It describes band gain
as gain at the center frequency, while CamillaDSP's public parameter
description does not resolve whether shelf gain is defined at that point or
at its plateau. OPRA calls `parameters.gain_db` an overall adjustment but
does not establish equivalence to Sonante preamp/headroom handling. Therefore
non-zero peak/shelf profiles and non-zero overall gain remain `unverified`;
the adapter does not approximate them or return a preset candidate.

The only currently `compatible` case is a profile made solely of supported
peak/dip and shelf kinds whose band gains and overall gain are zero, with all
parameters within Sonante bounds and no unmapped slope. These filters have an
identity response regardless of Q convention. The adapter returns an
in-memory preview with original band order and exact numeric values, padded
with neutral bands to the editor's ten-band model. Its response is checked
against an independent identity reference (0 dB over the tested frequency
grid). This is not permission to save or activate the preview.

Profiles are `incompatible` when they exceed ten bands, use low-pass,
high-pass, band-pass, or band-stop filters, carry a slope field the editor
cannot represent, or exceed the editor's numeric bounds. No truncation,
rounding, Q recalculation, or filter approximation is performed. Missing
schema-required values and invalid candidate validation also reject
conversion.

The adapter preserves OPRA record/product/vendor IDs and names, author,
details, source URL, the dataset's declared `CC-BY-SA-4.0` label, and an
explicitly absent per-measurement license. The parser currently supplies no
catalog snapshot identifier, so provenance records that as unknown. The
dataset-level declaration is not treated as proof of individual source
rights. The read-only browser fetches the full catalog on first use or explicit
refresh from a fixed HTTPS GitHub raw URL. The query is matched locally and is
not sent to OPRA. Redirects are rejected, requests have bounded timeouts,
response size is capped by the parser limit, and the full catalog must validate
before an atomic write to a private app cache. Its SHA-256 identifies the
snapshot. Search works offline from that cache; network/refresh errors do not
delete or replace it. No catalog is bundled with Sonante or copied into an EQ
preset.

The browser displays vendor, product, profile ID, author, details, source link,
ordered filter parameters, dataset-level license declaration, and compatibility
status. Editor-range compatibility is not represented as mathematical
equivalence. It is deliberately read-only: OPRA profiles are not converted,
saved, or applied until equivalence is validated. Unverified/incompatible profiles are
not converted, saved, graphed as an exact response, or applied. Non-neutral
curves still require confirmation of record-level rights and exact Q, shelf,
and overall-gain semantics before becoming Sonante presets.

Search normalizes case, common Latin diacritics, punctuation, hyphens, and
whitespace, then matches all query tokens across vendor and product names.
Exact model matches rank above manufacturer-only matches and profile-note
matches; ties use profile availability, normalized product name, and stable
product ID. Ranking happens before the bounded result limit. The inspected
official snapshot already names the sought product directly as vendor
`HIFIMAN`, product `Edition XS` (ID `hifiman::edition_xs`) with 17 profiles;
no manual alias is needed. Manufacturer-only results also rank products with
more published profiles first so this model remains visible near the top.

The OPRA guide recommends its HTTP mirror for personal/open-source use and
asks consumers to limit direct GitHub traffic. Sonante does not downgrade to
HTTP; it uses a fixed HTTPS raw GitHub snapshot only on first use or explicit
refresh, then searches the local cache. The snapshot SHA ties results to the
exact catalog bytes used.

References: [OPRA EQ schema](https://github.com/opra-project/OPRA/blob/main/schemas/eq_info.json)
and [CamillaDSP documentation](https://github.com/HEnquist/camilladsp).

Schema references:

- <https://github.com/opra-project/OPRA/blob/main/docs/CONSUMING.md>
- <https://github.com/opra-project/OPRA/blob/main/schemas/vendor_info.json>
- <https://github.com/opra-project/OPRA/blob/main/schemas/product_info.json>
- <https://github.com/opra-project/OPRA/blob/main/schemas/eq_info.json>
