import { useEffect, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { useTranslation } from 'react-i18next';

interface RemotePower { enabled: boolean; actions: string[] }

/** Off by default. The system says whether it would do it without a password. */
export function RemotePowerPreference() {
  const { t } = useTranslation();
  const [power, setPower] = useState<RemotePower | null>(null);
  const [saving, setSaving] = useState(false);
  const [failed, setFailed] = useState(false);

  useEffect(() => {
    let active = true;
    void invoke<RemotePower>('get_remote_power').then((value) => { if (active) setPower(value); })
      .catch(() => { if (active) setFailed(true); });
    return () => { active = false; };
  }, []);

  const change = async (enabled: boolean) => {
    setSaving(true);
    setFailed(false);
    try { setPower(await invoke<RemotePower>('set_remote_power', { enabled })); } catch { setFailed(true); }
    setSaving(false);
  };

  return (
    <div className="space-y-1">
      <label className="flex items-start gap-2 text-sm">
        <input type="checkbox" checked={power?.enabled ?? false} disabled={!power || saving} onChange={(event) => void change(event.target.checked)} className="mt-1 accent-[var(--theme-control-accent,#E5A00D)]" />
        <span>{t('remote.power')}
          <span className="block text-xs leading-relaxed text-[color:var(--theme-fg-muted,#888888)]">{t('remote.powerHelp')}</span>
        </span>
      </label>
      {power?.enabled && power.actions.length < 2 && <p role="status" className="text-xs leading-relaxed text-[color:var(--theme-fg-warning,#ffcc66)]">{t(power.actions.length ? 'remote.powerPartial' : 'remote.powerUnavailable')}</p>}
      {failed && <p role="alert" className="text-xs text-[color:var(--theme-fg-error,#ff9999)]">{t('remote.powerError')}</p>}
    </div>
  );
}
