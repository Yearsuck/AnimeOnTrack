# Mangas en AnimeOnTrack, nombre y UI

Estado: **propuesta, nada implementado** (2026-12-08). Falta que el autor decida (ver «Decisiones»).

## Recomendación

1. Sí a los mangas, como **seguimiento**: qué capítulo nuevo hay y por dónde vas. Sin descargar, sin raspar webs y,
   en la primera versión, sin lector propio.
2. Identidad en AniList, capítulos desde la API pública de MangaDex, y el enlace oficial cuando la obra está licenciada.
3. No cambiar el nombre todavía. Cambiarlo en la misma versión que estrene mangas, conservando el identificador.
4. No rediseñar la UI. Integrar mangas en las pantallas actuales.

## Qué es HakuNeko

- Descargador de manga y anime (Electron, JavaScript, licencia Unlicense), no un seguidor de series.
- La carpeta de conectores devuelve 1.000 entradas (el máximo de la API de GitHub, puede haber más).
- Última versión estable v6.1.7, de enero de 2020. El historial se reinició el 2026-03-29 («Reset Commit History»).
- El 2026-03-23 FAKKU pidió a GitHub retirarlo, junto a otros repositorios. GitHub no aceptó el motivo de
  antielusión, pero sí vio otras reclamaciones de copyright válidas
  ([aviso](https://github.com/github/dmca/blob/master/2026/03/2026-03-23-fakku.md)). La relación entre el aviso y el
  reinicio del historial es una inferencia por fechas.
- Sucesor activo: [HaruNeko](https://github.com/manga-download/haruneko) (TypeScript, prototipo).

**Para nosotros:** sirve como referencia de cómo es cada web. No conviene portar sus conectores: dependen del motor
de Electron, habría que mantener cientos, y traen justo el riesgo legal que lo golpeó.

## Fuentes de datos comprobadas

| Fuente | Qué da | Condiciones | Límite |
|---|---|---|---|
| AniList (`type: MANGA`) | identidad, portada, géneros, relaciones con el anime, enlaces oficiales | la que ya usamos | no da calendario de capítulos; `chapters` es nulo en obras en curso |
| [API de MangaDex](https://api.mangadex.org/docs/) | capítulos por idioma, páginas, id de AniList (`links.al`) | acreditar a MangaDex y a los grupos; sin anuncios ni pagos | unas 5 peticiones/s (fuente secundaria) |
| [API de MangaUpdates](https://api.mangaupdates.com/) | avisos de publicaciones | acreditar, espaciar y cachear | sin cifra publicada; no probada |

### Prueba de cobertura (2026-12-08, los 20 mangas en emisión más populares de AniList)

- Los 20 se localizaron en MangaDex por su id de AniList.
- 16 de 20 tienen capítulos en español legibles en MangaDex. No: One Piece, Grand Blue y dos manhwa.
- En las obras licenciadas MangaDex solo enlaza a la web oficial (`externalUrl`): se abre ese enlace.
- Límite de la prueba: solo mira los 100 capítulos más altos y solo títulos muy populares.

## Riesgo legal

Es más alto que el que tiene hoy la app y la parte que más pesa en el diseño:

- Tachiyomi dejó de desarrollarse en 2024 y Kotatsu cerró en 2025, ambos tras presión de Kakao.
- MangaDex retiró miles de títulos en 2025 por avisos DMCA (las cifras varían según la fuente).
- El repositorio, las descargas y el actualizador de AnimeOnTrack están en GitHub: un aviso aceptado los corta a la vez.

Reglas propuestas: solo APIs públicas con sus condiciones; sin descargas de capítulos; sin lector en la primera
versión; filtrar contenido adulto (`contentRating`); no promocionar la app con portadas ajenas.

## Competencia

- [Seanime](https://seanime.app/): anime y manga en escritorio, autoalojado, con extensiones.
- [Suwayomi](https://github.com/Suwayomi/Suwayomi-Server): servidor de escritorio con las extensiones de Mihon y API
  GraphQL. Integrarlo daría muchas fuentes a cambio de exigir Java y heredar su riesgo. Descartado.
- Mihon: lector en Android.

Lo que puede distinguirnos: **un único «Pendientes» para anime y manga**, y desde un anime seguido ofrecer su manga
(AniList ya relaciona adaptaciones). AniList no dice en qué capítulo termina el anime: eso no se promete.

## Diseño técnico

- **Tablas aparte** (`manga`, `chapters`), no una columna `media_type` en `series`/`episodes`. Las consultas de
  Pendientes, biblioteca y estadísticas dan por hecho el anime y ya han tenido fallos de alcance.
- **Sin copiar el catálogo entero.** AniList tiene 143.476 mangas frente a 22.743 animes. A nuestro ritmo serían cerca
  de 100 minutos de sincronización y una base (y copia en Drive) mucho mayor. Búsqueda en vivo y caché de lo seguido.
- Módulo nuevo `mangadex.rs`: HTTP normal, sin WebView2. Funciona igual en Windows, macOS, Linux y Android.
- Un capítulo puede venir de varios grupos: se agrupa por número (hay decimales; reutilizar `parse_ep_number`).
- Marcar leído en cascada, igual que los episodios.
- Sincronización entre dispositivos y copia: las tablas nuevas necesitan sus marcas de tiempo desde el primer día.
- Estadísticas: sección propia. No sumar capítulos a horas vistas.

## UI

- Pendientes: una lista, con filtro «Todo / Anime / Manga». El botón dice «Leer» en manga.
- Biblioteca y Catálogo: mismo filtro de tipo. «En emisión» sigue siendo solo anime.
- Ajustes: idioma de capítulos y grupos preferidos.
- Rediseño visual: decidirlo aparte, cuando los mangas estén dentro y se vea qué estorba.

## Nombre

«AnimeOnTrack» deja fuera el manga. Candidatos mirados por encima (sin revisar marcas registradas):

| Nombre | Idea | Choques encontrados |
|---|---|---|
| **Tsugi** (次, «lo siguiente») | corto, vale para ver y leer | `tsugi.app` ocupado; proyecto educativo homónimo; ninguna app de anime vista |
| OnTrack | continuidad con el actual y con el logo | genérico, difícil de buscar; no comprobado |
| Tsuzuki (続き) | «continuación» | ya hay un lector de manga con ese nombre para Android y Windows |
| Kiroku (記録) | «registro» | ya hay un seguidor de anime en iOS |

Al cambiar de nombre: **conservar `com.animeontrack.app`** y la clave del actualizador (cambiar el identificador ya
obligó a migrar la base una vez). Probar antes si cambiar `productName` deja dos instalaciones en Windows. El logo
nuevo lo aporta el autor.

## Fases

| Fase | Contenido | Condición para seguir |
|---|---|---|
| 0. Prueba | cliente de MangaDex y cobertura sobre **tu** lista real de mangas | al menos 8 de cada 10 que te interesen tienen capítulos en tu idioma o enlace oficial |
| 1. Seguir | buscar, seguir, Pendientes, abrir en el navegador, marcar leído | la usas tú dos semanas |
| 2. Completar | biblioteca, estadísticas, sincronización, ofrecer el manga de un anime | |
| 3. Nombre | nombre, logo y textos, en la versión que anuncie mangas | |
| 4. Lector (opcional) | solo páginas servidas por la API de MangaDex | decisión aparte, con el riesgo a la vista |

Cada fase tendrá su propio plan detallado con pruebas antes de tocar código.

## Decisiones pendientes del autor

1. ¿Lees manga y en qué idioma? Sin uso propio, la fase 1 no se puede validar.
2. ¿Vale abrir los capítulos en el navegador, o el lector es imprescindible para ti?
3. ¿Nombre nuevo (cuál) o se mantiene?
