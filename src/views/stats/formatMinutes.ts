import type { useT } from "../../i18n";

export function formatMinutes(t: ReturnType<typeof useT>, rawMinutes: number): string {
  const minutes = Number.isFinite(rawMinutes) && rawMinutes > 0 ? Math.round(rawMinutes) : 0;
  // Pick the unit from the rounded values so 59.6 min reads "1 h", not "60 min",
  // and 2879 min reads like 2880 ("2 d 0 h"), not "48 h".
  if (minutes < 60) {
    return t("stats.minutesUnit", { minutes });
  }
  const totalHours = Math.round(minutes / 60);
  if (totalHours >= 48) {
    return t("stats.daysUnit", {
      days: Math.floor(totalHours / 24),
      hours: totalHours % 24,
    });
  }
  return t("stats.hoursUnit", { hours: totalHours });
}
