import React from "react";
import { useTranslation } from "react-i18next";
import { CREDIT_FIELDS, creditNames, type CreditField, type RecordCredit } from "../utils/recordCredits";

/** A record with a whole orchestra would push the tracks off the screen. */
const SHOWN = 6;

/** The back of the record: only what its files say, and only the fields this screen offers. */
export function RecordSleeve({ credit, fields, year, onOpen }: {
  credit: RecordCredit; fields: ReadonlySet<CreditField | "original_year">; year: string | null;
  onOpen: (field: CreditField, name: string) => void;
}) {
  const { t } = useTranslation();
  const rows = CREDIT_FIELDS.filter(field => fields.has(field)).map(field => ({ field, names: creditNames(credit, field) })).filter(row => row.names.length > 0);
  // The same year as the one already written under the title says nothing new.
  const original = fields.has("original_year") && credit.original_year && String(credit.original_year) !== year?.slice(0, 4) ? credit.original_year : null;
  if (!rows.length && !original) return null;
  return <div data-record-sleeve className="space-y-0.5 text-xs text-[color:var(--theme-fg-secondary,#CCCCCC)]">
    {original && <p>{t("recordSleeve.original_year")}: {original}</p>}
    {rows.map(({ field, names }) => <p key={field}>
      {t(`recordSleeve.${field}`)}: {names.slice(0, SHOWN).map(({ name, roles }, index) => <React.Fragment key={name}>{index > 0 && ", "}<button type="button"
        onClick={() => onOpen(field, name)} title={t("recordSleeve.albums", { name })}
        className="cursor-pointer text-left transition-colors hover:text-[color:var(--theme-fg-accent,#E5A00D)]">{name}</button>{roles.length > 0 && <span className="text-[color:var(--theme-fg-muted,#777777)]"> ({roles.join(", ")})</span>}</React.Fragment>)}
      {names.length > SHOWN && ` ${t("recordSleeve.more", { count: names.length - SHOWN })}`}
    </p>)}
  </div>;
}
