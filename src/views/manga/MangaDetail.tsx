import { Fragment, useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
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
import { useT, type MessageKey } from "../../i18n";
import { useWebCacheRefresh } from "../../lib/useWebCacheRefresh";
import { openErrorText } from "../../lib/linkError";
import { ChapterDownloadBar, ChapterDownloadControl, ChapterDownloadPanel, useDownloadMessage } from "./ChapterDownloads";
import { NovelSection } from "./NovelSection";
import { chapterList, nextUnread, parseLanguages, sourceName, type ChapterEntry } from "../../lib/mangaChapters";
import { sourceLabel } from "../../lib/mangaSources";
import { CheckMark } from "../../components/CheckMark";
import { CoverGlow, DetailFacts, DetailGenres, StatusChips } from "../../components/detail/DetailParts";
import { RelatedRow } from "../../components/detail/RelatedRow";
import { ProgressTrack } from "../../components/ProgressTrack";
import { UndoToast } from "../../components/UndoToast";
import { UNDO_MS, useMarkUndo } from "../../components/useMarkUndo";
import { ScoreNote } from "../../components/ScoreNote";
import { formatLabel } from "../../lib/formatLabel";
import { MANGA_STATUSES, normalizeStatus } from "../../lib/mangaHome";
import { mangaFormat } from "../../lib/mangaFormat";
import { mangaFormatText } from "../../lib/mangaCard";
import { initials, resolveCoverUrl } from "../../lib/posterFallback";
import { arrivedViaMorph, pageSettled } from "../../lib/viewTransition";
import { warmOnIntent } from "../../lib/warmChapter";
import "../../styles/manga-home.css";
import { sheetForAnilistId, useAnimeSheet } from "../AnimeSheet";
import { SeriesAbout } from "../SeriesInfo";
import { Icon } from "../../components/Icon";
// Last, so its rules follow the sheets the imports above pull in.
import "../../styles/parity-detail.css";

const FIRST_CHAPTERS = 60;
const PUBLICATION: Record<string, MessageKey> = {
  RELEASING: "mangaCat.releasing",
  FINISHED: "seriesDetail.status.FINISHED",
  NOT_YET_RELEASED: "filters.statusNotYetReleased",
  CANCELLED: "seriesDetail.status.CANCELLED",
  HIATUS: "seriesDetail.status.HIATUS",
};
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
  onOpenManga: (anilistId: number) => void;
}) {
  const t = useT();
  // A related anime opens in the app's anime sheet instead of AniList's page.
  const animeSheet = useAnimeSheet();
  const [manga, setManga] = useState<Manga | null>(null);
  /** Chapters each source lists for this title. */
  const [perSource, setPerSource] = useState<ReadonlyMap<string, number>>(new Map());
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
  const [showSourceList, setShowSourceList] = useState(false);
  const [bannerFailed, setBannerFailed] = useState<string | null>(null);
  const [coverFailed, setCoverFailed] = useState<string | null>(null);
  // Related manga the user already follows get the anime's "Siguiendo" badge.
  const [followedIds, setFollowedIds] = useState<Set<number>>(new Set());
  // Arrived through the poster morph: the cover skips its own entrance.
  const [viaMorph] = useState(arrivedViaMorph);
  const latest = useRef(0);
  const [libraryRead, setLibraryRead] = useState(false);
  // The page is as it will stay: the transition that opens it can show it.
  const settled = libraryRead && (detail !== null || detailFailed);
  useLayoutEffect(() => {
    if (settled) pageSettled();
  }, [settled]);
  const { message: downloadMessage, download } = useDownloadMessage();

  // Only the newest reload counts: an older one must not restore a previous status or read list.
  const reload = useCallback(async () => {
    const mine = ++latest.current;
    const stale = () => mine !== latest.current;
    try {
      const library = await mangaListFollowed();
      const followed = library.find((m) => m.anilist_id === anilistId) ?? null;
      if (stale()) return;
      setFollowedIds(new Set(library.map((m) => m.anilist_id)));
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
      setList(chapterList(data.chapters, data.read, parseLanguages(languages)));
      const rows = new Set(data.chapters.map((c) => `${c.source}\u001f${c.number}`));
      const counts = new Map<string, number>();
      for (const row of rows) {
        const source = row.split("\u001f")[0];
        counts.set(source, (counts.get(source) ?? 0) + 1);
      }
      setPerSource(counts);
    } catch (err) {
      if (!stale()) throw err;
    }
  }, [anilistId]);

  useEffect(() => {
    reload()
      .catch((err) => setError(String(err)))
      .finally(() => setLibraryRead(true));
  }, [reload, version]);

  const [detailAttempt, setDetailAttempt] = useState(0);
  useEffect(() => {
    let cancelled = false;
    setDetailFailed(false);
    mangaDetail(anilistId).then(
      (d) => {
        if (cancelled) return;
        setDetail(d);
        setDetailFailed(!d);
      },
      (err) => {
        console.error("manga detail failed", err);
        if (!cancelled) setDetailFailed(true);
      }
    );
    return () => {
      cancelled = true;
    };
  }, [anilistId, detailAttempt]);

  useWebCacheRefresh((key) => {
    if (key === `manga:detail2:${anilistId}`) mangaDetail(anilistId).then(setDetail, () => {});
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

  const undo = useMarkUndo(() => {
    reload().catch((err) => setError(String(err)));
    onChanged();
  });
  // The page stays when another title opens in it: its Undo goes.
  useEffect(() => undo.close(), [anilistId, undo.close]);

  function toggleRead(entry: ChapterEntry) {
    if (!manga) return;
    run(async () => {
      undo.offer(await mangaSetRead(manga.id, entry.number, !entry.read), !entry.read);
    });
  }

  function open(entry: ChapterEntry) {
    if (!manga) return;
    const url = entry.chapter.external_url;
    if (url) openEpisode(url).catch((err) => setError(openErrorText(err)));
    else onRead(manga, entry.number);
  }

  const info = detail?.manga;
  const title = manga?.title ?? info?.title ?? "";
  const altTitle = [info?.title_romaji, info?.title_native, manga?.title_native].find(
    (other) => other && other.trim().toLowerCase() !== title.trim().toLowerCase()
  );
  const cover = resolveCoverUrl(info?.cover_url ?? manga?.cover_url ?? null);
  const banner = info?.banner_url && info.banner_url !== bannerFailed ? info.banner_url : null;
  const country = info?.country ?? manga?.country ?? null;
  const format = info?.format ?? manga?.format ?? null;
  const novel = mangaFormat(country, format) === "novel";
  const next = nextUnread(list);
  const readCount = list.filter((c) => c.read).length;
  const total = list.filter((c) => c.read || !c.extra).length;
  const unread = useMemo(
    () => list.filter((c) => !c.read && !c.extra && !c.chapter.external_url).map((c) => c.number).reverse(),
    [list]
  );
  const visible = all ? list : list.slice(0, FIRST_CHAPTERS);
  const genres = info?.genres?.length ? info.genres : (manga?.genres ?? []);

  const publication = info?.status ?? manga?.status;
  const facts = [
    { label: t("seriesDetail.info.status"), value: publication && PUBLICATION[publication] ? t(PUBLICATION[publication]) : null },
    { label: t("manga.info.year"), value: info?.start_year },
    { label: t("seriesDetail.info.format"), value: mangaFormatText(t, { country, format }) },
    { label: t("manga.tab.chapters"), value: info?.chapters },
    { label: t("manga.info.volumes"), value: info?.volumes },
    { label: t("manga.info.author"), value: detail?.author },
    { label: t("seriesDetail.info.score"), value: info?.average_score ? `${info.average_score}/100` : null },
  ].filter((f) => f.value != null && f.value !== "");

  // AniList can list one site twice for a language (different URLs): one button each.
  const links = (detail?.official_links ?? []).filter(
    (link, i, all) =>
      LINK_LANGUAGES.has(link.language) &&
      all.findIndex((o) => o.site === link.site && o.language === link.language) === i
  );
  const status = manga ? normalizeStatus(manga.reading_status) : null;
  // A title just followed gets its chapters behind, source by source.
  const searching = sources.some((s) => s.asking);
  const sourceState = (s: MangaSourceState) => sourceLabel({ ...s, chapters: perSource.get(s.source) ?? 0 });
  const found = sources.filter((s) => sourceState(s) === "found").length;
  const related = (detail?.relations ?? []).map((r) => {
    const isManga = r.media_type === "MANGA";
    return {
      key: `${r.relation_type}-${r.id}`,
      title: r.title,
      coverUrl: r.cover_url ?? null,
      relation: r.relation_type,
      meta: [r.format ? formatLabel(t, r.format) : null, r.year].filter(Boolean).join(" "),
      badge: isManga && followedIds.has(r.id) ? { text: t("seriesDetail.related.followed") } : null,
      onOpen: () => {
        if (isManga) {
          onOpenManga(r.id);
          return;
        }
        void sheetForAnilistId(r.id, {
          id: r.id,
          title: r.title,
          cover_url: r.cover_url ?? "",
          url: `https://anilist.co/anime/${r.id}`,
          format: r.format,
        }).then((a) => animeSheet.open(a));
      },
    };
  });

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

  /** Like the anime chips: a state on a title that is not followed yet follows it. */
  function changeStatus(next: string) {
    if (next === status) return;
    if (!manga) {
      if (!busy) void run(() => mangaFollow(anilistId, null, next));
      return;
    }
    const before = manga;
    // A reload already in flight carries the old status.
    latest.current++;
    setManga({ ...manga, reading_status: next });
    mangaSetStatus(manga.id, next).then(onChanged, (err) => {
      setManga(before);
      setError(String(err));
    });
  }

  const progressLabel = t("manga.progress", { read: readCount, total });
  const openLink = (e: React.MouseEvent, url: string) => {
    e.preventDefault();
    openEpisode(url).catch((err) => setError(openErrorText(err)));
  };

  return (
    <div className="page manga-detail-page">
      <button type="button" className="btn btn-ghost detail-back" onClick={onBack}>
        <Icon name="back" /> {t("common.back")}
      </button>
      {error && (
        <p className="settings-error" role="alert">
          {/rate-limited/i.test(error) ? t("manga.busy") : error}{" "}
          <button type="button" className="btn btn-sm" onClick={() => reload().then(() => setError(null), (err) => setError(String(err)))}>
            {t("reader.retry")}
          </button>
        </p>
      )}
      <header className={`detail-hero${banner ? " has-banner" : ""}`}>
        <CoverGlow src={cover} />
        {banner && (
          <img className="detail-banner" src={banner} alt="" aria-hidden="true" onError={() => setBannerFailed(banner)} />
        )}
        <div className="detail-hero-grid">
          {cover && coverFailed !== cover ? (
            <img
              className="detail-cover"
              src={cover}
              alt=""
              data-morph={viaMorph ? "" : undefined}
              onError={() => setCoverFailed(cover)}
            />
          ) : (
            <div className="detail-cover poster-fallback" aria-hidden="true">
              {initials(title)}
            </div>
          )}
          <div className="detail-main">
            <h2 className="page-title detail-title">{title || t("common.loading")}</h2>
            {altTitle && <p className="muted detail-alt-title">{altTitle}</p>}
            <div className="detail-links">
              <a
                href={`https://anilist.co/manga/${anilistId}`}
                onClick={(e) => openLink(e, `https://anilist.co/manga/${anilistId}`)}
              >
                {t("seriesDetail.openPage")} <Icon name="external" />
              </a>
              {links.map((link) => (
                <a key={link.url} className="detail-site-link" href={link.url} onClick={(e) => openLink(e, link.url)}>
                  {link.site}
                  {link.language ? ` (${link.language})` : ""} <Icon name="external" />
                </a>
              ))}
            </div>
            <StatusChips
              label={t("manga.status.label")}
              options={MANGA_STATUSES.map((value) => ({ value, label: t(`manga.status.${value}`) }))}
              value={status}
              onChange={changeStatus}
            />
            {manga ? (
              <div className="detail-actions">
                {!libraryRead && !novel && <span className="skeleton detail-action-wait" />}
                {next && (
                  <button
                    type="button"
                    className="btn btn-primary"
                    onClick={() => open(next)}
                    {...(novel || next.chapter.external_url ? {} : warmOnIntent(manga, next.number))}
                  >
                    {t("manga.continue", { number: next.number })}
                  </button>
                )}
                {!novel && (
                  <button type="button" className="btn" disabled={busy} onClick={() => run(() => mangaRefresh(manga.id))}>
                    <Icon name="refresh" /> {t("common.refresh")}
                  </button>
                )}
                <button type="button" className="btn btn-ghost" data-tour="unfollow" disabled={busy} onClick={() => run(() => mangaUnfollow(manga.id))}>
                  {t("manga.unfollow")}
                </button>
              </div>
            ) : !libraryRead ? (
              // Not known yet whether it is followed: "Follow" would show on a title that is.
              <div className="detail-actions">
                <span className="skeleton detail-action-wait" />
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
            {manga && !libraryRead && !novel && <div className="skeleton detail-progress-wait" />}
            {manga && list.length > 0 && (
              <div className="detail-progress">
                <div className="muted detail-progress-label">{progressLabel}</div>
                <ProgressTrack label={progressLabel} value={readCount} max={total} />
              </div>
            )}
            <DetailFacts facts={facts} />
            <DetailGenres genres={genres} />
            {manga && (
              <ScoreNote
                key={manga.id}
                load={() => getMangaReview(manga.id)}
                saveScore={(score) => setMangaScore(manga.id, score)}
                saveNote={(note) => setMangaNote(manga.id, note)}
                onSaved={onChanged}
              />
            )}
          </div>
          <div className="detail-side">
            <SeriesAbout
              siteSynopsis={null}
              siteName={null}
              anilistDescription={detail?.description ?? null}
              anilistLoading={!detail && !detailFailed}
              tags={detail?.tags ?? []}
              anilistUnavailable={detailFailed && !detail}
              onRetry={() => setDetailAttempt((n) => n + 1)}
            />
          </div>
        </div>
      </header>

      {manga && novel ? (
        <NovelSection
          manga={manga}
          version={version}
          onComplete={() => changeStatus("completed")}
          onChanged={onChanged}
          onOpen={(number) => onRead(manga, number)}
        >
          <RelatedRow items={related} />
        </NovelSection>
      ) : (
        <RelatedRow items={related} />
      )}
      {animeSheet.element}

      {manga && !novel && list.length > 0 && (
        <ChapterDownloadPanel manga={manga} numbers={unread} />
      )}

      {manga && !novel && (
        <section className="dl-panel" data-tour="manga-sources">
          <div className="dl-panel-head">
            <h3 className="section-title">{t("manga.sources.title")}</h3>
            <span className="dl-panel-status">
              {sources.length ? t("manga.sources.summary", { found, total: sources.length }) : t("manga.sources.none")}
            </span>
          </div>
          <div className="dl-panel-actions">
            <button
              type="button"
              className="btn btn-sm"
              aria-expanded={showSourceList}
              onClick={() => setShowSourceList((v) => !v)}
            >
              {t(showSourceList ? "manga.sources.hide" : "manga.sources.manage")}
            </button>
          </div>
          {showSourceList && <ul className="manga-rows manga-sources">
            {sources.map((state) => {
              const name = sourceName(state.source);
              const label = sourceState(state);
              const count = perSource.get(state.source) ?? 0;
              const picking = pickFor === state.source;
              return (
                <Fragment key={state.source}>
                <li>
                  <span className={`manga-source-dot ${label}`} aria-hidden="true" />
                  <span className="manga-row-text">
                    <strong>{name}</strong>
                    <span className="manga-meta">
                      {t(`manga.sources.${label}`)}
                      {label === "found" ? ` · ${t("manga.sources.count", { count })}` : ""}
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
          </ul>}
        </section>
      )}

      {manga &&
        !novel &&
        (list.length === 0 ? (
          <div className="empty" role="status">
            {t(searching ? "manga.sources.searching" : busy ? "manga.loadingChapters" : "manga.noChapters")}
          </div>
        ) : (
          <div className="series-block">
            {downloadMessage && (
              <p className="dl-panel-msg" role="status">
                {downloadMessage}
              </p>
            )}
            {visible.map((entry) => (
              <div key={entry.number} className={`ep-row${entry.read ? " seen" : ""}`}>
                <span className="ep-num">{entry.number}</span>
                <div className="ep-main">
                  <button type="button" className="ep-title" onClick={() => open(entry)}>
                    {t("reader.chapter", { number: entry.number })}
                  </button>
                  <div className="ep-date">
                    {[
                      entry.chapter.language.toUpperCase(),
                      sourceName(entry.chapter.source),
                      entry.chapter.external_url ? t("manga.external") : entry.chapter.group_name,
                    ]
                      .filter(Boolean)
                      .join(" · ")}
                  </div>
                </div>
                <div className="ep-actions">
                  {!entry.chapter.external_url && (
                    <ChapterDownloadControl manga={manga} number={entry.number} onDownload={download} />
                  )}
                  <button
                    type="button"
                    className="btn"
                    onClick={() => open(entry)}
                    {...(entry.chapter.external_url ? {} : warmOnIntent(manga, entry.number))}
                  >
                    {t("manga.read")}
                  </button>
                  <button
                    type="button"
                    className={`check${entry.read ? " on" : ""}`}
                    disabled={busy}
                    aria-pressed={entry.read}
                    title={t(entry.read ? "manga.markUnread" : "manga.markRead", { number: entry.number })}
                    aria-label={t(entry.read ? "manga.markUnread" : "manga.markRead", { number: entry.number })}
                    onClick={() => toggleRead(entry)}
                  >
                    <CheckMark />
                  </button>
                  <ChapterDownloadBar mangaId={manga.id} number={entry.number} />
                </div>
              </div>
            ))}
          </div>
        ))}
      <UndoToast toast={undo.toast} duration={UNDO_MS} onClose={undo.close} />
      {list.length > visible.length && (
        <button type="button" className="btn" onClick={() => setAll(true)}>
          {t("manga.showAll", { count: list.length })}
        </button>
      )}
    </div>
  );
}
