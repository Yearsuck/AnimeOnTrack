import { useState } from "react";

/** Cover from AniList's CDN, with the initial letter while there is none. */
export function MangaCover({ url, title }: { url: string | null; title: string }) {
  const [failed, setFailed] = useState<string | null>(null);
  return (
    <div className="manga-cover">
      {url && failed !== url ? (
        <img src={url} alt="" loading="lazy" decoding="async" onError={() => setFailed(url)} />
      ) : (
        <span aria-hidden="true">{title.slice(0, 1)}</span>
      )}
    </div>
  );
}
