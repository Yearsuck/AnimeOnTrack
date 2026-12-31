import { useT } from "../../../i18n";
import { isUnlinkedCatalogRow } from "../../../lib/catalogLink";
import { PosterCard, posterMetaLine } from "../../../components/PosterCard";
import type { Series } from "../../../types";
import { OverflowMenu } from "../components";
import type { ListTab, ListasEntry } from "./types";
import { useListActions } from "./useListActions";

export interface ListasCardProps {
  entry: ListasEntry;
  activeTab: ListTab;
  selectMode: boolean;
  isSelected: boolean;
  onToggleSelect: () => void;
  onOpenSeries: (s: Series) => void;
  onChanged: () => void;
}

// Same poster card as Explorar (components/PosterCard): format chip top-left,
// overflow menu top-right, the tab's main action on hover at the poster foot.
// Outside selection mode the card opens the series; inside it, it toggles.
export function ListasCard({
  entry,
  activeTab,
  selectMode,
  isSelected,
  onToggleSelect,
  onOpenSeries,
  onChanged,
}: ListasCardProps) {
  const t = useT();
  const { series, meta } = entry;
  const unlinked = isUnlinkedCatalogRow(series);

  const actions = useListActions(series, onChanged);

  const airing = meta?.status === "RELEASING" || series.is_airing;
  const metaLine = posterMetaLine(t, {
    episodes: meta?.episodes ?? series.site_episode_count,
    airing,
    score: meta?.score,
  });

  const action =
    activeTab === "want" ? (
      <button
        type="button"
        className="btn btn-sm btn-primary"
        disabled={actions.starting || actions.linking}
        onClick={actions.start}
      >
        {actions.starting ? t("common.saving") : t("discover.startWatching")}
      </button>
    ) : activeTab === "discarded" ? (
      <button
        type="button"
        className="btn btn-sm btn-primary"
        onClick={actions.recoverDiscarded}
      >
        {t("discover.moveToWant")}
      </button>
    ) : (
      <button
        type="button"
        className="btn btn-sm"
        onClick={actions.removeFromLists}
      >
        {t("discover.markUnwatched")}
      </button>
    );

  const menu = selectMode ? null : (
    <OverflowMenu
      label={t("discover.moreActions")}
      items={[
        ...(activeTab === "want"
          ? [
              {
                label: t("discover.discard"),
                onClick: actions.discard,
              },
            ]
          : []),
        ...(activeTab === "watched"
          ? [
              {
                label: t("discover.moveToWantFromWatched"),
                onClick: actions.moveToWant,
              },
            ]
          : []),
        ...(unlinked
          ? [
              {
                label: actions.linking ? t("discover.searchingBtn") : t("discover.searchOnSite"),
                onClick: actions.retryLink,
              },
            ]
          : []),
        {
          label: t("discover.viewDetails"),
          onClick: () => onOpenSeries(series),
        },
        ...(activeTab === "want"
          ? [
              {
                label: t("discover.removeFromList"),
                danger: true,
                onClick: actions.removeFromLists,
              },
            ]
          : []),
        ...(activeTab === "discarded"
          ? [
              {
                label: t("discover.deleteCompletely"),
                danger: true,
                onClick: actions.deleteCompletely,
              },
            ]
          : []),
      ]}
    />
  );

  return (
    <PosterCard
      title={series.title}
      coverUrl={meta?.cover_url ?? series.cover_url}
      format={meta?.format}
      genres={meta?.genres ?? []}
      meta={metaLine}
      selectable={selectMode}
      selected={selectMode && isSelected}
      onActivate={selectMode ? onToggleSelect : () => onOpenSeries(series)}
      corner={menu}
      action={action}
      footer={
        actions.notice ? <div className="text-danger text-xs" role="alert">{t(actions.notice)}</div> : null
      }
    />
  );
}
