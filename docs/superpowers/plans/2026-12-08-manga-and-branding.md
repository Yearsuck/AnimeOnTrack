# Mangas en AnimeOnTrack, nombre y UI

Estado: **dirección decidida por el autor, nada implementado** (2026-12-08). Fase 1 aprobada el 2026-12-08 (`2026-12-08-manga-phase-1.md`).

## Decidido por el autor

- Idiomas: español, inglés y japonés (el japonés, con el límite de más abajo).
- Lector **dentro de la app**, como el anime, y **con descargas**.
- Móvil incluido desde el principio.
- El nombre y la marca los hará el autor; no es parte de este plan.

## Recomendación

1. Mangas con identidad en AniList y capítulos de la API pública de MangaDex. Sin raspar webs en la fase 1; la fase 2b del plan de ejecución es una excepción que requiere decidir las webs.
2. Lector y descargas solo con lo que sirve esa API; en obras licenciadas se abre la web oficial.
3. Sin rediseño: integrar mangas en las pantallas actuales.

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

### Japonés: no hay capítulos en MangaDex

En la misma muestra de 20, **ninguno** tiene capítulos legibles en japonés (en inglés 12, en español 16). El original
japonés está licenciado: para japonés solo se puede ofrecer el enlace oficial que dé AniList (abre en el navegador,
sin lector ni descarga). No se usarán webs de «raws».

### Condiciones del lector y las descargas

Según la [guía de capítulos](https://api.mangadex.org/docs/04-chapter/retrieving-chapter/) y los
[límites](https://api.mangadex.org/docs/2-limitations/):

- Las páginas salen de `GET /at-home/server/{capítulo}` (40 peticiones/minuto; la URL base vale 15 minutos).
- Cada imagen servida fuera de `mangadex.org` hay que **notificarla** (éxito o fallo) a `api.mangadex.network/report`.
- `User-Agent` propio y sin falsear; sin cabecera `Via` ni de autenticación en las imágenes.
- Global: unas 5 peticiones/s; insistir tras un 429 puede bloquear la IP.
- Esas páginas no dicen nada sobre guardar capítulos para leer sin conexión: **revisar los términos antes de la
  fase de descargas**.

## ¿AniList u otra fuente de datos?

AniList basta para identificar obras y ya lo usamos. Respuestas probadas el 2026-12-08:

| Fuente | Para qué serviría | Condiciones | Veredicto |
|---|---|---|---|
| AniList | identidad, portadas, relaciones, enlaces oficiales | la actual | **principal** |
| MangaDex | capítulos | acreditar; sin anuncios ni pagos | **capítulos** |
| MangaUpdates | avisos de publicación | acreditar y cachear | reserva |
| API oficial de MyAnimeList | segunda ficha | necesita `client id`; acuerdo propio, admite apps de código abierto sin ánimo de lucro | no hace falta |
| Kitsu | segunda ficha | respondió; términos sin revisar | no hace falta |
| Jikan | MyAnimeList sin clave | no oficial (raspa MyAnimeList); no respondió en la prueba | descartada |
| [MangaBaka](https://mangabaka.org/about/data-license) | agregador | datos propios CC BY-NC-SA, atribución obligatoria | descartada por la licencia no comercial |

Plan detallado de la fase 1: `2026-12-08-manga-phase-1.md`.

## Riesgo legal

Es más alto que el que tiene hoy la app y la parte que más pesa en el diseño:

- Tachiyomi dejó de desarrollarse en 2024 y Kotatsu cerró en 2025, ambos tras presión de Kakao.
- MangaDex retiró miles de títulos en 2025 por avisos DMCA (las cifras varían según la fuente).
- El repositorio, las descargas y el actualizador de AnimeOnTrack están en GitHub: un aviso aceptado los corta a la vez.

Con lector y descargas el riesgo sube respecto a solo seguir capítulos. Reglas: solo la API pública y sus condiciones;
descargas para uso propio, en la carpeta privada de la app y sin exportar; filtrar contenido adulto
(`contentRating`); no promocionar la app con portadas ajenas.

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
- Sincronización entre dispositivos y copia: la copia ya incluye las tablas nuevas; la sincronización (fase 3) guarda sus marcas en su propio documento (`sync/merge.rs`).
- Estadísticas: sección propia. No sumar capítulos a horas vistas.

## UI

- Pendientes: una lista, con filtro «Todo / Anime / Manga». El botón dice «Leer» en manga y abre el lector.
- Lector: página a página (derecha a izquierda para manga) y tira vertical para manhwa; en móvil, gestos y pantalla
  completa. Marca leído al llegar al final y recuerda la página.
- Biblioteca y Catálogo: mismo filtro de tipo. «En emisión» sigue siendo solo anime.
- Ajustes: orden de idiomas de capítulos (español, inglés, japonés) y grupos preferidos.
- Rediseño visual: decidirlo aparte, cuando los mangas estén dentro y se vea qué estorba.

## Fases

| Fase | Contenido | Condición para seguir |
|---|---|---|
| 1. Seguir y leer | cliente de MangaDex, buscar, seguir, Pendientes, lector en escritorio y Android, marcar leído | la usas tú dos semanas |
| 2. Descargas | capítulos sin conexión en ambos, con borrado al leer y aviso en datos móviles | términos revisados |
| 3. Completar | biblioteca, estadísticas, sincronización, ofrecer el manga de un anime | |
| Aparte | publicar el APK (plan `2026-12-07-android-release.md`) | secretos de firma de Android |

La interfaz se diseña para móvil desde la fase 1, pero **no hay APK instalable** hasta añadir los secretos de firma:
hoy el repositorio solo tiene los del actualizador de escritorio. Cada fase tendrá su plan detallado con pruebas.

## Pendiente del autor

1. ¿Japonés significa capítulos en japonés (solo enlace oficial) o también la interfaz de la app en japonés?
2. Crear la clave de firma de Android cuando quiera el APK (se le guiará; la clave no pasa por el chat).
3. Aprobar el plan de la fase 1 (hecho el 2026-12-08).
