import { useEffect, useRef, useState } from "react";
import { addTitles, listSites, prepareCatalog, scanAiring, setActiveSite, type LibraryImportReport } from "../api";
import { useT } from "../i18n";
import { BusyLabel } from "../components/BusyLabel";
import { openFirst } from "../lib/firstScan";
import { otherSiteError } from "../lib/onboardingError";
import type { ListTitle } from "../api";
import type { SiteSummary } from "../types";
import { Starter } from "./Starter";

/** Tried in order until one answers, so a site that is down does not stop the first run. */
const BY_LANGUAGE = {
  spanish: ["animeytx", "tioanime", "animeflv", "jkanime"],
  english: ["gogoanime", "aniwaves"],
} as const;

/** What the user already watches decides the screen they land on. */
export interface OnboardingResult {
  /** Something of what they added is being watched: its episodes are on the way. */
  watching: boolean;
  /** What came of saving, when there was something to save. */
  report: LibraryImportReport | null;
}

export function Onboarding({ onDone }: { onDone: (result: OnboardingResult) => void }) {
  const t = useT();
  const [sites, setSites] = useState<SiteSummary[]>([]);
  const [siteId, setSiteId] = useState("");
  const [url, setUrl] = useState("");
  const [trying, setTrying] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  // The site opens behind the next question: resolves to whether one did.
  const opening = useRef<Promise<boolean>>(Promise.resolve(false));
  const lastTry = useRef<(() => Promise<boolean>) | null>(null);
  // "language" with the starter still mounted, hidden: what was marked in it is kept.
  const [step, setStep] = useState<"language" | "starter">("language");
  const [started, setStarted] = useState(false);
  const [failed, setFailed] = useState<string | null>(null);
  const busy = trying !== null;

  useEffect(() => {
    // The next screen searches in it.
    void prepareCatalog().catch((e) => console.error("prepareCatalog failed", e));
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

  /** Goes on to the next question while the site opens. */
  function open(run: () => Promise<boolean>) {
    setError(null);
    setFailed(null);
    setStarted(true);
    setStep("starter");
    lastTry.current = run;
    opening.current = run().finally(() => setTrying(null));
    void opening.current.then((ok) => !ok && setFailed(t("starter.scanFailed")));
  }

  function pick(language: keyof typeof BY_LANGUAGE) {
    const candidates = BY_LANGUAGE[language].flatMap((id) => sites.find((s) => s.id === id) ?? []);
    open(async () => {
      const opened = await openFirst(candidates, (site, hasFallback) =>
        scan(site, site.default_base_url, hasFallback)
      );
      if (!opened) setError(t("onboarding.allFailed"));
      return opened;
    });
  }

  function submit() {
    const site = sites.find((s) => s.id === siteId);
    if (!site || busy) return;
    open(async () => {
      try {
        await scan(site, url.trim());
        return true;
      } catch (e) {
        setError(otherSiteError(e, t));
        return false;
      }
    });
  }

  async function finish(titles: ListTitle[]) {
    // Nothing can be saved without a site. When the first try failed, the press is another try.
    if (failed && lastTry.current && !(await opening.current)) open(lastTry.current);
    if (!(await opening.current)) return;
    try {
      const report = titles.length > 0 ? await addTitles(titles) : null;
      onDone({ watching: titles.some((a) => a.followed && !a.watch_status), report });
    } catch (e) {
      setFailed(t("starter.saveFailed", { detail: String(e) }));
    }
  }

  const starter = started && (
    <div className="starter-onboard" hidden={step !== "starter"}>
      <Starter
        onSave={finish}
        onSkip={() => finish([])}
        waitingFor={trying && t("onboarding.trying", { site: trying })}
        error={failed ? { message: failed, actionLabel: t("starter.chooseSite"), onAction: () => setStep("language") } : null}
      />
    </div>
  );
  return (
    <>
      {starter}
      <div className="onboard" hidden={step !== "language"}>
        <div className="brand onboard-brand">
          <img className="brand-logo" src="/app-icon.png" alt="" width={32} height={32} />
          AnimeOnTrack
        </div>
        <h1>{t("onboarding.title")}</h1>
        <p>{t("onboarding.subtitle")}</p>
        <div className="onboard-choices">
          <button className="btn btn-primary" disabled={busy || !sites.length} onClick={() => pick("spanish")}>
            {t("onboarding.spanish")}
          </button>
          <button className="btn btn-primary" disabled={busy || !sites.length} onClick={() => pick("english")}>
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
              onKeyDown={(e) => e.key === "Enter" && submit()}
            />
            <button className="btn" disabled={busy || !url.trim()} aria-busy={busy} onClick={() => submit()}>
              <BusyLabel busy={busy} idle={t("common.scan")} busyText={t("common.scanning")} />
            </button>
          </div>
        </details>
      </div>
    </>
  );
}
