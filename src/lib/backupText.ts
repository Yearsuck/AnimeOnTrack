import { LOCALE_BY_LANG } from "./formatNumber";

/** The backup stores its date as RFC 3339 in UTC: shown in the reader's own time and format. */
export function formatBackupTime(iso: string, lang: keyof typeof LOCALE_BY_LANG): string {
  const date = new Date(iso);
  return Number.isNaN(date.getTime()) ? iso : date.toLocaleString(LOCALE_BY_LANG[lang]);
}

/** One message per action: a failed restore did not "fail to make the backup". */
export const BACKUP_ERROR_KEY = {
  status: "settings.backupStatusError",
  credentials: "settings.backupCredentialsError",
  connect: "settings.backupConnectError",
  disconnect: "settings.backupDisconnectError",
  backup: "settings.backupError",
  restore: "settings.backupRestoreError",
} as const;
