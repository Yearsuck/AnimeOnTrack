import type { ReactNode } from "react";
import type { Manga } from "../../api";
import { useT } from "../../i18n";
import { firstUnread } from "../../lib/novelChapters";
import { useNovelChapters } from "../../lib/useNovelChapters";
import { NovelChapters } from "./NovelChapters";
import { NovelProgressPanel } from "./NovelProgress";

/**
 * What a followed light novel adds to its title page: progress and "continue" right under the
 * header, then `children`, then the chapters. One list feeds both, so they agree on the language.
 */
export function NovelSection({
  manga,
  version,
  onComplete,
  onChanged,
  onOpen,
  children,
}: {
  manga: Manga;
  version: number;
  onComplete: () => void;
  onChanged: () => void;
  onOpen: (number: string) => void;
  children: ReactNode;
}) {
  const t = useT();
  const novel = useNovelChapters(manga.id);
  const next = firstUnread(novel.entries);
  return (
    <>
      <NovelProgressPanel
        key={manga.id}
        version={version}
        manga={manga}
        onComplete={onComplete}
        onChanged={onChanged}
        action={
          next && (
            <button type="button" className="btn btn-primary" onClick={() => onOpen(next.number)}>
              {t(novel.entries.some((e) => e.read) ? "novel.continue" : "novel.readChapter", { number: next.number })}
            </button>
          )
        }
      />
      {children}
      <NovelChapters manga={manga} version={version} novel={novel} onOpen={onOpen} />
    </>
  );
}
