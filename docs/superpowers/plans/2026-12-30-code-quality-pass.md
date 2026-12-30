# Repaso de calidad, reutilización y OCP (2026-12-30)

**Estado: aprobado entero por el autor el 2026-12-30, con el punto 8 y el 9 (CI y releases más rápidos).**

Objetivo: que añadir una web, una fuente o un servidor sea un archivo nuevo y una línea en un registro, y que los archivos más
difíciles de leer se entiendan. Sin cambios visibles, sin migración de la base de datos y sin release.

## Lo que hay (medido en `develop`, d921e86d)

- El copia y pega literal es el 0,88 % (876 líneas de 99.184, `jscpd`, sin tests ni CSS). Perseguirlo no es el trabajo.
- 36 funciones de Rust pasan de 100 líneas.
- Línea base del frontend en verde: `tsc`, 648 tests, build, `arch-check` y `check-css-tokens`.

Lo que cuesta es la extensión. Para añadir hoy:

| Qué | Dónde hay que tocar |
|---|---|
| Una web de anime | su adaptador, `all_sites`, `adapter_for`, `SELECTORS` y `SERVER_BUTTONS` (`clean_player.rs`), `Site` y cuatro `match` (`download_run.rs`), `ALLOWED_HOSTS` (`ad_block.rs`), y a veces `spacing` y `EpisodeApi` (`page_fetch.rs`) |
| Una fuente de manga | su adaptador, el enum, `ALL`, `dispatch!`, `id`, `serves`, `validate_id`, `image_referer` (`manga/kind.rs`) y `SOURCE_NAMES` (`mangaChapters.ts`) |
| Una web de novelas | su adaptador, el enum, `ALL`, `with_source!`, `language` y los dos `validate_*` (`novel/kind.rs`), y a veces `text_timeout` y `can_prefetch` |
| Un servidor de vídeo | su parser, `supported_host`, `host_preference` y `resolve_from_page` (`download_sources.rs`) |

## Trabajo: un PR por punto

1. **Cliente HTTP seguro común.** Seis archivos repiten la misma política de redirecciones (`cover_cache`, `manga/http`,
   `manga/mangadex`, `manga/pages`, `novel/net`, `page_fetch`). `downloader` se parece pero ante un salto inseguro para
   (`stop`) en vez de fallar (`error`): conserva lo suyo. Se extrae solo esa política y el `PublicResolver`;
   tiempos, cabeceras y `.referer(false)` se quedan en cada sitio. Va el primero: los puntos 2 y 3 tocan los mismos archivos.
2. **Webs de anime.** Una fila por web en el registro con su adaptador y lo que hoy está repartido. Un test comprueba que
   ninguna queda a medias.
3. **Manga y novelas.** Lo propio de cada fuente pasa a su `trait`, y una sola lista genera el enum, `ALL` y el reparto. El enum
   se queda: los `trait` tienen `async fn` y no pueden ser `dyn`. Un test ata `SOURCE_NAMES` al orden de `SourceKind::ALL`.
4. **Servidores de vídeo.** Una tabla sustituye a los tres `match`. Comparte archivos con el 2: va detrás, en la misma pista.
5. **Ayudas de los adaptadores.** Construir un episodio, ordenar y quitar repetidos, reunir géneros. Solo donde hacen lo mismo.
6. **Frontend.** Borrar `Descubrir/rows.tsx` (nadie lo importa) y compartir las acciones de `ListasCard` y `ListasDenseRow`. Se
   comparten las acciones, no los menús: «Descartar» es una opción en uno y un botón en el otro.
7. **Lecturas largas de la base.** `get_watch_insights` (370 líneas), `merged_pending_episodes_at` (303) y
   `list_airing_with_rolled` (280) se parten en pasos con nombre, con el mismo SQL y los mismos resultados.
8. **`App.tsx`** (1.196 líneas), al final: sacar a hooks la navegación de manga, la insignia y el arranque. Es lo más
   arriesgado: no hay tests con DOM y los de punta a punta solo van en Linux.

9. **CI y publicación más rápidas** (pedido al aprobar). Medido: un PR espera a Windows (226 s, con clippy y tests en fila), y
   cada release compila todo desde cero (8 min 24 s en Windows) porque una etiqueta no puede leer la caché de otra. La APK
   además esperaba a los instaladores. Rama `chore/faster-ci`.

Aparte, en el PR que toque cada archivo: quitar los `#[allow(dead_code)]` que ya no hacen falta («later stages») y los comandos que
no llama nadie, siempre los dos lados (`api.ts` y `generate_handler!`). Los `cfg_attr` se quedan.

Orden: 1; luego en paralelo 2→4→5, 3 y 6; luego 7; luego 8.

## Trampas: un test que fije lo de hoy antes de tocar

- **«De qué web es esta URL» significa tres cosas.** `site_of` compara dominios exactos (los dos de AnimeFenix); `clean_player`,
  las dos últimas etiquetas (`animefenix.com.co` queda en `com.co`, y `animeflv.or.at` en `or.at`); `page_fetch`,
  `contains("jkanime")`, que incluye espejos. No se unifican. Lo de `com.co` y `or.at` es un fallo aparte: se anota, no se arregla aquí.
- `episode_api` reconoce tres de sus cuatro casos por el HTML, así que funciona en espejos. Se mantienen la detección y el orden.
- `names_players` pide un servidor *compatible* en AnimeYT y AnimeFenix, y cualquiera en casi todas las demás.
- Una web sin descargas sigue dando `None` y su etiqueta es el host.
- Servidores: el dominio va antes que el nombre; un enlace malo de Mega da `None` sin probar más; `voe.sx` se mira después de los
  nombres vidhide y mixdrop; Mega no está en `resolve_from_page`.
- `db/` no puede importar `adapter` (`arch-check`): los cambios de dominio se quedan en `db.rs`.
- `BY_LANGUAGE` de `Onboarding.tsx` es una selección ordenada: sacarla del idioma metería webs en el primer arranque.

## Se deja como está

- Los limitadores de ritmo (`page_fetch`, `manga/http`, `novel/net`, MangaDex): sus reglas son distintas a propósito.
- `init_schema` (703 líneas): es una lista, y partirla solo añade riesgo a las bases de datos existentes.
- El papel especial de MangaDex en `commands/manga.rs`.
- `export_catalog_snapshot` (mantenimiento) y `get_genre_stats` (lo usan las pruebas de punta a punta).

## Comprobación

- Por commit: `cargo check --tests` y `npx tsc --noEmit`. Lo que solo se mueve va en su propio commit.
- Por PR: clippy, `cargo test --lib`, los cinco checks del frontend, revisión independiente y CI en verde.
- Punto 7: `perf_hot_reads` con `AOT_PERF_DUMP` antes y después, y las salidas deben ser iguales. Cada pasada con su propia
  copia de la base, hecha con `VACUUM INTO`; nunca la real.
- Cada PR dirá lo que no se haya probado (las pruebas de punta a punta piden Linux).
- `AGENTS.md` se actualiza en el PR que cambie un punto de extensión; `STATE.md`, tras cada merge.

## Hecho

| Punto | PR |
|---|---|
| 1. Cliente HTTP seguro común | #377 |
| 2 y 4. Registro de webs y de servidores de vídeo | #385 |
| 3. Fuentes de manga y novelas | #386 |
| 5. Código muerto y ayudas repetidas | #387 |
| 6. Listas de Descubrir | #378 |
| 7. Lecturas grandes en archivos propios | #379 |
| 8. `App.tsx` en hooks | #380 |
| 9. CI y releases más rápidos | #381 |

Todos con revisión independiente y CI en verde. De paso: la intro (#382), AnimeFLV (#383) y las estadísticas (#384).

Queda: probar las webs reales y un release con APK (secretos `ANDROID_*`).
