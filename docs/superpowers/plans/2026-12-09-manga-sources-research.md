# Manga chapter sources beyond MangaDex (research, 2026-12-09)

Status: research only, nothing implemented. The author picks the sites (phase 2b of the manga plan).

How it was checked: plain `curl` with a Chrome user-agent, plus Keiyoushi (Mihon) extension folders as a proxy for "scrapeable and stable". No Reddit threads could be read, so there is no popularity ranking. Pirate sites change domains often: make the base URL configurable and pin domains from Keiyoushi, not from search results (impostor domains appear after each shutdown). Ad and malware risk was read about, not tested.

## English

| Site | Result |
|---|---|
| Mangapill (mangapill.com) | Behind Cloudflare but answers 200 with real content. Server-rendered, direct image URLs. One Piece 1201 and Kagurabachi (146 chapters) confirmed. Best fit. |
| Weeb Central (weebcentral.com) | 200. htmx fragments, plain GET (`/series/<id>/full-chapter-list`). One Piece and Kagurabachi confirmed. |
| MangaKatana (mangakatana.com) | No Cloudflare. Image list in a JS array. Kagurabachi not confirmed. |
| MangaRead (mangaread.org), MangaGG | Madara theme, easy; long tail. |
| Dead or unusable | Bato.to closed; MangaKakalot and LectorTMO answer a Cloudflare challenge; MangaFire is a JS shell; MangaBuddy returned 502. |

## Spanish (none as clean as English)

| Site | Result |
|---|---|
| LectorManga (lector-mangas.lat) | Largest catalogue, JSON API. Popular titles not confirmed. |
| ZonaTMO (zonatmo.to) | Large community catalogue, domain hops. Library page 404 in the probe. |
| Olympus (olympusxyz.com) | Open JSON API, 901 series, mostly its own manhwa. No popular shonen. |
| Others | TmoManhwa, InManga, Visor Manga, LectorFenix reachable, untested for titles. MangasNoSekai behind Cloudflare. MangaCrab dead. |

## Proposal for phase 2b

1. English: Mangapill first, Weeb Central second.
2. Spanish: LectorManga, verified by hand in a browser first.
3. One `MangaSource` implementation per site behind the existing trait, domain editable in Settings, same cache and read-progress rules.
