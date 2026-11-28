import { invoke } from "@tauri-apps/api/core";

export type UpdateStatus = "update_available" | "up_to_date" | "unavailable" | "disabled" | "not_checked";

export interface UpdateCheckResult {
  status: UpdateStatus;
  installed_version: string;
  latest_version: string | null;
  release_tag: string | null;
  notification_available: boolean;
  checked: boolean;
}

export interface UpdateCheckSettings {
  auto_check_enabled: boolean;
}

export function officialReleaseUrl(tag: string | null | undefined): string | null {
  if (!tag || !/^v?(?:0|[1-9]\d*)\.(?:0|[1-9]\d*)\.(?:0|[1-9]\d*)(?:\+[0-9A-Za-z-]+(?:\.[0-9A-Za-z-]+)*)?$/.test(tag)) return null;
  return `https://github.com/tiagoalam/Sonante/releases/tag/${encodeURIComponent(tag)}`;
}

export const updateCheckerService = {
  getAppVersion: (): Promise<string> => invoke<string>("get_app_version"),
  getSettings: (): Promise<UpdateCheckSettings> => invoke<UpdateCheckSettings>("get_update_check_settings"),
  setEnabled: (enabled: boolean): Promise<UpdateCheckSettings> =>
    invoke<UpdateCheckSettings>("set_update_check_enabled", { enabled }),
  check: (manual: boolean): Promise<UpdateCheckResult> =>
    invoke<UpdateCheckResult>("check_for_updates", { manual }),
  dismiss: (version: string): Promise<boolean> =>
    invoke<boolean>("dismiss_update_version", { version }),
};
