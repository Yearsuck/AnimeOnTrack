import { useEffect, useState } from "react";
import {
  mangaGetLanguages,
  mangaListFollowed,
  mangaPending,
  mangaSearch,
  mangaSetLanguages,
  type CatalogManga,
  type Manga,
  type PendingManga,
} from "../../api";
import { useT } from "../../i18n";
import { MangaCover } from "./MangaCover";

/** Followed manga with unread chapters. */
export function MangaPendingList({
  version,
  onOpen,
  onRead,
  onSearch,
}: {
  version: number;
  onOpen: (anilistId: number) => void;
  onRead: (manga: Manga, number: string) => void;
  onSearch: () => void;
}) {
  const t = useT();
  const [items, setItems] = useState<PendingManga[] | null>(null);
  useEffect(() => {
    mangaPending().then(setItems, (err) => {
      console.error("manga pending failed", err);
      setItems([]);
    });
  }, [version]);

  if (!items) return <p className="empty">{t("common.loading")}</p>;
  if (!items.length) {
    return (
      <div className="empty">
        <p>{t("manga.nothingPending")}</p>
        <button type="button" className="btn btn-primary" onClick={onSearch}>
          {t("manga.find")}
        </button>
      </div>
    );
  }
  return (
    <ul className="manga-rows">
      {items.map(({ manga, next_number, unread }) => (
        <li key={manga.id}>
          <button type="button" className="manga-row" onClick={() => onOpen(manga.anilist_id)}>
            <MangaCover url={manga.cover_url} title={manga.title} />
            <span className="manga-row-text">
              <strong>{manga.title}</strong>
              <span className="manga-meta">{t("manga.pendingLine", { number: next_number, count: unread })}</span>
            </span>
          </button>
          <button type="button" className="btn btn-primary manga-read" onClick={() => onRead(manga, next_number)}>
            {t("manga.read")}
          </button>
        </li>
      ))}
    </ul>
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
  const [languages, setLanguages] = useState("es,en");
  useEffect(() => {
    mangaListFollowed().then(setItems, () => setItems([]));
    mangaGetLanguages().then(setLanguages, () => {});
  }, [version]);

  function choose(value: string) {
    setLanguages(value);
    mangaSetLanguages(value).catch((err) => console.error("manga languages not saved", err));
  }

  if (!items) return <p className="empty">{t("common.loading")}</p>;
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
      {!items.length ? (
        <div className="empty">
          <p>{t("manga.noneFollowed")}</p>
          <button type="button" className="btn btn-primary" onClick={onSearch}>
            {t("manga.find")}
          </button>
        </div>
      ) : (
        <div className="manga-grid">
          {items.map((manga) => (
            <button key={manga.id} type="button" className="manga-card" onClick={() => onOpen(manga.anilist_id)}>
              <MangaCover url={manga.cover_url} title={manga.title} />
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
      {busy && <p className="manga-meta" role="status">{t("common.loading")}</p>}
      {!busy && results && !results.length && <p className="empty">{t("manga.noResults")}</p>}
      <div className="manga-grid">
        {results?.map((manga) => (
          <button key={manga.id} type="button" className="manga-card" onClick={() => onOpen(manga.id)}>
            <MangaCover url={manga.cover_url} title={manga.title} />
            <span>{manga.title}</span>
          </button>
        ))}
      </div>
    </>
  );
}
