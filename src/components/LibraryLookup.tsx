import { useEffect, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { useT } from "../i18n";

interface Progress {
  done: number;
  total: number;
  title: string;
}

/** While the shows just added are looked up on the site: which one, and how many are left. */
export function LibraryLookup() {
  const t = useT();
  const [progress, setProgress] = useState<Progress | null>(null);
  useEffect(() => {
    const un = listen<Progress>("library-import-progress", ({ payload }) =>
      setProgress(payload.done < payload.total ? payload : null)
    );
    return () => void un.then((off) => off()).catch(() => {});
  }, []);
  if (!progress) return null;
  return (
    <p className="muted settings-msg" role="status">
      {t("starter.lookingUp", { title: progress.title, done: progress.done + 1, total: progress.total })}
    </p>
  );
}
