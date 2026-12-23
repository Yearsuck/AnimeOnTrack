import { useEffect, useRef } from "react";
import { listen } from "@tauri-apps/api/event";

/** Calls back with the key of a stored web answer that was just replaced by a newer one. */
export function useWebCacheRefresh(onKey: (key: string) => void) {
  const latest = useRef(onKey);
  latest.current = onKey;
  useEffect(() => {
    const unlisten = listen<string>("web-cache-refreshed", (e) => latest.current(e.payload));
    return () => {
      unlisten.then((off) => off()).catch(() => {});
    };
  }, []);
}
