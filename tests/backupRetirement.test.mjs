import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync, existsSync } from "node:fs";

const read = path => readFileSync(new URL(`../${path}`, import.meta.url), "utf8");

test("SNB has no Desktop or Appliance entry and no Tauri IPC commands", () => {
  const pages = read("src/components/SettingsPages.tsx");
  const modal = read("src/components/SettingsModal.tsx");
  const app = read("src/App.tsx");
  const lib = read("src-tauri/src/lib.rs");
  const backup = read("src-tauri/src/portable_backup.rs");
  const commands = ["create_personal_backup", "inspect_personal_backup", "confirm_personal_restore", "take_restore_notice", "acknowledge_restore_notice"];

  assert.doesNotMatch(pages, /settings\.pages\.backup|id:\s*["']backup["']/);
  assert.doesNotMatch(modal, /BackupRestoreSetting/);
  assert.doesNotMatch(app, /take_restore_notice|sonante_backup_restore_notice_v1/);
  for (const command of commands) {
    assert.doesNotMatch(lib, new RegExp(`portable_backup::${command}`));
    assert.doesNotMatch(backup, new RegExp(`#\\[tauri::command\\][\\s\\S]{0,160}fn\\s+${command}\\b`));
    assert.doesNotMatch(backup, new RegExp(`(?:async\\s+)?fn\\s+${command}\\b`));
  }
  assert.equal(existsSync(new URL("../src/components/BackupRestoreSetting.tsx", import.meta.url)), false);
});

test("existing restore journals still recover before startup opens the profile", () => {
  const lib = read("src-tauri/src/lib.rs");
  const backup = read("src-tauri/src/portable_backup.rs");
  assert.match(lib, /portable_backup::startup_restore\(/);
  assert.match(lib, /BACKUP_RESTORE_RECOVERY_REQUIRED/);
  assert.match(backup, /"armed" => \{[\s\S]*?journal\.state = "deferred"/);
  assert.match(backup, /"applying" => \{[\s\S]*?apply_recovery_components/);
  assert.doesNotMatch(backup.slice(backup.indexOf("pub(crate) fn startup_restore"), backup.indexOf("fn read_private_file")), /staged\.snb/);
});
