import { useCallback, useEffect, useState } from "react";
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
  const meta = [manga?.country ?? detail?.manga.country, detail?.manga.start_year].filter(Boolean).join(" · ");
  const next = nextUnread(list);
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
          {/rate-limited/i.test(error) ? t("manga.busy") : error}
        </p>
      )}
      <div className="manga-head">
        <MangaCover url={cover} title={title} />
        <div className="manga-head-text">
          <h1>{title || t("common.loading")}</h1>
          <span className="manga-meta">{meta}</span>
        </div>
      </div>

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
          {!list.length && <p className="manga-meta">{busy ? t("common.loading") : t("manga.noChapters")}</p>}
          <ul className="manga-chapter-list">
            {visible.map((entry) => (
              <li key={entry.number} className={entry.read ? "read" : ""}>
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
                  onClick={() => run(() => mangaSetRead(manga.id, entry.number, !entry.read))}
                >
                  {entry.read ? "✓" : "○"}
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
