import { useState } from "react";
import {
  deleteSeries,
  linkCatalogSeries,
  promoteDiscarded,
  reclassifySeries,
  setBacklogStatus,
  startWatching,
} from "../../../api";
import type { MessageKey } from "../../../i18n";
import { linkNotice } from "../../../lib/catalogLink";
import type { Series } from "../../../types";

/** What can be done with a title of the lists. The card and the row each decide where to offer it. */
export function useListActions(series: Series, onChanged: () => void) {
  const [starting, setStarting] = useState(false);
  const [linking, setLinking] = useState(false);
  const [notice, setNotice] = useState<MessageKey | null>(null);

  const then = (action: () => Promise<unknown>) => async () => {
    await action();
    onChanged();
  };

  return {
    starting,
    linking,
    /** Why `start` or `retryLink` did nothing: no site has the title, or none could be asked. */
    notice,
    start: async () => {
      setStarting(true);
      setNotice(null);
      try {
        const outcome = await startWatching(series.id);
        setNotice(linkNotice(outcome.type));
        if (outcome.type !== "NoMatch") onChanged();
      } catch (e) {
        console.error("startWatching failed for", series.id, e);
        setNotice(linkNotice("failed"));
      } finally {
        setStarting(false);
      }
    },
    retryLink: async () => {
      setLinking(true);
      setNotice(null);
      try {
        const outcome = await linkCatalogSeries(series.id);
        setNotice(linkNotice(outcome.type));
        if (outcome.type !== "NoMatch") onChanged();
      } catch (e) {
        console.error("linkCatalogSeries failed for", series.id, e);
        setNotice(linkNotice("failed"));
      } finally {
        setLinking(false);
      }
    },
    discard: then(() => setBacklogStatus(series.id, "discarded")),
    recoverDiscarded: then(() => promoteDiscarded(series.id)),
    moveToWant: then(() => reclassifySeries(series.id, "Want")),
    removeFromLists: then(() => reclassifySeries(series.id, "None")),
    deleteCompletely: then(() => deleteSeries(series.id)),
  };
}
