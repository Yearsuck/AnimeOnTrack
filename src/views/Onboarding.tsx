import { useEffect, useState } from "react";
import { listSites, scanAiring, setActiveSite } from "../api";
import { useT } from "../i18n";
import { BusyLabel } from "../components/BusyLabel";
import { openFirst } from "../lib/firstScan";
import { otherSiteError } from "../lib/onboardingError";
import type { SiteSummary } from "../types";

/** Tried in order until one answers, so a site that is down does not stop the first run. */
const BY_LANGUAGE = {
  spanish: ["animeytx", "tioanime", "animeflv", "jkanime"],
  english: ["gogoanime", "aniwaves"],
} as const;

export function Onboarding({ onDone }: { onDone: () => void }) {
  const t = useT();
  const [sites, setSites] = useState<SiteSummary[]>([]);
  const [siteId, setSiteId] = useState("");
  const [url, setUrl] = useState("");
  const [trying, setTrying] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const busy = trying !== null;

  useEffect(() => {
    listSites()
      .then((all) => {
        setSites(all);
        setSiteId(all[0]?.id ?? "");
        setUrl(all[0]?.default_base_url ?? "");
      })
      .catch((e) => console.error("listSites failed", e));
  }, []);

  async function scan(site: SiteSummary, address: string, hasFallback = false) {
    setTrying(site.name);
    await setActiveSite(site.id);
    await scanAiring(address, hasFallback);
  }

  async function pick(language: keyof typeof BY_LANGUAGE) {
    setError(null);
    const candidates = BY_LANGUAGE[language].flatMap((id) => sites.find((s) => s.id === id) ?? []);
    const opened = await openFirst(candidates, (site, hasFallback) =>
      scan(site, site.default_base_url, hasFallback)
    );
    setTrying(null);
    if (opened) onDone();
    else setError(t("onboarding.allFailed"));
  }

  async function submit() {
    const site = sites.find((s) => s.id === siteId);
    if (!site || busy) return;
    setError(null);
    try {
      await scan(site, url.trim());
      onDone();
    } catch (e) {
      setError(otherSiteError(e, t));
    } finally {
      setTrying(null);
    }
  }

  return (
    <div className="onboard">
      <div className="brand onboard-brand">
        <img className="brand-logo" src="/app-icon.png" alt="" width={32} height={32} />
        AnimeOnTrack
      </div>
      <h1>{t("onboarding.title")}</h1>
      <p>{t("onboarding.subtitle")}</p>
      <div className="onboard-choices">
        <button className="btn btn-primary" disabled={busy || !sites.length} onClick={() => void pick("spanish")}>
          {t("onboarding.spanish")}
        </button>
        <button className="btn btn-primary" disabled={busy || !sites.length} onClick={() => void pick("english")}>
          {t("onboarding.english")}
        </button>
      </div>
      <p className="muted onboard-note" role="status">
        {trying && t("onboarding.trying", { site: trying })}
      </p>
      {error && <p className="onboard-error">{error}</p>}
      <details className="onboard-other">
        <summary>{t("onboarding.other")}</summary>
        <div className="onboard-form">
          <select
            className="input"
            aria-label={t("onboarding.site")}
            value={siteId}
            disabled={busy}
            onChange={(e) => {
              setSiteId(e.target.value);
              setUrl(sites.find((s) => s.id === e.target.value)?.default_base_url ?? "");
            }}
          >
            {sites.map((s) => (
              <option key={s.id} value={s.id}>
                {s.name}
              </option>
            ))}
          </select>
          <input
            className="input"
            type="url"
            aria-label={t("onboarding.address")}
            value={url}
            disabled={busy}
            onChange={(e) => setUrl(e.target.value)}
            onKeyDown={(e) => e.key === "Enter" && void submit()}
          />
          <button className="btn" disabled={busy || !url.trim()} aria-busy={busy} onClick={() => void submit()}>
            <BusyLabel busy={busy} idle={t("common.scan")} busyText={t("common.scanning")} />
          </button>
        </div>
      </details>
    </div>
  );
}
