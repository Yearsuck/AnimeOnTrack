import { useEffect, useState } from "react";
import {
  mangaGetLanguages,
  mangaListFollowed,
  mangaSearch,
  mangaSetLanguages,
  type CatalogManga,
  type Manga,
} from "../../api";
import { useT } from "../../i18n";
import { rememberCover } from "../../lib/coverOrigin";
import { MangaCover, MangaGridSkeleton } from "./MangaCover";

/** Entrance staggers are capped so a long list never waits on its tail (8 x 30ms). */
const stagger = (i: number) => ({ "--i": Math.min(i, 8) }) as React.CSSProperties;
const coverOf = (el: HTMLElement) => el.querySelector(".manga-cover");

function LoadFailed({ onRetry }: { onRetry: () => void }) {
  const t = useT();
  return (
    <div className="empty" role="alert">
      <p>{t("manga.loadFailed")}</p>
      <button type="button" className="btn btn-primary" onClick={onRetry}>
        {t("reader.retry")}
      </button>
    </div>
  );
}

const LANGUAGE_CHOICES = ["es,en", "es", "en"] as const;

export function MangaLibrary({
  version,
  onOpen,
  onSearch,
}: {
  version: number;
  onOpen: (anilistId: number) => void;
  onSearch: () => void;
}) {
  const t = useT();
  const [items, setItems] = useState<Manga[] | null>(null);
  const [failed, setFailed] = useState(false);
  const [attempt, setAttempt] = useState(0);
  const [languages, setLanguages] = useState("es,en");
  useEffect(() => {
    mangaListFollowed().then(
      (list) => {
        setFailed(false);
        setItems(list);
      },
      (err) => {
        console.error("manga library failed", err);
        setFailed(true);
        setItems((prev) => prev ?? []);
      }
    );
    mangaGetLanguages().then(setLanguages, () => {});
  }, [version, attempt]);

  function choose(value: string) {
    setLanguages(value);
    mangaSetLanguages(value).catch((err) => console.error("manga languages not saved", err));
  }

  if (!items) return <MangaGridSkeleton label={t("common.loading")} />;
  return (
    <>
      <div className="manga-languages">
        <span className="manga-meta">{t("manga.languages")}</span>
        <div className="seg">
          {LANGUAGE_CHOICES.map((value) => (
            <button
              key={value}
              type="button"
              className={`seg-btn${languages === value ? " active" : ""}`}
              aria-pressed={languages === value}
              onClick={() => choose(value)}
            >
              {value.toUpperCase().replace(",", " + ")}
            </button>
          ))}
        </div>
      </div>
      {failed && !items.length ? (
        <LoadFailed onRetry={() => setAttempt((n) => n + 1)} />
      ) : !items.length ? (
        <div className="empty">
          <p>{t("manga.noneFollowed")}</p>
          <button type="button" className="btn btn-primary" onClick={onSearch}>
            {t("manga.find")}
          </button>
        </div>
      ) : (
        <div className="manga-grid">
          {items.map((manga, i) => (
            <button
              key={manga.id}
              type="button"
              className="manga-card manga-enter"
              style={stagger(i)}
              onClick={(e) => {
                rememberCover(coverOf(e.currentTarget));
                onOpen(manga.anilist_id);
              }}
            >
              <MangaCover url={manga.cover_url} title={manga.title} country={manga.country} />
              <span>{manga.title}</span>
            </button>
          ))}
        </div>
      )}
    </>
  );
}

export function MangaSearch({
  query,
  onQuery,
  onOpen,
}: {
  query: string;
  onQuery: (query: string) => void;
  onOpen: (anilistId: number) => void;
}) {
  const t = useT();
  const [results, setResults] = useState<CatalogManga[] | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [attempt, setAttempt] = useState(0);

  // Searches as you type, once the typing pauses.
  useEffect(() => {
    const text = query.trim();
    let cancelled = false;
    setError(null);
    if (text.length < 2) {
      setResults(null);
      setBusy(false);
      return;
    }
    setBusy(true);
    const timer = setTimeout(() => {
      mangaSearch(text)
        .then(
          (found) => !cancelled && setResults(found),
          (err) => !cancelled && setError(String(err))
        )
        .finally(() => !cancelled && setBusy(false));
    }, 450);
    return () => {
      cancelled = true;
      clearTimeout(timer);
    };
  }, [query, attempt]);

  return (
    <>
      <input
        type="search"
        className="manga-search"
        data-shortcut-search
        value={query}
        onChange={(e) => onQuery(e.target.value)}
        placeholder={t("manga.searchPlaceholder")}
        aria-label={t("manga.searchPlaceholder")}
      />
      {error && (
        <div className="empty" role="alert">
          <p>{t(/rate-limited/i.test(error) ? "manga.busy" : "manga.searchFailed")}</p>
          <button type="button" className="btn btn-primary" onClick={() => setAttempt((n) => n + 1)}>
            {t("reader.retry")}
          </button>
        </div>
      )}
      {busy && !results && <MangaGridSkeleton label={t("common.loading")} count={6} />}
      {busy && results && (
        <p className="manga-meta" role="status">
          {t("common.loading")}
        </p>
      )}
      {!busy && !error && results && !results.length && (
        <div className="empty">
          <p>{t("manga.noResults")}</p>
          <button type="button" className="btn btn-primary" onClick={() => onQuery("")}>
            {t("manga.clearSearch")}
          </button>
        </div>
      )}
      <div className="manga-grid">
        {results?.map((manga, i) => (
          <button
            key={manga.id}
            type="button"
            className="manga-card manga-enter"
            style={stagger(i)}
            onClick={(e) => {
              rememberCover(coverOf(e.currentTarget));
              onOpen(manga.id);
            }}
          >
            <MangaCover url={manga.cover_url} title={manga.title} country={manga.country} />
            <span>{manga.title}</span>
          </button>
        ))}
      </div>
    </>
  );
}
