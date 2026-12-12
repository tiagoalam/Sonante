import { useTranslation } from 'react-i18next';
export function BetaBadge() {
  const { t } = useTranslation();
  return <span className="inline-flex shrink-0 items-center rounded-md border border-[color:var(--theme-border-accent,#E5A00D)] px-1.5 py-0.5 text-[10px] font-semibold tracking-wide text-[color:var(--theme-fg-accent,#E5A00D)]">{t('experimental.beta')}</span>;
}
export function ExperimentalNotice() {
  const { t } = useTranslation();
  return <p className="mt-3 max-w-3xl text-xs leading-relaxed text-[color:var(--theme-fg-muted,#999)]">{t('experimental.notice')}</p>;
}
