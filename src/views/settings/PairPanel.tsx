import { useCallback, useEffect, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { pairHideCode, pairJoin, pairRemove, pairShowCode, pairStatus } from "../../api";
import { ConfirmButton } from "../../components/ConfirmButton";
import { useT } from "../../i18n";
import { codeDigits, pairingReason, spacedCode } from "../../lib/pairing";
import { showDesktopOnlySettings } from "../../lib/platform";
import type { PairStatus } from "../../types";

/** Joining two devices with a code. `onChange` runs when a device comes or goes; `onJoined`, when this one has typed the code. */
export function PairPanel({ onChange, onJoined }: { onChange: () => void; onJoined: () => void }) {
  const t = useT();
  const [status, setStatus] = useState<PairStatus | null>(null);
  const [typing, setTyping] = useState(false);
  const [code, setCode] = useState("");
  const [address, setAddress] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const say = useCallback(
    (e: unknown) => {
      const reason = pairingReason(e);
      setError(reason ? t(reason) : t("pair.failed", { msg: String(e) }));
    },
    [t],
  );

  const read = useCallback(() => void pairStatus().then(setStatus).catch(say), [say]);

  // Who is connected changes by itself, and so does the code when its time is over.
  useEffect(() => {
    read();
    const timer = setInterval(read, 10_000);
    const unlisten = listen("pair-changed", () => {
      read();
      onChange();
    });
    return () => {
      clearInterval(timer);
      void unlisten.then((stop) => stop());
    };
  }, [read, onChange]);

  const run = async (action: () => Promise<PairStatus>, then?: () => void) => {
    setBusy(true);
    setError(null);
    try {
      setStatus(await action());
      then?.();
    } catch (e) {
      say(e);
    } finally {
      setBusy(false);
    }
  };

  if (!status) return error ? <p className="muted text-sm text-danger">{error}</p> : null;

  const join = () =>
    void run(
      () => pairJoin(code, address.trim() || null),
      () => {
        setTyping(false);
        setCode("");
        setAddress("");
        onJoined();
      },
    );

  const canShow = status.role !== "client" && showDesktopOnlySettings();

  return (
    <div className="pair-panel">
      {status.devices.length > 0 && (
        <ul className="pair-devices">
          {status.devices.map((device) => (
            <li key={device.id} className="pair-device">
              <span className="pair-device-name">{device.name}</span>
              <span className={`text-sm ${device.online ? "pair-online" : "muted"}`}>
                {device.online ? t("pair.online") : t("pair.away")}
              </span>
              <ConfirmButton
                className="btn btn-sm btn-ghost"
                disabled={busy}
                onConfirm={() => void run(() => pairRemove(device.id), onChange)}
                label={t("pair.remove")}
                question={t("pair.removeConfirm")}
              />
            </li>
          ))}
        </ul>
      )}

      {status.code ? (
        <div className="pair-code-box">
          <p className="pair-code" aria-label={status.code.code.split("").join(" ")}>
            {spacedCode(status.code.code)}
          </p>
          <p className="muted text-sm">{t("pair.codeHint")}</p>
          <p className="muted text-sm">
            {t("pair.codeLeft", { count: Math.max(1, Math.ceil(status.code.seconds_left / 60)) })}
            {status.code.address ? ` ${t("pair.codeAddress", { address: status.code.address })}` : ""}
          </p>
          <button className="btn" disabled={busy} onClick={() => void run(pairHideCode)}>
            {t("common.cancel")}
          </button>
        </div>
      ) : typing ? (
        <form
          onSubmit={(e) => {
            e.preventDefault();
            join();
          }}
        >
          <div className="row">
            <input
              className="input pair-code-input"
              value={spacedCode(code)}
              onChange={(e) => setCode(codeDigits(e.target.value))}
              placeholder="000 000"
              aria-label={t("pair.codeLabel")}
              inputMode="numeric"
              autoComplete="off"
              autoFocus
            />
            <button className="btn btn-primary" type="submit" disabled={busy || code.length < 6}>
              {busy ? t("pair.joining") : t("pair.join")}
            </button>
            <button className="btn" type="button" disabled={busy} onClick={() => setTyping(false)}>
              {t("common.cancel")}
            </button>
          </div>
          <details className="settings-details">
            <summary className="settings-details-summary">{t("pair.addressTitle")}</summary>
            <div className="settings-details-body">
              <p className="muted text-sm">{t("pair.addressHint")}</p>
              <input
                className="input"
                value={address}
                onChange={(e) => setAddress(e.target.value)}
                placeholder="192.168.1.20"
                aria-label={t("pair.addressLabel")}
                spellCheck={false}
                autoComplete="off"
              />
            </div>
          </details>
        </form>
      ) : (
        <>
          {status.role === "none" && <p className="muted text-sm">{canShow ? t("pair.intro") : t("pair.introPhone")}</p>}
          <div className="row">
            {canShow && (
              <button className={status.role === "host" ? "btn" : "btn btn-primary"} disabled={busy} onClick={() => void run(pairShowCode)}>
                {status.role === "host" ? t("pair.another") : t("pair.show")}
              </button>
            )}
            {status.role === "none" && (
              <button className="btn" disabled={busy} onClick={() => { setError(null); setTyping(true); }}>
                {t("pair.type")}
              </button>
            )}
          </div>
        </>
      )}

      {error && <p className="muted text-sm text-danger" role="alert">{error}</p>}
      {status.role !== "none" && <p className="muted text-sm">{t("pair.when")}</p>}
    </div>
  );
}
