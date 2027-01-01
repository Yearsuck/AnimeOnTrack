import { Fragment, useCallback, useEffect, useMemo, useRef, useState } from "react";
import {
  novelSetSource,
  novelSetSourceMatch,
  novelSourceSearch,
  novelSources,
  type Manga,
  type NovelCandidate,
  type NovelSourceState,
} from "../../api";
import { CheckMark } from "../../components/CheckMark";
import { useT } from "../../i18n";
import { groupByVolume, novelSourceName } from "../../lib/novelChapters";
import { novelSourceLabel } from "../../lib/novelSources";
import type { useNovelChapters } from "../../lib/useNovelChapters";
import { ChapterDownloadBar, ChapterDownloadControl, ChapterDownloadPanel, useDownloadMessage } from "./ChapterDownloads";
import "../../styles/novel-reader.css";

const FIRST_CHAPTERS = 60;

/** Chapters of a light novel to read in the app, plus the panel to relink its text sources. */
export function NovelChapters({
  manga,
  version,
  novel,
  onOpen,
}: {
  manga: Pick<Manga, "id" | "anilist_id" | "title">;
  /** Bumped when something outside (the reader) changed read marks. */
  version: number;
  /** The title's list, shared with the controls above. */
  novel: ReturnType<typeof useNovelChapters>;
  onOpen: (number: string) => void;
}) {
  const t = useT();
  const { list: data, failed, load: loadList, entries, languages, language, setLanguage } = novel;
  const [sources, setSources] = useState<NovelSourceState[]>([]);
  const [saving, setSaving] = useState(false);
  const [all, setAll] = useState(false);
  const [showSources, setShowSources] = useState(false);
  const [pickFor, setPickFor] = useState<string | null>(null);
  const [pickQuery, setPickQuery] = useState("");
  const [pickResults, setPickResults] = useState<NovelCandidate[] | null>(null);
  const [pickBusy, setPickBusy] = useState(false);
  const pickRun = useRef(0);
  /** Why the last change of a source was refused. */
  const [sourceError, setSourceError] = useState<string | null>(null);

  const busy = saving || !!data?.refreshing;

  const load = useCallback((refresh = true) => loadList(refresh).finally(() => setSaving(false)), [loadList]);

  // The hook loads the first time; `version` is for changes made outside (the reader).
  const seenVersion = useRef(version);
  useEffect(() => {
    if (seenVersion.current === version) return;
    seenVersion.current = version;
    void load();
  }, [load, version]);

  // The states change with every answer, and each answer renews the list.
  useEffect(() => {
    let cancelled = false;
    novelSources(manga.id).then(
      (states) => !cancelled && setSources(states),
      (err) => console.error("novel sources failed", err)
    );
    return () => {
      cancelled = true;
    };
  }, [manga.id, data]);

  const unread = useMemo(() => entries.filter((e) => !e.read).map((e) => e.number), [entries]);
  const { message: downloadMessage, download } = useDownloadMessage();
  const visible = all ? entries : entries.slice(0, FIRST_CHAPTERS);
  const groups = useMemo(() => groupByVolume(visible), [visible]);

  async function relink(state: NovelSourceState) {
    setSaving(true);
    setSourceError(null);
    try {
      await novelSetSource(manga.id, state.source, state.blocked);
    } catch (err) {
      console.error("novel source not saved", err);
      setSourceError(String(err));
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
    setSaving(true);
    setSourceError(null);
    try {
      await novelSetSourceMatch(manga.id, source, candidate.id);
    } catch (err) {
      console.error("novel source match failed", err);
      setSourceError(String(err));
    }
    await load();
  }

  return (
    <section className="md-panel novel-chapters" aria-label={t("novel.chapters")}>
      <div className="novel-chapters-bar">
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

      {languages.length > 1 && (
        <div className="seg novel-languages" role="group" aria-label={t("novel.language")}>
          {languages.map((l) => (
            <button
              key={l.language}
              type="button"
              className={`seg-btn${l.language === language ? " active" : ""}`}
              aria-pressed={l.language === language}
              onClick={() => setLanguage(l.language)}
            >
              {l.language.toUpperCase()} · {l.count}
            </button>
          ))}
        </div>
      )}

      {entries.length > 0 && <ChapterDownloadPanel manga={manga} numbers={unread} language={language} />}
      {downloadMessage && (
        <p className="dl-panel-msg" role="status">
          {downloadMessage}
        </p>
      )}

      {showSources && (
        <div className="novel-sources">
          <span className="manga-meta">{t("novel.sourcesTitle")}</span>
          {sourceError && (
            <p className="settings-error" role="alert">
              {sourceError}
            </p>
          )}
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
      {!failed && !entries.length && (busy || !data) && <p className="manga-meta">{t("novel.searching")}</p>}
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
              <div className="ep-actions">
                <ChapterDownloadControl manga={manga} number={entry.number} language={language} onDownload={download} />
                {entry.read && (
                  <span className="check on" role="img" aria-label={t("novel.readMark")}>
                    <CheckMark />
                  </span>
                )}
                <ChapterDownloadBar mangaId={manga.id} number={entry.number} language={language} />
              </div>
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
