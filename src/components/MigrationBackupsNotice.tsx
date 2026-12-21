import React, { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { sqliteLibrary, type MigrationBackups } from "../services/sqliteLibrary";
import { formatBackupSize } from "../utils/migrationBackups";
import { logError } from "../utils/frontendDiagnostics";

/** Read-only notice about the backups made before a catalog update. */
export const MigrationBackupsNotice: React.FC = () => {
  const [backups, setBackups] = useState<MigrationBackups | null>(null);
  useEffect(() => {
    let current = true;
    sqliteLibrary.migrationBackups()
      .then(result => { if (current) setBackups(result); })
      .catch(error => logError("sqlite-library.migration-backups", error));
    return () => { current = false; };
  }, []);
  if (!backups || backups.count === 0) return null;
  return <MigrationBackupsPanel backups={backups} />;
};

export const MigrationBackupsPanel: React.FC<{ backups: MigrationBackups }> = ({ backups }) => {
  const { t } = useTranslation();
  return <div role="note" data-migration-backups className="space-y-1 rounded-lg border border-[color:var(--theme-border-soft,#2B2B2B)] bg-[var(--theme-surface-base,#121212)] p-2.5 text-[11px] text-[color:var(--theme-fg-secondary,#999)]">
    <p className="font-semibold text-[color:var(--theme-fg-primary,#fff)]">{t("sqliteLibrary.backups.title", { count: backups.count })}</p>
    <p>{t("sqliteLibrary.backups.summary", { count: backups.count, size: formatBackupSize(backups.totalBytes) })}</p>
    <p className="break-all" title={backups.folder}>{t("sqliteLibrary.backups.folder")}: <code>{backups.folder}</code></p>
    <p>{t("sqliteLibrary.backups.policy")}</p>
    {backups.beyondKept > 0 && <p>{t("sqliteLibrary.backups.beyond", { count: backups.beyondKept })}</p>}
  </div>;
};
