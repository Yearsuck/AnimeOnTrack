import { Fragment, useCallback, useEffect, useMemo, useRef, useState } from "react";
import {
  novelChapters,
  novelSetSource,
  novelSetSourceMatch,
  novelSourceSearch,
  novelSources,
  type Manga,
  type NovelCandidate,
  type NovelChapterList,
  type NovelSourceState,
} from "../../api";
import { CheckMark } from "../../components/CheckMark";
import { useT } from "../../i18n";
import { firstUnread, groupByVolume, novelEntries, novelSourceName } from "../../lib/novelChapters";
import { novelSourceLabel } from "../../lib/novelSources";
import "../../styles/novel-reader.css";

const FIRST_CHAPTERS = 60;

/** Chapters of a light novel to read in the app, plus the panel to relink its text sources. */
export function NovelChapters({
  manga,
  version,
  onOpen,
}: {
  manga: Pick<Manga, "id" | "title">;
  /** Bumped when something outside (the reader) changed read marks. */
  version: number;
  onOpen: (number: string) => void;
}) {
  const t = useT();
  const [data, setData] = useState<NovelChapterList | null>(null);
  const [sources, setSources] = useState<NovelSourceState[]>([]);
  const [busy, setBusy] = useState(false);
  const [failed, setFailed] = useState(false);
  const [all, setAll] = useState(false);
  const [showSources, setShowSources] = useState(false);
  const [pickFor, setPickFor] = useState<string | null>(null);
  const [pickQuery, setPickQuery] = useState("");
  const [pickResults, setPickResults] = useState<NovelCandidate[] | null>(null);
  const [pickBusy, setPickBusy] = useState(false);
  const pickRun = useRef(0);
  const latest = useRef(0);

  const load = useCallback(async () => {
    const mine = ++latest.current;
    setBusy(true);
    setFailed(false);
    try {
      // The chapter list must not depend on the source list.
      const [list, states] = await Promise.all([novelChapters(manga.id), novelSources(manga.id).catch(() => [])]);
      if (mine !== latest.current) return;
      setData(list);
      setSources(states);
    } catch (err) {
      console.error("novel chapters failed", err);
      if (mine === latest.current) setFailed(true);
    } finally {
      if (mine === latest.current) setBusy(false);
    }
  }, [manga.id]);

  useEffect(() => {
    void load();
  }, [load, version]);

  const entries = useMemo(() => (data ? novelEntries(data) : []), [data]);
  const next = firstUnread(entries);
  const visible = all ? entries : entries.slice(0, FIRST_CHAPTERS);
  const groups = useMemo(() => groupByVolume(visible), [visible]);

  async function relink(state: NovelSourceState) {
    setBusy(true);
    try {
      await novelSetSource(manga.id, state.source, state.blocked);
    } catch (err) {
      console.error("novel source not saved", err);
    }
    await load();
  }

  function openPick(source: string) {
    pickRun.current++;
    setPickFor(pickFor === source ? null : source);
    setPickQuery(manga.title);
    setPickResults(null);
    setPickBusy(false);
  }

  function searchPick(source: string) {
    const query = pickQuery.trim();
    if (!query) return;
    const mine = ++pickRun.current;
    setPickBusy(true);
    novelSourceSearch(source, query).then(
      (found) => {
        if (mine !== pickRun.current) return;
        setPickResults(found);
        setPickBusy(false);
      },
      (err) => {
        console.error("novel source search failed", err);
        if (mine !== pickRun.current) return;
        setPickResults([]);
        setPickBusy(false);
      }
    );
  }

  async function pick(source: string, candidate: NovelCandidate) {
    pickRun.current++;
    setPickFor(null);
    setPickResults(null);
    setBusy(true);
    try {
      await novelSetSourceMatch(manga.id, source, candidate.id);
    } catch (err) {
      console.error("novel source match failed", err);
    }
    await load();
  }

  return (
    <section className="md-panel novel-chapters" aria-label={t("novel.chapters")}>
      <div className="novel-chapters-bar">
        {next && (
          <button type="button" className="btn btn-primary" onClick={() => onOpen(next.number)}>
            {t(entries.some((e) => e.read) ? "novel.continue" : "novel.readChapter", { number: next.number })}
          </button>
        )}
        <button type="button" className="btn btn-sm" disabled={busy} onClick={() => void load()}>
          {t(busy ? "novel.refreshing" : "novel.refresh")}
        </button>
        <button
          type="button"
          className="btn btn-ghost btn-sm"
          aria-expanded={showSources}
          onClick={() => setShowSources((v) => !v)}
        >
          {t(showSources ? "novel.sourcesHide" : "novel.sources")}
        </button>
      </div>

      {showSources && (
        <div className="novel-sources">
          <span className="manga-meta">{t("novel.sourcesTitle")}</span>
          {!sources.length && <p className="manga-meta">{t("novel.sourcesNone")}</p>}
          <ul className="manga-rows manga-sources">
            {sources.map((state) => {
              const name = novelSourceName(state.source);
              const label = novelSourceLabel(state);
              const picking = pickFor === state.source;
              return (
                <Fragment key={state.source}>
                  <li>
                    <span className={`manga-source-dot ${label}`} aria-hidden="true" />
                    <span className="manga-row-text">
                      <strong>{name}</strong>
                      <span className="manga-meta">
                        {state.language.toUpperCase()} · {t(`manga.sources.${label}`)}
                        {state.manual && label === "found" ? ` · ${t("manga.sources.manual")}` : ""}
                      </span>
                    </span>
                    <button
                      type="button"
                      className="btn btn-ghost btn-sm manga-source-toggle"
                      disabled={busy}
                      aria-label={t(state.blocked ? "manga.sources.relinkAria" : "manga.sources.unlinkAria", { name })}
                      onClick={() => void relink(state)}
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
                      {pickResults && !pickResults.length && <p className="manga-meta">{t("manga.sources.noResults")}</p>}
                      {pickResults && pickResults.length > 0 && (
                        <ul className="manga-source-pick-list">
                          {pickResults.map((candidate) => (
                            <li key={candidate.id}>
                              <button
                                type="button"
                                className="manga-source-pick-item"
                                disabled={busy}
                                aria-label={t("manga.sources.pick", { title: candidate.title, name })}
                                onClick={() => void pick(state.source, candidate)}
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
        </div>
      )}

      {failed && <p className="manga-meta" role="alert">{t("novel.loadFailed")}</p>}
      {!failed && busy && !data && <p className="manga-meta">{t("common.loading")}</p>}
      {data && !entries.length && !busy && !failed && <p className="manga-meta">{t("novel.noChapters")}</p>}

      {groups.map((group, i) => (
        <div key={`${group.volume ?? "none"}-${i}`} className="series-block novel-volume">
          {(group.volume || groups.length > 1) && (
            <h3 className="novel-volume-title">
              {group.volume ? t("novel.volume", { volume: group.volume }) : t("novel.noVolume")}
            </h3>
          )}
          {group.entries.map((entry) => (
            <div key={entry.number} className={`ep-row${entry.read ? " seen" : ""}`}>
              <span className="ep-num">{entry.number}</span>
              <div className="ep-main">
                <button
                  type="button"
                  className="ep-title chapter-open"
                  onClick={() => onOpen(entry.number)}
                  aria-label={t("novel.readChapter", { number: entry.number })}
                >
                  <span className="chapter-open-name">
                    {entry.chapter.title?.trim() || t("reader.chapter", { number: entry.number })}
                  </span>
                  <span className="ep-date">
                    {entry.chapter.language.toUpperCase()} · {novelSourceName(entry.chapter.source)}
                  </span>
                </button>
              </div>
              {entry.read && (
                <div className="ep-actions">
                  <span className="check on" role="img" aria-label={t("novel.readMark")}>
                    <CheckMark />
                  </span>
                </div>
              )}
            </div>
          ))}
        </div>
      ))}
      {entries.length > visible.length && (
        <button type="button" className="btn" onClick={() => setAll(true)}>
          {t("novel.showAll", { count: entries.length })}
        </button>
      )}
    </section>
  );
}
