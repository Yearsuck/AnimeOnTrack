import { useT } from "../../../i18n";
import { isUnlinkedCatalogRow } from "../../../lib/catalogLink";
import { initials, resolveCoverUrl, useCoverFailure } from "../../../lib/posterFallback";
import { formatLabel } from "../../../lib/formatLabel";
import { posterMetaLine } from "../../../components/PosterCard";
import type { Series } from "../../../types";
import { OverflowMenu } from "../components";
import type { ListTab, ListasEntry } from "./types";
import { useListActions } from "./useListActions";
import { genreLine } from "../../../lib/genreLabel";
import { Icon } from "../../../components/Icon";

export interface ListasDenseRowProps {
  entry: ListasEntry;
  activeTab: ListTab;
  selectMode: boolean;
  isSelected: boolean;
  onToggleSelect: () => void;
  onOpenSeries: (s: Series) => void;
  onChanged: () => void;
}

export function ListasDenseRow({
  entry,
  activeTab,
  selectMode,
  isSelected,
  onToggleSelect,
  onOpenSeries,
  onChanged,
}: ListasDenseRowProps) {
  const t = useT();
  const { series, meta } = entry;
  const unlinked = isUnlinkedCatalogRow(series);

  const actions = useListActions(series, onChanged);

  // Cover fallback
  const coverUrlCandidate = meta?.cover_url ?? series.cover_url;
  const resolvedCover = resolveCoverUrl(coverUrlCandidate);
  const [failed, markFailed] = useCoverFailure(coverUrlCandidate);
  const showFallback = !resolvedCover || failed;

  const year = meta?.start_date
    ? new Date(meta.start_date * 1000).getUTCFullYear()
    : null;

  const metaLine = posterMetaLine(t, {
    episodes: meta?.episodes ?? series.site_episode_count,
    airing: meta?.status === "RELEASING" || series.is_airing,
    score: meta?.score,
  });

  return (
    <div className={`listas-dense-row-item${isSelected ? " selected" : ""}`}>
      {/* Selection checkbox: only while selecting, like Mi biblioteca. */}
      {selectMode && (
        <button
          type="button"
          className={`listas-select-checkbox-btn${isSelected ? " checked" : ""}`}
          onClick={onToggleSelect}
          aria-label={t("discover.listas.selectItemAria", { title: series.title })}
          aria-pressed={isSelected}
        >
          {isSelected && <Icon name="check" />}
        </button>
      )}

      {/* Thumbnail */}
      <div
        className="listas-dense-thumb"
        onClick={() => onOpenSeries(series)}
        role="button"
        tabIndex={0}
        onKeyDown={(e) => {
          if (e.key === "Enter" || e.key === " ") {
            e.preventDefault();
            onOpenSeries(series);
          }
        }}
      >
        {showFallback ? (
          <div className="listas-dense-thumb-fallback" aria-hidden="true">
            {initials(series.title)}
          </div>
        ) : (
          <img
            src={resolvedCover!}
            alt={series.title}
            loading="lazy"
            decoding="async"
            onError={markFailed}
          />
        )}
      </div>

      {/* Main details */}
      <div className="listas-dense-main">
        <div className="listas-dense-title-row">
          <button
            type="button"
            className="listas-dense-title"
            onClick={() => onOpenSeries(series)}
            title={series.title}
          >
            {series.title}
          </button>

          {meta?.format && <span className="listas-format-badge">{formatLabel(t, meta.format)}</span>}
        </div>

        <div className="listas-dense-details">
          {year != null && <span>{year}</span>}
          {metaLine && <span>{metaLine}</span>}
          {meta?.genres && meta.genres.length > 0 && (
            <span className="muted-2">{genreLine(t, meta.genres, 4)}</span>
          )}
          {unlinked && (
            <span className="listas-unlinked-tag" title={t("discover.notFoundYetTitle")}>
              {t("discover.listas.unlinkedBadge")}
            </span>
          )}
          {actions.notice && (
            <span className="text-danger text-xs" role="alert">{t(actions.notice)}</span>
          )}
        </div>
      </div>

      {/* Row action buttons */}
      <div className="listas-dense-actions">
        {activeTab === "want" && (
          <>
            <button
              type="button"
              className="btn btn-sm btn-primary"
              disabled={actions.starting || actions.linking}
              onClick={actions.start}
            >
              {actions.starting ? t("common.saving") : t("discover.startWatching")}
            </button>
            <button
              type="button"
              className="btn btn-sm"
              onClick={actions.discard}
            >
              {t("discover.discard")}
            </button>
          </>
        )}

        {activeTab === "discarded" && (
          <button
            type="button"
            className="btn btn-sm btn-primary"
            onClick={actions.recoverDiscarded}
          >
            {t("discover.moveToWant")}
          </button>
        )}

        {activeTab === "watched" && (
          <button
            type="button"
            className="btn btn-sm btn-ghost"
            onClick={actions.removeFromLists}
          >
            {t("discover.markUnwatched")}
          </button>
        )}

        <OverflowMenu
          label={t("discover.moreActions")}
          items={[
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
      </div>
    </div>
  );
}
