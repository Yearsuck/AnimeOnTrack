import { useCallback, useEffect, useMemo, useRef, useState, type ClipboardEvent, type FormEvent } from "react";
import {
  fetchUserList,
  matchTitles,
  prepareCatalog,
  readMalExport,
  starterSagas,
  type ListService,
  type ListTitle,
  type StarterEra,
  type StarterSaga,
} from "../api";
import { BusyLabel } from "../components/BusyLabel";
import { CoverImage } from "../components/PosterCard";
import { PosterGridSkeleton } from "../components/Skeletons";
import { useT } from "../i18n";
import { initials, resolveCoverUrl, useCoverFailure } from "../lib/posterFallback";
import {
  countTitles,
  isMine,
  movePick,
  readListFile,
  titlesOf,
  togglePick,
  type Pick,
  type Picks,
  type StarterMode,
} from "../lib/starter";
import { Icon } from "../components/Icon";
import "../styles/starter.css";

const MODES: StarterMode[] = ["seen", "watching", "want"];
const ERAS: StarterEra[] = ["all", "y2020", "y2010", "y2000", "older", "movies"];
const SERVICES: { id: ListService; label: string }[] = [
  { id: "anilist", label: "AniList" },
  { id: "mal", label: "MyAnimeList" },
];
/** What the backend sends at a time. */
const PAGE = 60;
const SEARCH_DELAY_MS = 120;

function SagaCard({
  saga,
  pick,
  onToggle,
  onMove,
}: {
  saga: StarterSaga;
  pick: Pick | undefined;
  onToggle: (saga: StarterSaga) => void;
  onMove: (id: number, by: 1 | -1) => void;
}) {
  const t = useT();
  const src = resolveCoverUrl(saga.cover_url);
  const [failed, markFailed] = useCoverFailure(saga.cover_url);
  const mine = isMine(saga);
  const total = saga.entries.length;
  const years = saga.entries.map((e) => e.year).filter((y) => y !== null);
  return (
    <div className="starter-card" data-mode={pick?.mode} data-mine={mine ? "" : undefined}>
      <button
        type="button"
        className="starter-pick"
        aria-pressed={mine || pick !== undefined}
        disabled={mine}
        title={saga.title}
        onClick={() => onToggle(saga)}
      >
        <span className="poster">
          {!src || failed ? (
            <span className="poster-fallback" aria-hidden="true">
              {initials(saga.title)}
            </span>
          ) : (
            <CoverImage src={src} alt="" onError={markFailed} />
          )}
          {(pick || mine) && (
            <span className="starter-mark">{mine ? t("starter.mine") : t(`starter.${pick!.mode}`)}</span>
          )}
        </span>
        <span className="starter-name">{saga.title}</span>
        {!(pick && total > 1 && pick.mode !== "want") && (
          <span className="starter-meta">
            {[years[0], total > 1 ? t("starter.parts", { count: total }) : null].filter(Boolean).join(" · ")}
          </span>
        )}
      </button>
      {pick && total > 1 && pick.mode !== "want" && (
        <div className="starter-upto">
          <button
            type="button"
            aria-label={t("starter.less")}
            disabled={pick.upto === 1}
            onClick={() => onMove(saga.id, -1)}
          >
            −
          </button>
          <span title={saga.entries[pick.upto - 1].title} role="status">
            {t(pick.mode === "seen" ? "starter.uptoSeen" : "starter.uptoWatching", { n: pick.upto, total })}
          </span>
          <button
            type="button"
            aria-label={t("starter.morePart")}
            disabled={pick.upto === total}
            onClick={() => onMove(saga.id, 1)}
          >
            +
          </button>
        </div>
      )}
    </div>
  );
}

/** "Bring my list": by user name, or from MyAnimeList's export file. */
function ListImport({ brought, onBrought }: { brought: ListTitle[]; onBrought: (titles: ListTitle[]) => void }) {
  const t = useT();
  const [service, setService] = useState<ListService>("anilist");
  const [user, setUser] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const file = useRef<HTMLInputElement>(null);

  async function read(get: () => Promise<ListTitle[]>, failed: "starter.listFailed" | "starter.fileFailed") {
    setBusy(true);
    setError(null);
    try {
      const titles = await get();
      if (titles.length === 0) setError(t("starter.emptyList"));
      else onBrought(titles);
    } catch (e) {
      console.error("reading the list failed", e);
      setError(t(String(e).includes("list-not-found") ? "starter.notFound" : failed));
    } finally {
      setBusy(false);
    }
  }

  function submit(e: FormEvent) {
    e.preventDefault();
    if (user.trim() && !busy) void read(() => fetchUserList(service, user), "starter.listFailed");
  }

  if (brought.length > 0) {
    return (
      <div className="starter-list starter-brought" role="status">
        <strong>{t("starter.brought", { count: brought.length })}</strong>
        <span className="muted">{t("starter.breakdown", { ...countTitles(brought) })}</span>
        <button type="button" className="btn btn-ghost" onClick={() => onBrought([])}>
          {t("starter.discard")}
        </button>
      </div>
    );
  }
  return (
    <form className="starter-list" onSubmit={submit}>
      <strong>{t("starter.haveList")}</strong>
      <div className="seg" role="group" aria-label={t("starter.haveList")}>
        {SERVICES.map((s) => (
          <button
            key={s.id}
            type="button"
            className={`seg-btn${service === s.id ? " active" : ""}`}
            aria-pressed={service === s.id}
            onClick={() => setService(s.id)}
          >
            {s.label}
          </button>
        ))}
      </div>
      <input
        className="input"
        aria-label={t("starter.user")}
        placeholder={t("starter.user")}
        value={user}
        spellCheck={false}
        autoComplete="off"
        disabled={busy}
        onChange={(e) => setUser(e.target.value)}
      />
      <button type="submit" className="btn" disabled={busy || !user.trim()} aria-busy={busy}>
        <BusyLabel busy={busy} idle={t("starter.bring")} busyText={t("starter.bringing")} />
      </button>
      <button
        type="button"
        className="btn btn-ghost"
        title={t("starter.fileHint")}
        disabled={busy}
        onClick={() => file.current?.click()}
      >
        {t("starter.file")}
      </button>
      <input
        ref={file}
        type="file"
        accept=".xml,.gz"
        hidden
        onChange={(e) => {
          const chosen = e.target.files?.[0];
          e.target.value = "";
          if (chosen) void read(async () => readMalExport(await readListFile(chosen)), "starter.fileFailed");
        }}
      />
      {error && (
        <p className="starter-error" role="alert">
          {error}
        </p>
      )}
    </form>
  );
}

/**
 * "What have you already seen?": popular sagas to mark with one click each, plus the list of another
 * site. Nothing is written until the user saves.
 */
export function Starter({
  onSave,
  onSkip,
  onMarks,
  waitingFor,
  error,
}: {
  onSave: (titles: ListTitle[]) => Promise<void>;
  onSkip: () => Promise<void> | void;
  /** How many titles are marked and not saved. Said again when a save starts or ends. */
  onMarks?: (count: number) => void;
  /** What the caller is still at, said while it holds the user up. */
  waitingFor?: string | null;
  /** Why the caller could not go on, with its way out. */
  error?: { message: string; actionLabel?: string; onAction?: () => void } | null;
}) {
  const t = useT();
  const [ready, setReady] = useState<"waiting" | "ready" | "failed">("waiting");
  const [mode, setMode] = useState<StarterMode>("seen");
  const [era, setEra] = useState<StarterEra>("all");
  const [query, setQuery] = useState("");
  const [sagas, setSagas] = useState<StarterSaga[] | null>(null);
  const [page, setPage] = useState(0);
  const [hasMore, setHasMore] = useState(false);
  const [loading, setLoading] = useState(false);
  // A page that did not load is asked for again, not skipped.
  const [retry, setRetry] = useState(0);
  const missed = useRef(false);
  const [pasted, setPasted] = useState<{ count: number; unsure: number; missing: string[] } | null>(null);
  const [picks, setPicks] = useState<Picks>(new Map());
  const [brought, setBrought] = useState<ListTitle[]>([]);
  const [saving, setSaving] = useState(false);

  const prepare = useCallback(() => {
    setReady("waiting");
    prepareCatalog()
      .then((count) => setReady(count > 0 ? "ready" : "failed"))
      .catch((e) => {
        console.error("prepareCatalog failed", e);
        setReady("failed");
      });
  }, []);
  useEffect(prepare, [prepare]);

  const text = query.trim();
  useEffect(() => {
    if (ready !== "ready" || pasted) return;
    let current = true;
    setLoading(true);
    const id = setTimeout(
      () => {
        starterSagas(text, era, page)
          .then((found) => {
            if (!current) return;
            missed.current = false;
            setSagas((had) => (page === 0 ? found : [...(had ?? []), ...found]));
            setHasMore(found.length === PAGE);
          })
          .catch((e) => {
            console.error("starterSagas failed", e);
            if (!current) return;
            missed.current = true;
            setSagas((had) => had ?? []);
          })
          .finally(() => current && setLoading(false));
      },
      text && page === 0 ? SEARCH_DELAY_MS : 0
    );
    return () => {
      current = false;
      clearTimeout(id);
    };
  }, [ready, text, era, page, pasted, retry]);

  /** Back to the first page of something else. */
  function show(change: () => void) {
    setPage(0);
    setPasted(null);
    change();
  }

  async function onPaste(e: ClipboardEvent<HTMLInputElement>) {
    const lines = e.clipboardData.getData("text");
    if (!/\S[^\S\n]*\n\s*\S/.test(lines)) return;
    e.preventDefault();
    try {
      const { found, unsure, missing } = await matchTitles(lines);
      setQuery("");
      setPasted({ count: found.length, unsure, missing });
      setHasMore(false);
      setSagas(found);
      // They are a list of what was seen: marked, to unmark by hand. The unsure ones are left to the user.
      setPicks((had) =>
        found.slice(unsure).reduce((all, saga) => (all.has(saga.id) || isMine(saga) ? all : togglePick(all, saga, mode)), had)
      );
    } catch (err) {
      console.error("matchTitles failed", err);
    }
  }

  const onToggle = useCallback((saga: StarterSaga) => setPicks((p) => togglePick(p, saga, mode)), [mode]);
  const onMove = useCallback((id: number, by: 1 | -1) => setPicks((p) => movePick(p, id, by)), []);
  const titles = useMemo(() => [...brought, ...titlesOf(picks)], [brought, picks]);

  const marked = brought.length + picks.size;
  useEffect(() => onMarks?.(marked), [onMarks, marked, saving]);

  async function leave(how: () => Promise<void> | void) {
    setSaving(true);
    try {
      await how();
    } finally {
      setSaving(false);
    }
  }

  return (
    <div className="starter">
      <div className="starter-scroll">
        <header className="starter-head">
          <h1>{t("starter.title")}</h1>
          <p className="muted">{t("starter.subtitle")}</p>
          <ListImport brought={brought} onBrought={setBrought} />
        </header>

        <div className="starter-tools">
          <div className="seg starter-modes" role="group" aria-label={t("starter.mode")}>
            {MODES.map((m) => (
              <button
                key={m}
                type="button"
                className={`seg-btn${mode === m ? " active" : ""}`}
                aria-pressed={mode === m}
                onClick={() => setMode(m)}
              >
                {t(`starter.${m}`)}
              </button>
            ))}
          </div>
          <div className="search starter-search">
            <span className="icon" aria-hidden="true">
              <Icon name="search" />
            </span>
            <input
              type="search"
              className="input"
              aria-label={t("starter.search")}
              placeholder={t("starter.searchPlaceholder")}
              value={query}
              onPaste={(e) => void onPaste(e)}
              onChange={(e) => show(() => setQuery(e.target.value))}
            />
          </div>
          <div className="starter-eras" role="group" aria-label={t("starter.era")}>
            {ERAS.map((id) => (
              <button
                key={id}
                type="button"
                className={`starter-era${era === id && !pasted ? " active" : ""}`}
                aria-pressed={era === id && !pasted}
                onClick={() => show(() => setEra(id))}
              >
                {t(`starter.${id}`)}
              </button>
            ))}
          </div>
        </div>

        {pasted && (
          <div className="starter-pasted" role="status">
            <span>{t("starter.matched", { count: pasted.count })}</span>
            {pasted.unsure > 0 && <strong>{t("starter.unsure", { count: pasted.unsure })}</strong>}
            {pasted.missing.length > 0 && (
              <span className="muted">{t("starter.missing", { titles: pasted.missing.join(", ") })}</span>
            )}
            <button type="button" className="btn btn-ghost" onClick={() => show(() => {})}>
              {t("starter.backToAll")}
            </button>
          </div>
        )}

        {ready === "failed" ? (
          <div className="empty">
            {t("starter.noCatalog")}
            <div className="empty-actions">
              <button type="button" className="btn" onClick={prepare}>
                {t("starter.retry")}
              </button>
            </div>
          </div>
        ) : sagas === null ? (
          <>
            <p className="muted" role="status">
              {t("starter.preparing")}
            </p>
            <PosterGridSkeleton />
          </>
        ) : sagas.length === 0 && text ? (
          <div className="empty">{t("starter.nothing", { query: text })}</div>
        ) : (
          <div className="starter-grid">
            {sagas.map((saga) => (
              <SagaCard key={saga.id} saga={saga} pick={picks.get(saga.id)} onToggle={onToggle} onMove={onMove} />
            ))}
          </div>
        )}
        {hasMore && !pasted && (
          <div className="starter-more">
            <button type="button" className="btn" disabled={loading} onClick={() => (missed.current ? setRetry((n) => n + 1) : setPage((p) => p + 1))}>
              {t("starter.more")}
            </button>
          </div>
        )}
      </div>

      <footer className="starter-foot">
        {error && (
          <p className="starter-error" role="alert">
            {error.message}
            {error.onAction && (
              <button type="button" className="btn" onClick={error.onAction}>
                {error.actionLabel}
              </button>
            )}
          </p>
        )}
        <span className="starter-count" role="status">
          {saving && waitingFor
            ? waitingFor
            : titles.length > 0
              ? t("starter.picked", { count: marked })
              : t("starter.pickedNone")}
        </span>
        <button type="button" className="btn btn-ghost" disabled={saving} onClick={() => void leave(onSkip)}>
          {t("starter.skip")}
        </button>
        <button
          type="button"
          className="btn btn-primary"
          disabled={saving || titles.length === 0}
          aria-busy={saving}
          onClick={() => void leave(() => onSave(titles))}
        >
          <BusyLabel busy={saving} idle={t("starter.save")} busyText={t("starter.saving")} />
        </button>
      </footer>
    </div>
  );
}
