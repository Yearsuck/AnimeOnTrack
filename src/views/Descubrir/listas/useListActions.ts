import { useState } from "react";
import {
  deleteSeries,
  linkCatalogSeries,
  promoteDiscarded,
  reclassifySeries,
  setBacklogStatus,
  startWatching,
} from "../../../api";
import type { Series } from "../../../types";

/** What can be done with a title of the lists. The card and the row each decide where to offer it. */
export function useListActions(series: Series, onChanged: () => void) {
  const [starting, setStarting] = useState(false);
  const [linking, setLinking] = useState(false);
  const [noMatch, setNoMatch] = useState(false);

  const then = (action: () => Promise<unknown>) => async () => {
    await action();
    onChanged();
  };

  return {
    starting,
    linking,
    /** No site has the title: said after `start`. */
    noMatch,
    start: async () => {
      setStarting(true);
      setNoMatch(false);
      try {
        const outcome = await startWatching(series.id);
        if (outcome.type === "NoMatch") {
          setNoMatch(true);
        } else {
          onChanged();
        }
      } finally {
        setStarting(false);
      }
    },
    retryLink: async () => {
      setLinking(true);
      try {
        await linkCatalogSeries(series.id);
      } finally {
        setLinking(false);
        onChanged();
      }
    },
    discard: then(() => setBacklogStatus(series.id, "discarded")),
    recoverDiscarded: then(() => promoteDiscarded(series.id)),
    moveToWant: then(() => reclassifySeries(series.id, "Want")),
    removeFromLists: then(() => reclassifySeries(series.id, "None")),
    deleteCompletely: then(() => deleteSeries(series.id)),
  };
}
