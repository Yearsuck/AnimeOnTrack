import type { ReactNode } from "react";
import type { Manga, MangaLibraryItem, NovelProgress } from "../../api";
import { ProgressTrack } from "../../components/ProgressTrack";
import { PosterCard } from "../../components/PosterCard";
import { useT } from "../../i18n";
import { mangaFormat } from "../../lib/mangaFormat";
import { novelLibraryText } from "../../lib/mangaNovel";
import { mangaPill, mangaProgressCounts } from "../../lib/mangaPill";
import { readOutOfTotal } from "../../lib/mangaLibrary";
import { warmOnIntent } from "../../lib/warmChapter";

/**
 * A manga in Mi biblioteca, drawn like the anime card: "Cap N" / "Vol N" pill, overflow menu,
 * "Leer" on hover, genres, format and counts, and the progress bar. The unread count sits
 * bottom-left.
 */
export function MangaPosterCard({
  item,
  novel,
  menu,
  selectable = false,
  selected = false,
  onOpen,
  onRead,
}: {
  item: MangaLibraryItem;
  /** Novel counter when the title is a novel: replaces chapter counts everywhere. */
  novel?: NovelProgress | null;
  menu?: ReactNode;
  selectable?: boolean;
  selected?: boolean;
  onOpen: () => void;
  onRead: (manga: Manga, number: string) => void;
}) {
  const t = useT();
  const { manga } = item;
  const kind = mangaFormat(manga.country, manga.format);
  const pill = mangaPill(item, novel);
  const { value, max } = mangaProgressCounts(item, novel);
  const progressText = novel ? novelLibraryText(t, novel) : readOutOfTotal(item);
  const meta = [kind ? t(`manga.format.${kind}`) : "", progressText].filter(Boolean).join(" · ");
  const ariaKey = novel?.unit === "volume" ? "mlib.progressAriaVolumes" : "mlib.progressAria";

  return (
    <PosterCard
      title={manga.title}
      coverUrl={manga.cover_url}
      genres={manga.genres ?? []}
      meta={meta}
      selectable={selectable}
      selected={selected}
      onActivate={() => onOpen()}
      corner={
        <>
          {pill && (
            <span className="chip lib-ep-pill">
              {t(pill.kind === "volume" ? "manga.volPill" : "manga.chPill", { number: pill.number })}
            </span>
          )}
          {menu && !selectable && <div className="card-menu-wrap">{menu}</div>}
        </>
      }
      badge={
        item.unread > 0 ? (
          <span aria-label={t("mlib.unreadAria", { count: item.unread })}>{item.unread}</span>
        ) : undefined
      }
      action={
        !novel && item.next_number ? (
          <button type="button" className="btn btn-primary btn-sm" onClick={() => onRead(manga, item.next_number!)} {...warmOnIntent(manga, item.next_number)}>
            {t("manga.home.readNext", { number: item.next_number })}
          </button>
        ) : undefined
      }
      footer={
        max > 0 ? (
          <ProgressTrack
            className="lib-progress"
            label={t(ariaKey, { title: manga.title, read: value, total: max })}
            value={value}
            max={max}
          />
        ) : undefined
      }
    />
  );
}
