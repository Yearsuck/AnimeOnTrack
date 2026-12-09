import { useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";
import {
  mangaChapters,
  mangaDetail,
  mangaFollow,
  mangaGetLanguages,
  mangaListFollowed,
  mangaRefresh,
  mangaSetRead,
  mangaUnfollow,
  openEpisode,
  type Manga,
  type MangaDetail as Detail,
} from "../../api";
import { useT } from "../../i18n";
import { parseDescription } from "../../lib/anilistDescription";
import { chapterList, nextUnread, parseLanguages, type ChapterEntry } from "../../lib/mangaChapters";
import { CheckMark } from "../../components/CheckMark";
import { takeCoverOrigin } from "../../lib/coverOrigin";
import { flipDelta, flipTransform } from "../../lib/flip";
import { readFraction } from "../../lib/mangaProgress";
import { pop, prefersReducedMotion } from "../../lib/motion";
import { mangaFormat } from "../../lib/mangaFormat";
import { MangaCover } from "./MangaCover";

const FIRST_CHAPTERS = 60;
/** AniList lists every translation; only the languages this app offers are shown. */
const LINK_LANGUAGES = new Set(["Spanish", "English", "Japanese", null]);

export function MangaDetail({
  anilistId,
  version,
  onBack,
  onRead,
  onChanged,
}: {
  anilistId: number;
  /** Bumped when reading progress or chapters changed elsewhere. */
  version: number;
  onBack: () => void;
  onRead: (manga: Manga, number: string) => void;
  onChanged: () => void;
}) {
  const t = useT();
  const [manga, setManga] = useState<Manga | null>(null);
  const [detail, setDetail] = useState<Detail | null>(null);
  const [detailFailed, setDetailFailed] = useState(false);
  const [list, setList] = useState<ChapterEntry[]>([]);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [asking, setAsking] = useState(false);
  const [lastRead, setLastRead] = useState("");
  const [all, setAll] = useState(false);
  const [fullText, setFullText] = useState(false);
  const coverRef = useRef<HTMLDivElement>(null);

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

  const reload = useCallback(async () => {
    const followed = (await mangaListFollowed()).find((m) => m.anilist_id === anilistId) ?? null;
    setManga(followed);
    if (!followed) {
      setList([]);
      return;
    }
    const [data, languages] = await Promise.all([mangaChapters(followed.id), mangaGetLanguages()]);
    setList(chapterList(data.chapters, data.read, parseLanguages(languages)));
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
  const kind = mangaFormat(manga?.country ?? detail?.manga.country);
  const meta = [kind ? t(`manga.format.${kind}`) : null, detail?.manga.start_year].filter(Boolean).join(" · ");
  const next = nextUnread(list);
  const readCount = list.filter((c) => c.read).length;
  const visible = all ? list : list.slice(0, FIRST_CHAPTERS);
  // Spoilers are left out; tapping the synopsis unfolds it.
  const synopsis = parseDescription(detail?.description)
    .map((paragraph) => paragraph.map((s) => (s.spoiler ? "" : s.text)).join(""))
    .join("\n\n");

  const links = detail?.official_links.filter((link) => LINK_LANGUAGES.has(link.language)) ?? [];

  return (
    <div className="manga-detail">
      <button type="button" className="btn btn-ghost manga-back" onClick={onBack}>
        ‹ {t("manga.back")}
      </button>
      {error && (
        <p className="manga-error" role="alert">
          {/rate-limited/i.test(error) ? t("manga.busy") : error}{" "}
          <button type="button" className="btn btn-sm" onClick={() => reload().then(() => setError(null), (err) => setError(String(err)))}>
            {t("reader.retry")}
          </button>
        </p>
      )}
      <div className="manga-head">
        <MangaCover url={cover} title={title} country={manga?.country ?? detail?.manga.country} coverRef={coverRef} />
        <div className="manga-head-text">
          <h1>{title || t("common.loading")}</h1>
          <span className="manga-meta">{meta}</span>
        </div>
      </div>

      {manga && (
        <div className="manga-progress" role="progressbar" aria-valuemin={0} aria-valuemax={list.length} aria-valuenow={readCount} aria-label={t("manga.progress", { read: readCount, total: list.length })}>
          <span className="manga-progress-fill" style={{ transform: `scaleX(${readFraction(readCount, list.length)})` }} />
          <span className="manga-meta manga-progress-label">{t("manga.progress", { read: readCount, total: list.length })}</span>
        </div>
      )}

      {manga ? (
        <div className="manga-actions">
          {next && (
            <button type="button" className="btn btn-primary manga-main-action" onClick={() => open(next)}>
              {t("manga.continue", { number: next.number })}
            </button>
          )}
          <button type="button" className="btn" disabled={busy} onClick={() => run(() => mangaRefresh(manga.id))}>
            {t("common.refresh")}
          </button>
          <button type="button" className="btn btn-ghost" disabled={busy} onClick={() => run(() => mangaUnfollow(manga.id))}>
            {t("manga.unfollow")}
          </button>
        </div>
      ) : asking ? (
        <form
          className="manga-actions"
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
        <div className="manga-actions">
          <button type="button" className="btn btn-primary manga-main-action" onClick={() => setAsking(true)}>
            {t("manga.follow")}
          </button>
        </div>
      )}

      {synopsis && (
        <button
          type="button"
          className={`manga-description${fullText ? " open" : ""}`}
          aria-expanded={fullText}
          onClick={() => setFullText((v) => !v)}
        >
          {synopsis}
        </button>
      )}
      {detailFailed && !detail && <p className="manga-meta">{t("manga.noInfo")}</p>}

      {!!links.length && (
        <div className="manga-links">
          <span className="manga-meta">{t("manga.official")}</span>
          {links.map((link) => (
            <button key={link.url} type="button" className="btn btn-sm" onClick={() => openEpisode(link.url)}>
              {link.site}
              {link.language ? ` · ${link.language}` : ""}
            </button>
          ))}
        </div>
      )}

      {manga && (
        <>
          <h2>{t("manga.chapters")}</h2>
          {!list.length &&
            (busy ? (
              <p className="manga-meta">{t("common.loading")}</p>
            ) : (
              <div className="empty">
                <p>{t("manga.noChapters")}</p>
                <button type="button" className="btn btn-primary" onClick={() => run(() => mangaRefresh(manga.id))}>
                  {t("common.refresh")}
                </button>
              </div>
            ))}
          <ul className="manga-chapter-list">
            {visible.map((entry, i) => (
              <li key={entry.number} className={`manga-enter${entry.read ? " read" : ""}`} style={{ "--i": Math.min(i, 12) } as React.CSSProperties}>
                <button type="button" className="manga-chapter" onClick={() => open(entry)}>
                  <strong>{t("reader.chapter", { number: entry.number })}</strong>
                  <span className="manga-meta">
                    {entry.chapter.language.toUpperCase()}
                    {entry.chapter.external_url
                      ? ` · ${t("manga.external")}`
                      : entry.chapter.group_name
                        ? ` · ${entry.chapter.group_name}`
                        : ""}
                  </span>
                </button>
                <button
                  type="button"
                  className="btn btn-ghost manga-read-toggle"
                  disabled={busy}
                  aria-pressed={entry.read}
                  aria-label={t(entry.read ? "manga.markUnread" : "manga.markRead", { number: entry.number })}
                  onClick={(e) => {
                    if (!entry.read) pop(e.currentTarget.querySelector<HTMLElement>(".manga-tick"));
                    run(() => mangaSetRead(manga.id, entry.number, !entry.read));
                  }}
                >
                  <span className={`manga-tick${entry.read ? " on" : ""}`}>
                    <CheckMark />
                  </span>
                </button>
              </li>
            ))}
          </ul>
          {list.length > visible.length && (
            <button type="button" className="btn" onClick={() => setAll(true)}>
              {t("manga.showAll", { count: list.length })}
            </button>
          )}
        </>
      )}
    </div>
  );
}
