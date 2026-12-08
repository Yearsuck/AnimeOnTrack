import { useEffect, useState } from "react";
import { getAllowMeteredData, setAllowMeteredData } from "../../api";
import { useT } from "../../i18n";
import { Chip } from "../../components/Chip";
import { SettingsRow } from "./SettingsRow";

export function MobileDataSettingsCard() {
  const t = useT();
  const [allowed, setAllowed] = useState(false);
  const [loaded, setLoaded] = useState(false);
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<"load" | "save" | null>(null);

  useEffect(() => {
    let cancelled = false;
    getAllowMeteredData()
      .then((value) => {
        if (!cancelled) setAllowed(value);
      })
      .catch(() => {
        if (!cancelled) setError("load");
      })
      .finally(() => {
        if (!cancelled) setLoaded(true);
      });
    return () => {
      cancelled = true;
    };
  }, []);

  const update = async (value: boolean) => {
    const previous = allowed;
    setAllowed(value);
    setSaving(true);
    setError(null);
    try {
      await setAllowMeteredData(value);
    } catch {
      setAllowed(previous);
      setError("save");
    } finally {
      setSaving(false);
    }
  };

  return (
    <div className="settings-section">
      <h3 className="settings-section-title">{t("settings.mobileDataHeading")}</h3>
      <SettingsRow label={t("settings.allowMeteredData")} labelId="settings-allowMeteredData" group>
        <div className="row">
          {[true, false].map((value) => (
            <Chip
              key={String(value)}
              active={allowed === value}
              aria-pressed={allowed === value}
              disabled={!loaded || saving || error === "load"}
              onClick={() => update(value)}
            >
              {t(value ? "storage.autoDeleteOn" : "storage.autoDeleteOff")}
            </Chip>
          ))}
        </div>
        <p className="settings-field-hint">{t("settings.allowMeteredDataHelp")}</p>
        {error && (
          <p className="settings-error" role="alert">
            {t(error === "load" ? "settings.loadError" : "settings.saveError")}
          </p>
        )}
      </SettingsRow>
    </div>
  );
}
