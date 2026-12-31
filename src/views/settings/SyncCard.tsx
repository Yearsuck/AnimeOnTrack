import { useCallback, useEffect, useState } from "react";
import { PairPanel } from "./PairPanel";
import { SettingsRow } from "./SettingsRow";
import { Chip } from "../../components/Chip";
import { setSyncTransport, syncNow, syncStatus } from "../../api";
import { useT } from "../../i18n";
import { pairingReason } from "../../lib/pairing";
import { driveAvailable } from "../../lib/platform";
import type { SyncStatus, SyncTransport } from "../../types";

export function SyncCard() {
  const t = useT();
  const [status, setStatus] = useState<SyncStatus | null>(null);
  const [selectedTransport, setSelectedTransport] = useState<SyncTransport | null>(null);
  const [folderInput, setFolderInput] = useState("");
  const [savingFolder, setSavingFolder] = useState(false);
  const [syncing, setSyncing] = useState(false);
  const [changing, setChanging] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const load = useCallback(() => {
    syncStatus()
      .then((s) => {
        setStatus(s);
        setFolderInput(s.folder ?? "");
        setError(null);
      })
      .catch((e) => {
        console.error("syncStatus failed", e);
        setError(String(e));
      });
  }, []);
  useEffect(load, [load]);

  const readAgain = useCallback(() => {
    setSelectedTransport(null);
    void syncStatus().then(setStatus).catch(() => {});
  }, []);

  // Paired devices sync by themselves, also while this is on screen.
  const paired = status?.transport === "pair";
  useEffect(() => {
    if (!paired) return;
    const timer = setInterval(() => void syncStatus().then(setStatus).catch(() => {}), 10_000);
    return () => clearInterval(timer);
  }, [paired]);

  if (!status) {
    if (error === null) return null;
    return (
      <div className="settings-section">
        <h3 className="settings-section-title">{t("settings.syncHeading")}</h3>
        <p className="settings-error" role="alert">
          {t("settings.loadError")}
        </p>
        <div className="row">
          <button type="button" className="btn" onClick={load}>
            {t("common.retry")}
          </button>
        </div>
      </div>
    );
  }

  const currentTransport = selectedTransport ?? status.transport;

  // It waits for a sync that is running: a second choice meanwhile could end up before this one.
  const handleSelectTransport = async (transport: SyncTransport) => {
    setChanging(true);
    try {
      await selectTransport(transport);
    } finally {
      setChanging(false);
    }
  };

  const selectTransport = async (transport: SyncTransport) => {
    setError(null);
    if (transport === "folder") {
      setSelectedTransport("folder");
      if (status.folder) {
        try {
          const res = await setSyncTransport("folder", status.folder);
          setStatus(res);
          setSelectedTransport(null);
        } catch (e) {
          setError(String(e));
        }
      }
      return;
    }

    // Before there is another device it only opens the panel to add one.
    if (transport === "pair") {
      setSelectedTransport("pair");
      try {
        setStatus(await setSyncTransport("pair", status.folder));
        setSelectedTransport(null);
      } catch (e) {
        if (!pairingReason(e)) setError(String(e));
      }
      return;
    }

    setSelectedTransport(transport);
    try {
      const res = await setSyncTransport(transport, status.folder);
      setStatus(res);
      setSelectedTransport(null);
    } catch (e) {
      setError(String(e));
      setSelectedTransport(null);
    }
  };

  const handleSaveFolder = async () => {
    setSavingFolder(true);
    setError(null);
    try {
      const res = await setSyncTransport("folder", folderInput.trim());
      setStatus(res);
      setSelectedTransport(null);
    } catch (e) {
      setError(String(e));
    } finally {
      setSavingFolder(false);
    }
  };

  const handleSyncNow = async () => {
    setSyncing(true);
    setError(null);
    try {
      const report = await syncNow();
      const updated = await syncStatus().catch(() => ({
        ...status,
        last_at: report.at,
        last_report: report,
        last_error: null,
        running: false,
      }));
      setStatus(updated);
    } catch (e) {
      setError(String(e));
      void syncStatus().then(setStatus).catch(() => {});
    } finally {
      setSyncing(false);
    }
  };

  const inWords = (e: string) => {
    const reason = pairingReason(e);
    return reason ? t(reason) : null;
  };
  const isBusy = changing || syncing || status.running;
  const canSync = status.transport !== "off" && !isBusy;
  const lastSyncDate = status.last_at ? new Date(status.last_at * 1000).toLocaleString() : null;

  return (
    <div className="settings-section">
      <h3 className="settings-section-title">{t("settings.syncHeading")}</h3>
      <p className="settings-section-desc">{t("settings.syncDesc")}</p>

      <SettingsRow label={t("settings.syncTransportLabel")} labelId="sf-settings-syncTransportLabel">
        <div role="group" aria-labelledby="sf-settings-syncTransportLabel" className="row">
          <Chip
            active={currentTransport === "off"}
            disabled={isBusy}
            onClick={() => handleSelectTransport("off")}
          >
            {t("settings.syncTransportOff")}
          </Chip>
          <Chip
            active={currentTransport === "pair"}
            disabled={isBusy}
            onClick={() => handleSelectTransport("pair")}
          >
            {t("settings.syncTransportPair")}
          </Chip>
          <Chip
            active={currentTransport === "folder"}
            disabled={isBusy}
            onClick={() => handleSelectTransport("folder")}
          >
            {t("settings.syncTransportFolder")}
          </Chip>
          {driveAvailable() && (
            <Chip
              active={currentTransport === "drive"}
              disabled={isBusy || !status.drive_connected}
              onClick={() => handleSelectTransport("drive")}
            >
              {t("settings.syncTransportDrive")}
            </Chip>
          )}
        </div>
        {driveAvailable() && !status.drive_connected && currentTransport !== "pair" && (
          <p className="muted text-sm">{t("settings.syncDriveNotConnected")}</p>
        )}
      </SettingsRow>

      {currentTransport === "pair" && (
        <PairPanel onChange={readAgain} onJoined={() => { readAgain(); void handleSyncNow(); }} />
      )}

      {currentTransport === "folder" && (
        <SettingsRow label={t("settings.syncFolderLabel")} labelId="sf-settings-syncFolderLabel">
          <div role="group" aria-labelledby="sf-settings-syncFolderLabel" className="row settings-cred-row">
            <input
              className="input settings-url-input"
              value={folderInput}
              onChange={(e) => setFolderInput(e.target.value)}
              placeholder={t("settings.syncFolderPlaceholder")}
              aria-label={t("settings.syncFolderLabel")}
              spellCheck={false}
              autoComplete="off"
            />
            <button
              className="btn btn-primary"
              disabled={savingFolder || !folderInput.trim()}
              onClick={handleSaveFolder}
            >
              {savingFolder ? t("common.saving") : t("settings.syncFolderSave")}
            </button>
          </div>
          <p className="muted text-sm">{t("settings.syncFolderHint")}</p>
        </SettingsRow>
      )}

      <div className="row">
        <button
          className="btn btn-primary"
          disabled={!canSync}
          onClick={handleSyncNow}
        >
          {isBusy ? t("settings.syncWorking") : t("settings.syncNow")}
        </button>
      </div>

      <p className="muted text-sm">
        {lastSyncDate ? t("settings.syncLast", { when: lastSyncDate }) : t("settings.syncNever")}
        {status.last_report
          ? ` · ${t("settings.syncReportSummary", {
              local: status.last_report.local_changes,
              remote: status.last_report.remote_changes,
            })}`
          : ""}
      </p>

      {status.last_error && (
        <p className="muted text-sm text-danger">
          {inWords(status.last_error) ?? t("settings.syncLastError", { error: status.last_error })}
        </p>
      )}

      <p className="muted text-xs">
        {t("settings.syncDeviceId", { id: status.device_id })}
      </p>

      {error && (
        <p className="muted text-sm text-danger">
          {inWords(error) ?? t("settings.syncError", { msg: error })}
        </p>
      )}
    </div>
  );
}
