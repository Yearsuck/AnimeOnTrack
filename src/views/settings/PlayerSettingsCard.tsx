import { useEffect, useState } from "react";
import { SettingsRow } from "./SettingsRow";
import { Chip } from "../../components/Chip";
import { listMonitors, getPlayerSettings, setPlayerSettings } from "../../api";
import { useT } from "../../i18n";
import { useSettingSave } from "../../lib/useSettingSave";
import type { MonitorOption, SkipMode } from "../../types";
import type { MessageKey } from "../../i18n";
import { Icon } from "../../components/Icon";

type PlayerPrefs = { monitor: string; fullscreen: boolean; clean: boolean; adblock: boolean; skip: SkipMode; next: SkipMode };

const SKIP_MODES: { mode: SkipMode; label: MessageKey }[] = [
  { mode: "button", label: "settings.playerSkipButton" },
  { mode: "auto", label: "settings.playerSkipAuto" },
  { mode: "off", label: "settings.playerSkipOff" },
];

const NEXT_MODES: { mode: SkipMode; label: MessageKey }[] = [
  { mode: "button", label: "settings.playerNextButton" },
  { mode: "auto", label: "settings.playerNextAuto" },
  { mode: "off", label: "settings.playerNextOff" },
];

/// Player preferences card: select target screen and windowed vs full-screen mode.
export function PlayerSettingsCard() {
  const t = useT();
  const [monitors, setMonitors] = useState<MonitorOption[]>([]);
  const { value: prefs, replace, save, failed, saving } = useSettingSave<PlayerPrefs>({
    monitor: "",
    fullscreen: false,
    clean: true,
    adblock: true,
    skip: "button",
    next: "button",
  });
  const [loading, setLoading] = useState(true);
  const [loadFailed, setLoadFailed] = useState(false);
  const [adsBlocked, setAdsBlocked] = useState(0);

  useEffect(() => {
    Promise.all([listMonitors(), getPlayerSettings()])
      .then(([mons, settings]) => {
        setMonitors(mons);
        setAdsBlocked(settings.ads_blocked);
        replace({
          monitor: settings.monitor ?? "",
          fullscreen: settings.fullscreen,
          clean: settings.clean,
          adblock: settings.adblock,
          skip: settings.skip,
          next: settings.next,
        });
      })
      .catch((err) => {
        console.error("Error loading player settings:", err);
        setLoadFailed(true);
      })
      .finally(() => setLoading(false));
  }, [replace]);

  const update = (patch: Partial<PlayerPrefs>) =>
    save(patch, (n) =>
      setPlayerSettings(n.monitor.trim() === "" ? null : n.monitor, n.fullscreen, n.clean, n.adblock, n.skip, n.next),
    );

  const targetMonitor = prefs.monitor;
  const { fullscreen, clean, adblock } = prefs;
  const handleMonitorChange = (val: string) => update({ monitor: val });
  const handleFullscreenChange = (fs: boolean) => update({ fullscreen: fs });
  const handleCleanChange = (next: boolean) => update({ clean: next });
  const handleAdblockChange = (next: boolean) => update({ adblock: next });
  const disabled = loading || loadFailed || saving;

  return (
    <div className="settings-section">
      <h3 className="settings-section-title">{t("settings.playerHeading")}</h3>
      <p className="settings-section-desc">{t("settings.playerDesc")}</p>
      {(failed || loadFailed) && (
        <p className="settings-error" role="alert">
          {t(loadFailed ? "settings.loadError" : "settings.saveError")}
        </p>
      )}

      <SettingsRow label={t("settings.playerMonitor")} htmlFor="sf-settings-playerMonitor">
        <select
          id="sf-settings-playerMonitor"
          disabled={disabled}
          className="input settings-select"
          value={targetMonitor}
          onChange={(e) => handleMonitorChange(e.target.value)}
        >
          <option value="">{t("settings.playerMonitorDefault")}</option>
          {monitors.map((m) => {
            const label =
              t("settings.playerMonitorOption", {
                index: m.index + 1,
                width: m.width,
                height: m.height,
              }) + (m.is_primary ? t("settings.playerMonitorPrimaryTag") : "");
            return (
              <option key={m.id} value={m.id}>
                {label}
              </option>
            );
          })}
        </select>
      </SettingsRow>

      <SettingsRow label={t("settings.playerMode")} labelId="sf-settings-playerMode">
        <div role="group" aria-labelledby="sf-settings-playerMode" className="row">
          <Chip
            disabled={disabled}
            active={!fullscreen}
            onClick={() => handleFullscreenChange(false)}
          >
            <Icon name="window" /> {t("settings.playerWindowed")}
          </Chip>
          <Chip
            disabled={disabled}
            active={fullscreen}
            onClick={() => handleFullscreenChange(true)}
          >
            <Icon name="fullscreen" /> {t("settings.playerFullscreen")}
          </Chip>
        </div>
      </SettingsRow>

      <SettingsRow label={t("settings.playerClean")} labelId="sf-settings-playerClean" group>
        <p className="settings-section-desc">{t("settings.playerCleanHelp")}</p>
        <div className="row">
          <Chip
            disabled={disabled}
            active={clean}
            aria-pressed={clean}
            onClick={() => handleCleanChange(!clean)}
          >
            {clean && <Icon name="check" />}
            {t("settings.playerClean")}
          </Chip>
        </div>
      </SettingsRow>

      <SettingsRow label={t("settings.playerSkip")} labelId="sf-settings-playerSkip" group>
        <p className="settings-section-desc">{t("settings.playerSkipHelp")}</p>
        <div className="row">
          {SKIP_MODES.map(({ mode, label }) => (
            <Chip
              key={mode}
              disabled={disabled}
              active={prefs.skip === mode}
              aria-pressed={prefs.skip === mode}
              onClick={() => update({ skip: mode })}
            >
              {t(label)}
            </Chip>
          ))}
        </div>
      </SettingsRow>

      <SettingsRow label={t("settings.playerNext")} labelId="sf-settings-playerNext" group>
        <p className="settings-section-desc">{t("settings.playerNextHelp")}</p>
        <div className="row">
          {NEXT_MODES.map(({ mode, label }) => (
            <Chip
              key={mode}
              disabled={disabled}
              active={prefs.next === mode}
              aria-pressed={prefs.next === mode}
              onClick={() => update({ next: mode })}
            >
              {t(label)}
            </Chip>
          ))}
        </div>
      </SettingsRow>

      <SettingsRow label={t("settings.playerAdblock")} labelId="sf-settings-playerAdblock" group>
        <p className="settings-section-desc">{t("settings.playerAdblockHelp")}</p>
        <div className="row">
          <Chip
            disabled={disabled}
            active={adblock}
            aria-pressed={adblock}
            onClick={() => handleAdblockChange(!adblock)}
          >
            {adblock && <Icon name="check" />}
            {t("settings.playerAdblock")}
          </Chip>
          {adsBlocked > 0 && (
            <span className="muted text-sm">{t("settings.playerAdsBlocked", { count: adsBlocked })}</span>
          )}
        </div>
      </SettingsRow>
    </div>
  );
}
