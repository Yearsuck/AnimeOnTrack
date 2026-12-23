import { Fragment, useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";
import {
  mangaChapters,
  mangaDetail,
  mangaFollow,
  mangaGetLanguages,
  getMangaReview,
  setMangaNote,
  setMangaScore,
  mangaListFollowed,
  mangaRefresh,
  mangaSetRead,
  mangaSetSource,
  mangaSetSourceMatch,
  mangaSourceSearch,
  mangaSetStatus,
  mangaSources,
  mangaUnfollow,
  openEpisode,
  type Manga,
  type MangaDetail as Detail,
  type MangaSourceCandidate,
  type MangaSourceState,
} from "../../api";
import { useT } from "../../i18n";
import { useWebCacheRefresh } from "../../lib/useWebCacheRefresh";
import { NovelChapters } from "./NovelChapters";
import { NovelProgressPanel } from "./NovelProgress";
import { parseDescription } from "../../lib/anilistDescription";
import { chapterList, nextUnread, parseLanguages, sourceName, type ChapterEntry } from "../../lib/mangaChapters";
import { sourceLabel } from "../../lib/mangaSources";
import { CheckMark } from "../../components/CheckMark";
import { ProgressTrack } from "../../components/ProgressTrack";
import { ScoreNote } from "../../components/ScoreNote";
import { takeCoverOrigin } from "../../lib/coverOrigin";
import { flipDelta, flipTransform } from "../../lib/flip";
import { MANGA_STATUSES, normalizeStatus, tabIndex } from "../../lib/mangaHome";
import { prefersReducedMotion } from "../../lib/motion";
import { mangaFormat } from "../../lib/mangaFormat";
import { MangaCover } from "./MangaCover";
import "../../styles/manga-home.css";
import "../../styles/related-nav.css";
import { sheetForAnilistId, useAnimeSheet } from "../AnimeSheet";
// Last, so its rules follow the sheets the imports above pull in.
import "../../styles/parity-detail.css";

const FIRST_CHAPTERS = 60;
type DetailTab = "chapters" | "details" | "related" | "where";
/** AniList lists every translation; only the languages this app offers are shown. */
const LINK_LANGUAGES = new Set(["Spanish", "English", "Japanese", null]);

export function MangaDetail({
  anilistId,
  version,
  onBack,
  onRead,
  onChanged,
  onOpenManga,
}: {
  anilistId: number;
  /** Bumped when reading progress or chapters changed elsewhere. */
  version: number;
  onBack: () => void;
  onRead: (manga: Manga, number: string) => void;
  onChanged: () => void;
  /** Open another manga's page (a related title), keeping this one to come back to. */
  onOpenManga?: (anilistId: number) => void;
}) {
  const t = useT();
  // A related anime opens in the app's anime sheet instead of AniList's page.
  const animeSheet = useAnimeSheet();
  const [manga, setManga] = useState<Manga | null>(null);
  const [detail, setDetail] = useState<Detail | null>(null);
  const [detailFailed, setDetailFailed] = useState(false);
  const [list, setList] = useState<ChapterEntry[]>([]);
  const [sources, setSources] = useState<MangaSourceState[]>([]);
  // The source whose "choose title" search box is open, and what it shows.
  const [pickFor, setPickFor] = useState<string | null>(null);
  const [pickQuery, setPickQuery] = useState("");
  const [pickResults, setPickResults] = useState<MangaSourceCandidate[] | null>(null);
  const [pickBusy, setPickBusy] = useState(false);
  const pickRun = useRef(0);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [asking, setAsking] = useState(false);
  const [lastRead, setLastRead] = useState("");
  const [all, setAll] = useState(false);
  const [fullText, setFullText] = useState(false);
  const [languages, setLanguages] = useState<string[]>([]);
  const [tab, setTab] = useState<DetailTab>("chapters");
  const coverRef = useRef<HTMLDivElement>(null);
  const latest = useRef(0);

  // The cover grows out of the card that was tapped; a fade when that is unknown.
  useLayoutEffect(() => {
    const el = coverRef.current;
    const origin = takeCoverOrigin();
    if (!el || prefersReducedMotion() || typeof el.animate !== "function") return;
    const delta = origin ? flipDelta(origin, el.getBoundingClientRect()) : null;
    el.animate(
      delta
        ? [{ transform: flipTransform(delta) }, { transform: "none" }]
        : [{ opacity: 0 }, { opacity: 1 }],
      { duration: 380, easing: "cubic-bezier(0.22, 1, 0.36, 1)" }
    );
  }, []);

  // Only the newest reload counts: an older one must not restore a previous status or read list.
  const reload = useCallback(async () => {
    const mine = ++latest.current;
    const stale = () => mine !== latest.current;
    try {
      const followed = (await mangaListFollowed()).find((m) => m.anilist_id === anilistId) ?? null;
      if (stale()) return;
      setManga(followed);
      if (!followed) {
        setList([]);
        setSources([]);
        return;
      }
      const [data, languages, states] = await Promise.all([
        mangaChapters(followed.id),
        mangaGetLanguages(),
        // The chapter list must not depend on the source list.
        mangaSources(followed.id).catch(() => []),
      ]);
      if (stale()) return;
      setSources(states);
      setLanguages(parseLanguages(languages));
      setList(chapterList(data.chapters, data.read, parseLanguages(languages)));
    } catch (err) {
      if (!stale()) throw err;
    }
  }, [anilistId]);

  useEffect(() => {
    reload().catch((err) => setError(String(err)));
  }, [reload, version]);

  useEffect(() => {
    let cancelled = false;
    mangaDetail(anilistId).then(
      (d) => !cancelled && setDetail(d),
      () => !cancelled && setDetailFailed(true)
    );
    return () => {
      cancelled = true;
    };
  }, [anilistId]);

  useWebCacheRefresh((key) => {
    if (key === `manga:detail:${anilistId}`) mangaDetail(anilistId).then(setDetail, () => {});
  });

  async function run(action: () => Promise<unknown>) {
    setBusy(true);
    setError(null);
    try {
      await action();
      await reload();
      onChanged();
    } catch (err) {
      setError(String(err));
    } finally {
      setBusy(false);
    }
  }

  function open(entry: ChapterEntry) {
    if (!manga) return;
    const url = entry.chapter.external_url;
    if (url) openEpisode(url).catch((err) => setError(String(err)));
    else onRead(manga, entry.number);
  }

  const title = manga?.title ?? detail?.manga.title ?? "";
  const cover = manga?.cover_url ?? detail?.manga.cover_url ?? null;
  const format = manga?.format ?? detail?.manga.format;
  const kind = mangaFormat(manga?.country ?? detail?.manga.country, format);
  const novel = kind === "novel";
  const meta = [kind ? t(`manga.format.${kind}`) : null, detail?.manga.start_year].filter(Boolean).join(" · ");
  const next = nextUnread(list);
  const readCount = list.filter((c) => c.read).length;
  const visible = all ? list : list.slice(0, FIRST_CHAPTERS);
  // Spoilers are left out; tapping the synopsis unfolds it.
  const synopsis = parseDescription(detail?.description)
    .map((paragraph) => paragraph.map((s) => (s.spoiler ? "" : s.text)).join(""))
    .join("\n\n");

  // AniList can list one site twice for a language (different URLs): one button each.
  const links = (detail?.official_links ?? []).filter(
    (link, i, all) =>
      LINK_LANGUAGES.has(link.language) &&
      all.findIndex((o) => o.site === link.site && o.language === link.language) === i
  );
  const relations = detail?.relations ?? [];
  const showSources = !!manga && !novel;
  // A title just followed gets its chapters behind, source by source.
  const searching = sources.some((s) => s.asking);
  const tabs: DetailTab[] = [
    ...(manga ? (["chapters"] as const) : []),
    "details",
    ...(relations.length ? (["related"] as const) : []),
    ...(links.length || showSources ? (["where"] as const) : []),
  ];
  const active = tabs.includes(tab) ? tab : tabs[0];
  const status = normalizeStatus(manga?.reading_status);
  const unread = list.length - readCount;
  const score = detail?.manga.average_score;
  const genres = manga?.genres ?? [];

  function toggleSource(state: MangaSourceState) {
    if (!manga) return;
    run(async () => {
      await mangaSetSource(manga.id, state.source, state.blocked);
      if (!state.blocked) return;
      // Linking only allows the source again; a refresh is what searches it.
      await reload();
      await mangaRefresh(manga.id);
    });
  }

  function openPick(source: string) {
    pickRun.current++;
    setPickFor(pickFor === source ? null : source);
    setPickQuery(manga?.title ?? "");
    setPickResults(null);
    setPickBusy(false);
  }

  function searchPick(source: string) {
    const query = pickQuery.trim();
    if (!query) return;
    const mine = ++pickRun.current;
    setPickBusy(true);
    setError(null);
    mangaSourceSearch(source, query).then(
      (found) => {
        if (mine !== pickRun.current) return;
        setPickResults(found);
        setPickBusy(false);
      },
      (err) => {
        if (mine !== pickRun.current) return;
        setPickResults([]);
        setPickBusy(false);
        setError(String(err));
      }
    );
  }

  function pickCandidate(source: string, candidate: MangaSourceCandidate) {
    if (!manga) return;
    pickRun.current++;
    setPickFor(null);
    setPickResults(null);
    run(async () => {
      await mangaSetSourceMatch(manga.id, source, candidate.id);
      await mangaRefresh(manga.id);
    });
  }

  function changeStatus(next: string) {
    if (!manga || next === status) return;
    const before = manga;
    // A reload already in flight carries the old status.
    latest.current++;
    setManga({ ...manga, reading_status: next });
    mangaSetStatus(manga.id, next).then(onChanged, (err) => {
      setManga(before);
      setError(String(err));
    });
  }

  const progressLabel = t("manga.progress", { read: readCount, total: list.length });
  const synopsisBody = synopsis ? (
    <button
      type="button"
      className={`manga-description${fullText ? " open" : ""}`}
      aria-expanded={fullText}
      onClick={() => setFullText((v) => !v)}
    >
      {synopsis}
    </button>
  ) : detailFailed && !detail ? (
    <p className="muted detail-about-empty">{t("manga.noInfo")}</p>
  ) : detail ? (
    <p className="muted detail-about-empty">{t("manga.detail.noSynopsis")}</p>
  ) : (
    <p className="muted detail-about-empty">{t("common.loading")}</p>
  );

  return (
    <div className="page manga-detail-page">
      <button type="button" className="btn btn-ghost detail-back" onClick={onBack}>
        {t("common.back")}
      </button>
      {error && (
        <p className="manga-error" role="alert">
          {/rate-limited/i.test(error) ? t("manga.busy") : error}{" "}
          <button type="button" className="btn btn-sm" onClick={() => reload().then(() => setError(null), (err) => setError(String(err)))}>
            {t("reader.retry")}
          </button>
        </p>
      )}
      <header className="detail-hero">
        <div className="detail-hero-grid">
          <MangaCover url={cover} title={title} country={manga?.country ?? detail?.manga.country} format={format} coverRef={coverRef} />
          <div className="detail-main">
            <h2 className="page-title detail-title">{title || t("common.loading")}</h2>
            {meta && <p className="muted detail-alt-title">{meta}</p>}
            {manga && (
              <div className="md-status" role="group" aria-label={t("manga.status.label")}>
                {MANGA_STATUSES.map((value) => (
                  <button
                    key={value}
                    type="button"
                    aria-pressed={status === value}
                    className={`md-chip${status === value ? " on" : ""}`}
                    onClick={() => changeStatus(value)}
                  >
                    {t(`manga.status.${value}`)}
                  </button>
                ))}
              </div>
            )}
            <dl className="detail-facts">
              {typeof score === "number" && (
                <div className="detail-fact">
                  <dt>{t("manga.fact.score")}</dt>
                  <dd className="md-score">★ {(score / 10).toFixed(1)}</dd>
                </div>
              )}
              {manga && (
                <>
                  <div className="detail-fact">
                    <dt>{t("manga.fact.read")}</dt>
                    <dd>
                      {readCount} / {list.length}
                    </dd>
                  </div>
                  <div className="detail-fact">
                    <dt>{t("manga.fact.new")}</dt>
                    <dd className="mh-new">{unread}</dd>
                  </div>
                  {!!languages.length && (
                    <div className="detail-fact">
                      <dt>{t("manga.fact.languages")}</dt>
                      <dd>{languages.map((l) => l.toUpperCase()).join(" · ")}</dd>
                    </div>
                  )}
                </>
              )}
            </dl>
            {manga && (
              <div className="detail-progress">
                <div className="muted detail-progress-label">{progressLabel}</div>
                <ProgressTrack label={progressLabel} value={readCount} max={list.length} />
              </div>
            )}
            {manga ? (
              <div className="detail-actions">
                {next && (
                  <button type="button" className="btn btn-primary" onClick={() => open(next)}>
                    {t("manga.continue", { number: next.number })}
                  </button>
                )}
                {!novel && (
                  <button type="button" className="btn" disabled={busy} onClick={() => run(() => mangaRefresh(manga.id))}>
                    {t("common.refresh")}
                  </button>
                )}
                <button type="button" className="btn btn-ghost" disabled={busy} onClick={() => run(() => mangaUnfollow(manga.id))}>
                  {t("manga.unfollow")}
                </button>
              </div>
            ) : asking ? (
              <form
                className="detail-actions"
                onSubmit={(e) => {
                  e.preventDefault();
                  run(() => mangaFollow(anilistId, lastRead.trim() || null)).then(() => setAsking(false));
                }}
              >
                <label className="manga-last-read">
                  {t("manga.whichChapter")}
                  <input
                    type="number"
                    min="0"
                    step="any"
                    inputMode="decimal"
                    autoFocus
                    value={lastRead}
                    onChange={(e) => setLastRead(e.target.value)}
                    placeholder={t("manga.fromStart")}
                  />
                </label>
                <button type="submit" className="btn btn-primary" disabled={busy}>
                  {busy ? t("common.loading") : t("manga.follow")}
                </button>
              </form>
            ) : (
              <div className="detail-actions">
                <button type="button" className="btn btn-primary" onClick={() => setAsking(true)}>
                  {t("manga.follow")}
                </button>
              </div>
            )}
          </div>
          <section className="detail-about" aria-labelledby="detail-about-title">
            <div className="detail-about-head">
              <h3 id="detail-about-title" className="section-title">
                {t("seriesDetail.synopsis")}
              </h3>
            </div>
            {synopsisBody}
          </section>
        </div>
      </header>

      <div
        className="md-tabs"
        role="group"
        aria-label={t("manga.tabsAria")}
        style={{ "--tab-i": tabIndex(tabs, active), "--tab-n": tabs.length } as React.CSSProperties}
      >
        {tabs.map((id) => (
          <button
            key={id}
            type="button"
            aria-pressed={active === id}
            className={`md-tab${active === id ? " on" : ""}`}
            onClick={() => setTab(id)}
          >
            {t(`manga.tab.${id}`)}
          </button>
        ))}
        <span className="md-tab-line" aria-hidden="true" />
      </div>

      {active === "details" && (
        <section className="md-panel">
          {!!genres.length && (
            <div className="md-genres">
              <span className="manga-meta">{t("manga.detail.genres")}</span>
              {genres.map((g) => (
                <span key={g} className="md-chip static">
                  {g}
                </span>
              ))}
            </div>
          )}
          {detail?.manga.chapters != null && (
            <p className="manga-meta">
              {t("manga.detail.chapters")}: {detail.manga.chapters}
            </p>
          )}
          {detail?.manga.status && (
            <p className="manga-meta">
              {t("manga.detail.status")}: {detail.manga.status}
            </p>
          )}
          {manga && (
            <ScoreNote
              key={manga.id}
              load={() => getMangaReview(manga.id)}
              saveScore={(score) => setMangaScore(manga.id, score)}
              saveNote={(note) => setMangaNote(manga.id, note)}
              onSaved={onChanged}
            />
          )}
        </section>
      )}

      {active === "related" && (
        <ul className="manga-rows md-panel">
          {relations.map((r) => {
            const isManga = r.media_type === "MANGA";
            const open = () => {
              if (isManga) {
                onOpenManga?.(r.id);
                return;
              }
              void sheetForAnilistId(r.id, {
                id: r.id,
                title: r.title,
                cover_url: "",
                url: `https://anilist.co/anime/${r.id}`,
                format: r.format,
              }).then((a) => animeSheet.open(a));
            };
            const text = (
              <span className="manga-row-text">
                <strong>{r.title}</strong>
                <span className="manga-meta">
                  {r.relation_type.replace(/_/g, " ").toLowerCase()}
                  {r.format ? ` · ${r.format.replace(/_/g, " ").toLowerCase()}` : ""}
                </span>
              </span>
            );
            return (
              <li key={`${r.relation_type}-${r.id}`}>
                {isManga && !onOpenManga ? (
                  text
                ) : (
                  <button type="button" className="related-link" onClick={open}>
                    {text}
                    <span className="related-link-arrow" aria-hidden="true">
                      ›
                    </span>
                  </button>
                )}
              </li>
            );
          })}
        </ul>
      )}

      {active === "where" && links.length > 0 && (
        <div className="manga-links md-panel">
          <span className="manga-meta">{t("manga.official")}</span>
          {links.map((link) => (
            <button key={link.url} type="button" className="btn btn-sm" onClick={() => openEpisode(link.url)}>
              {link.site}
              {link.language ? ` · ${link.language}` : ""}
            </button>
          ))}
        </div>
      )}

      {active === "where" && showSources && (
        <section className="md-panel">
          <span className="manga-meta">{t("manga.sources.title")}</span>
          {!sources.length && <p className="manga-meta">{t("manga.sources.none")}</p>}
          <ul className="manga-rows manga-sources">
            {sources.map((state) => {
              const name = sourceName(state.source);
              const label = sourceLabel(state);
              const picking = pickFor === state.source;
              return (
                <Fragment key={state.source}>
                <li>
                  <span className={`manga-source-dot ${label}`} aria-hidden="true" />
                  <span className="manga-row-text">
                    <strong>{name}</strong>
                    <span className="manga-meta">
                      {t(`manga.sources.${label}`)}
                      {state.manual && label === "found" ? ` · ${t("manga.sources.manual")}` : ""}
                    </span>
                  </span>
                  <button
                    type="button"
                    className="btn btn-ghost btn-sm manga-source-toggle"
                    disabled={busy}
                    aria-label={t(state.blocked ? "manga.sources.relinkAria" : "manga.sources.unlinkAria", { name })}
                    onClick={() => toggleSource(state)}
                  >
                    {t(state.blocked ? "manga.sources.relink" : "manga.sources.unlink")}
                  </button>
                  {!state.blocked && state.serves && (
                    <button
                      type="button"
                      className="btn btn-ghost btn-sm manga-source-toggle"
                      disabled={busy}
                      aria-expanded={picking}
                      aria-label={t("manga.sources.chooseAria", { name })}
                      onClick={() => openPick(state.source)}
                    >
                      {t("manga.sources.choose")}
                    </button>
                  )}
                </li>
                {picking && (
                  <li className="manga-source-pick">
                    <form
                      className="manga-source-pick-form"
                      onSubmit={(e) => {
                        e.preventDefault();
                        searchPick(state.source);
                      }}
                    >
                      <input
                        type="search"
                        className="manga-source-pick-input"
                        value={pickQuery}
                        aria-label={t("manga.sources.queryLabel", { name })}
                        onChange={(e) => setPickQuery(e.target.value)}
                        autoFocus
                      />
                      <button type="submit" className="btn btn-sm" disabled={pickBusy || !pickQuery.trim()}>
                        {t(pickBusy ? "manga.sources.searching" : "manga.sources.search")}
                      </button>
                      <button type="button" className="btn btn-ghost btn-sm" onClick={() => openPick(state.source)}>
                        {t("manga.sources.close")}
                      </button>
                    </form>
                    {pickResults && !pickResults.length && (
                      <p className="manga-meta">{t("manga.sources.noResults")}</p>
                    )}
                    {pickResults && pickResults.length > 0 && (
                      <ul className="manga-source-pick-list">
                        {pickResults.map((candidate) => (
                          <li key={candidate.id}>
                            <button
                              type="button"
                              className="manga-source-pick-item"
                              disabled={busy}
                              aria-label={t("manga.sources.pick", { title: candidate.title, name })}
                              onClick={() => pickCandidate(state.source, candidate)}
                            >
                              {candidate.title}
                            </button>
                          </li>
                        ))}
                      </ul>
                    )}
                  </li>
                )}
                </Fragment>
              );
            })}
          </ul>
        </section>
      )}

      {manga && active === "chapters" && (
        <section className="md-panel">
          {!list.length &&
            (novel ? (
              <NovelProgressPanel
                key={version}
                manga={manga}
                onComplete={() => changeStatus("completed")}
                onChanged={onChanged}
              />
            ) : searching ? (
              <p className="manga-meta" role="status">{t("manga.sources.searching")}</p>
            ) : busy ? (
              <p className="manga-meta">{t("common.loading")}</p>
            ) : (
              <div className="empty">
                <p>{t("manga.noChapters")}</p>
                <button type="button" className="btn btn-primary" onClick={() => run(() => mangaRefresh(manga.id))}>
                  {t("common.refresh")}
                </button>
              </div>
            ))}
          {novel && <NovelChapters manga={manga} version={version} onOpen={(number) => onRead(manga, number)} />}
          {visible.length > 0 && (
            <div className="series-block">
              {visible.map((entry) => (
                <div key={entry.number} className={`ep-row${entry.read ? " seen" : ""}`}>
                  <span className="ep-num">{entry.number}</span>
                  <div className="ep-main">
                    <button type="button" className="ep-title chapter-open" onClick={() => open(entry)}>
                      <span className="chapter-open-name">{t("reader.chapter", { number: entry.number })}</span>
                      <span className="ep-date">
                        {entry.chapter.language.toUpperCase()} · {sourceName(entry.chapter.source)}
                        {entry.chapter.external_url
                          ? ` · ${t("manga.external")}`
                          : entry.chapter.group_name
                            ? ` · ${entry.chapter.group_name}`
                            : ""}
                      </span>
                    </button>
                  </div>
                  <div className="ep-actions">
                    <button
                      type="button"
                      className={`check${entry.read ? " on" : ""}`}
                      disabled={busy}
                      aria-pressed={entry.read}
                      aria-label={t(entry.read ? "manga.markUnread" : "manga.markRead", { number: entry.number })}
                      onClick={() => run(() => mangaSetRead(manga.id, entry.number, !entry.read))}
                    >
                      <CheckMark />
                    </button>
                  </div>
                </div>
              ))}
            </div>
          )}
          {list.length > visible.length && (
            <button type="button" className="btn" onClick={() => setAll(true)}>
              {t("manga.showAll", { count: list.length })}
            </button>
          )}
        </section>
      )}
      {animeSheet.element}
    </div>
  );
}
