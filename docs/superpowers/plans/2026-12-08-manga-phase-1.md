# Mangas, fase 1: seguir y leer (plan de ejecución)

Estado: **aprobado el 2026-12-08; en ejecución.** Contexto y decisiones: `2026-12-08-manga-and-branding.md`.

## Resultado

Buscas un manga, lo sigues, los capítulos nuevos salen en Pendientes y los lees dentro de la app, en escritorio y en
Android. Idiomas de capítulo: español e inglés; japonés solo como enlace oficial.

## Fuera de la fase 1

Descargas, sincronización entre dispositivos, estadísticas, fuentes que no sean MangaDex, cambio de nombre.
(La copia en Drive ya incluye las tablas nuevas porque copia la base entera.)

## Datos

```
manga(id, anilist_id UNIQUE, mangadex_id, title, title_native, cover_url, country, status,
      followed, followed_at, last_checked_at, last_fetch_failed_at)
manga_chapters(id, manga_id, number TEXT, language, source, source_chapter_id, group_name,
      external_url, published_at, UNIQUE(source, source_chapter_id))
manga_progress(manga_id, number TEXT, read_at, last_page, PRIMARY KEY(manga_id, number))
```

La lectura se guarda **por número de capítulo**, no por fila: un mismo capítulo llega en varios idiomas y grupos.
Índices en `manga(anilist_id)`, `manga_chapters(manga_id)` (regla de `AGENTS.md`: nada que retenga `state.db`).

## Tareas

Cada una con la prueba primero. `ruta` = archivo nuevo salvo que exista.

| # | Tarea | Archivos | Hecho cuando |
|---|---|---|---|
| 1 | Esquema y acceso | `src-tauri/src/db.rs`, `db/manga.rs` | migración sobre una base existente; marcar leído en cascada con decimales (10.5) |
| 2 | Identidad en AniList | `anilist.rs` | búsqueda y ficha `type: MANGA` con país, estado, relaciones y enlaces oficiales, desde ficheros de ejemplo; usa `post_graphql_as` interactivo |
| 3 | Cliente MangaDex | `manga/source.rs` (trait), `manga/mangadex.rs` | empareja por `links.al`; lista capítulos por idioma; `User-Agent` propio; límite 5/s y 40/min en páginas; filtra `contentRating` adulto; notifica a `api.mangadex.network/report` |
| 4 | Comandos | `commands/manga.rs`, `lib.rs`, `src/api.ts` | todos `async`; cada comando registrado tiene su función en `api.ts` |
| 5 | Refresco | `commands/manga.rs`, `commands/scan.rs` | los seguidos se revisan al actualizar, con espera tras fallos y sin retener el lock durante la red |
| 6 | Páginas en disco | `manga/pages.rs`, `tauri.conf.json` | Rust descarga las imágenes (MangaDex prohíbe enlazarlas) a `$APPDATA/manga_cache/**`; caché con tope de 500 MB; prueba que fija el alcance del asset |
| 7 | Lector | `src/views/Reader.tsx`, `lib/reader.ts` | derecha a izquierda para JP; tira vertical para KR y CN; teclado, gestos, botón atrás (`lib/backStack`); recuerda la página; marca leído al final; precarga 2 páginas |
| 8 | Ficha y seguir | `src/views/MangaDetail.tsx`, `Catalog.tsx` | al seguir pregunta «¿por qué capítulo vas?» para no llenar Pendientes |
| 9 | Pendientes y biblioteca | `Pending.tsx`, `Library.tsx` | filtro «Todo / Anime / Manga»; «Leer» abre el lector o el enlace oficial |
| 10 | Ajustes e idiomas | `settings/`, `i18n/catalog/{es,en,ca}.ts` | orden de idiomas de capítulo |
| 11 | Cierre | `README.md`, `AGENTS.md`, `STATE.md` | probado en el sandbox con capturas y en un Android real |

## Pistas en paralelo y entregas

Una rama y un worktree por pista. Las pistas de una misma ola no comparten archivos. Una ola empieza cuando la anterior
está en `develop`.

| Ola | Pista | Tareas | Quién | Archivos propios |
|---|---|---|---|---|
| 1 | A: base de datos | 1 | sesión principal (hay migración) | `db.rs`, `db/manga.rs` |
| 1 | B: AniList | 2 | worker | `anilist.rs` (solo la línea `mod`), `anilist/manga.rs`, ejemplos |
| 1 | C: MangaDex | 3 | worker | `lib.rs` (solo la línea `mod`), `manga/`, ejemplos |
| 2 | D: comandos y refresco | 4, 5 | por asignar | `commands/manga.rs`, `commands/scan.rs`, `lib.rs`, `api.ts` |
| 2 | E: páginas en disco | 6 | por asignar | `manga/pages.rs`, `tauri.conf.json` |
| 2 | F: lector | 7 | por asignar | `views/Reader.tsx`, `lib/reader.ts`, estilos |
| 3 | G: ficha y seguir | 8 | por asignar | `views/MangaDetail.tsx`, `Catalog.tsx` |
| 3 | H: pendientes, biblioteca, ajustes | 9, 10 | por asignar | `Pending.tsx`, `Library.tsx`, `settings/` |
| 4 | I: cierre | 11 | sesión principal | documentación y pruebas |

Antes de la ola 2 se fija el contrato (nombres y formas en `api.ts`) para que F no espere a D. E entrega solo el módulo
`manga/pages.rs`; el comando que lo usa lo añade la sesión principal al integrar D y E. `App.tsx` (abrir ficha y lector)
también es de la sesión principal: F, G y H solo exportan sus vistas. Los textos de
`i18n/catalog/*` los toca cada pista solo en sus propias claves; el conflicto se resuelve al integrar.
La ola 1 sale en un solo PR; el código sin usar lleva `#[allow(dead_code)]` hasta la pista D.

## Comprobaciones de cada PR

`cargo test`, `cargo clippy --all-targets -- -D warnings`, `npx tsc --noEmit`, `npm test`, `npm run build`,
revisor independiente y CI verde.

## Riesgos

- Un manga sin capítulos en tu idioma: se muestra en inglés o solo el enlace oficial.
- MangaDex cambia sus condiciones o retira títulos: el trait `MangaSource` permite añadir otra fuente.
- Android: no hay APK publicable hasta añadir los secretos de firma.

## Después

- **Fase 2, descargas** (`downloads/manga/<id>/<número>`, bloqueo en datos móviles, borrar al leer). Antes, comprobar los
  términos de MangaDex: **sin verificar**, la página está tras una comprobación anti-bots que no se ha forzado.
- **Fase 2b, webs de terceros** (decisión del autor si MangaDex no basta o no permite descargar): otra implementación de
  `MangaSource` con el motor de raspado actual y sus espejos. El autor elige las webs. Dos avisos medibles antes de
  prometer nada: las imágenes tras Cloudflare solo se pueden sacar de una en una (lección de las portadas), lo que
  puede hacer el lector inviable; y sube el riesgo de retirada del repositorio. Nunca contra servicios oficiales de pago.
- **Fase 3:** sincronización, estadísticas, ofrecer el manga de un anime seguido.
