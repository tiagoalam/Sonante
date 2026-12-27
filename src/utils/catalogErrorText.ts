import type { TFunction } from "i18next";

// The catalog crate and the initial-index worker report these conditions in
// English or as codes. Only the condition is recognised here; the text shown
// is the translated one, never the raw message.
export type CatalogErrorText = { key: string; values?: Record<string, number | string> };

export function catalogErrorText(raw: string): CatalogErrorText | null {
  const message = String(raw);
  if (/^SQLITE_SOURCE_NOW_EMPTY_DECLINED\b/.test(message)) return { key: "sqliteLibrary.errors.nowEmptyKept" };
  if (/^SQLITE_WIZARD_INDEX_BUSY\b/.test(message)) return { key: "sqliteLibrary.errors.indexBusy" };
  if (/^SQLITE_WIZARD_SOURCE_PENDING\b/.test(message)) return { key: "sqliteLibrary.errors.sourcePending" };
  // A new folder that contains, is inside, or equals an existing source. The catalog sends the
  // code and the existing source name; the other codes come from the wizard paths and carry no name.
  const overlap = /^SQLITE_SOURCE_OVERLAP(?::\s*(.*))?$/.exec(message);
  if (overlap) {
    const name = (overlap[1] ?? "").trim();
    return name ? { key: "sqliteLibrary.errors.sourceOverlap", values: { name } } : { key: "sqliteLibrary.errors.sourceOverlapNoName" };
  }
  if (/^(SQLITE_WIZARD_SOURCE_OVERLAP|LOCAL_SOURCE_NEW_OVERLAP|SQLITE_WIZARD_SOURCE_DUPLICATE)\b/.test(message)
    || /^overlapping source roots are not supported/.test(message)) {
    return { key: "sqliteLibrary.errors.sourceOverlapNoName" };
  }
  if (/^FIRST_RUN_EXISTING_LIBRARY_REQUIRES_REVIEW\b/.test(message)) return { key: "sqliteLibrary.errors.existingLibrary" };
  if (/unsupported future catalog schema version \d+/.test(message)) return { key: "sqliteLibrary.errors.catalogNewer" };
  const space = /not enough free disk space to back up the music catalog.*?(\d+) MiB are needed.*?(\d+) MiB are free/.exec(message);
  if (space) {
    const needed = Number(space[1]);
    const free = Number(space[2]);
    return { key: "sqliteLibrary.errors.catalogSpace", values: { needed, free, missing: Math.max(needed - free, 1) } };
  }
  const detail = untranslatedDetail(message);
  return detail ? { key: "sqliteLibrary.errors.generic", values: { code: detail } } : null;
}

// Catalog messages and codes that have no sentence of their own. They become one generic
// translated sentence with a short technical code, never the raw text or a byte list.
const SHORT_CODES: Array<[RegExp, string]> = [
  [/^source (root )?is not a directory/, "SOURCE_NOT_A_DIRECTORY"],
  [/^source root changed during verification/, "SOURCE_ROOT_CHANGED"],
  [/^source identity changed/, "SOURCE_IDENTITY_CHANGED"],
  [/^source (already )?has a tag edit requiring reconciliation|^source requires (explicit )?reconciliation/, "SOURCE_RECONCILIATION_REQUIRED"],
  [/^source tag edit state changed/, "SOURCE_RECONCILIATION_REQUIRED"],
  [/^stale verification discarded: source was removed/, "SQLITE_SOURCE_REMOVED"],
  [/^cannot resolve source/, "SOURCE_UNAVAILABLE"],
  [/^(SQLITE_SOURCE_REMOVED|SQLITE_CATALOG_CORRUPT|SQLITE_CATALOG_PARENT_UNAVAILABLE|SOURCE_TAG_EDIT_REQUIRES_RECONCILIATION|SQLITE_LEGACY_SOURCE_[A-Z_]+)\b/, ""],
];
const BYTE_LIST = /\[(?:[0-9a-f]{2}, ?){3,}/i;

function untranslatedDetail(message: string): string | null {
  for (const [pattern, code] of SHORT_CODES) {
    const match = pattern.exec(message);
    if (match) return code || match[1];
  }
  // Anything else that is long or carries a byte list is not fit to show.
  if (BYTE_LIST.test(message) || message.length > 120) return "SQLITE_OPERATION_FAILED";
  return null;
}

// `short` is for the one-line activity strip; the full sentence stays the tooltip.
export function localizedSqliteError(t: TFunction, raw: string | undefined, short = false): string | undefined {
  if (raw === undefined) return undefined;
  const text = catalogErrorText(raw);
  return text ? String(t(short ? `${text.key}Short` : text.key, text.values)) : raw;
}
