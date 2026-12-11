import type { ReactNode } from "react";
import type { MangaLibraryItem, NovelProgress } from "../../api";
import { ProgressTrack } from "../../components/ProgressTrack";
import { PosterCard } from "../../components/PosterCard";
import { useT } from "../../i18n";
import { mangaFormat } from "../../lib/mangaFormat";
import { novelLibraryText } from "../../lib/mangaNovel";
import { mangaPill, mangaProgressCounts } from "../../lib/mangaPill";
import { readOutOfTotal } from "../../lib/mangaLibrary";

/**
 * A manga library item drawn like the anime Library card: "Cap N" / "Vol N" pill
 * top-left (`chip lib-ep-pill`, no format chip), the translated format joined to
 * the meta line, overflow menu in the `corner` slot, unread count bottom-left, and a ProgressTrack with real counts as the
 * footer. `menu` is the card's overflow `Menu` (wrapped in `.card-menu-wrap`).
 */
export function MangaPosterCard({
  item,
  novel,
  menu,
  onOpen,
}: {
  item: MangaLibraryItem;
  /** Novel counter when the title is a novel: replaces chapter counts everywhere. */
  novel?: NovelProgress | null;
  menu?: ReactNode;
  /** Gets the `.poster` element for the cover-grow animation. */
  onOpen: (poster?: HTMLElement | null) => void;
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
      meta={meta}
      onActivate={onOpen}
      corner={
        <>
          {pill && (
            <span className="chip lib-ep-pill">
              {t(pill.kind === "volume" ? "manga.volPill" : "manga.chPill", { number: pill.number })}
            </span>
          )}
          {menu && <div className="card-menu-wrap">{menu}</div>}
        </>
      }
      badge={
        item.unread > 0 ? (
          <span aria-label={t("mlib.unreadAria", { count: item.unread })}>{item.unread}</span>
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
