# Estado de AnimeOnTrack

Instantánea del 2026-12-11 (v0.32.0 publicada). Se reescribe tras cada merge a `develop`, cada release y antes de compactar una
conversación (ver "Docs that travel with the code" en `AGENTS.md`). Lo que no está aquí hay que mirarlo en git.

## Publicado
- Última versión: **v0.32.0** (2026-12-11): «Ponerme al día» en Pendientes, fechas estimadas con «≈», contador de
  novelas, estado por fuente de manga y elección manual del título, exportar la biblioteca (JSON/CSV), descargas
  comprobadas enteras, fallos de pantalla contenidos, locks envenenados recuperados y Tauri 2.13 (#268-#278). 14 archivos
  en la release. Sin verificar: el pánico de cierre de sesión con un cierre real, la actualización automática desde
  0.31.0, el CSV en Excel real, exportar y Tauri 2.13 en un móvil Android.
- Anterior: **v0.31.0** (2026-12-11): mangas rediseñados con estados de lectura, manhwa, manhua y novelas ligeras
  (solo estado), capítulos de cinco fuentes (MangaDex, Atsumaru, MangaTaro, Manga-Oni, ManhwaWeb) con desvinculación por
  título, selector Anime/Manga en la barra superior, Aniwaves en aniwaves.pro y arreglos de Android (#256-#265).
  Sin verificar: móvil real, emulador con la barra nueva, lectura de MangaTaro (la web daba 504), páginas AVIF en WebView2.
- Anterior: **v0.30.0** (2026-12-09): mangas (seguir desde AniList, capítulos de MangaDex, lector propio con páginas o tira, caché de 500 MB), arreglos de Android (cuelgue al arrancar y al volver con «atrás», pantallas pequeñas) y tutorial nuevo (#248-#255). Sin verificar: móvil real, instaladores.
- Anterior: **v0.29.1** (2026-12-08): el detalle abierto desde el grafo ya no queda tapado, nodos más separados y el gráfico por horas solo cuenta lo marcado desde Pendientes (#246). 14 archivos en la release.
- Anterior: **v0.29.0** (2026-12-07): la sinopsis y el tráiler no se quedan cargando (#238), botón "Ver" partido con lista de webs en Pendientes y animaciones (#242), biblioteca y estadísticas desde memoria (#243), base de Android instalable (#240). 14 archivos en la release.
- Anterior: **v0.28.0** (2026-12-07): descargas HLS en paralelo y 2 episodios a la vez (#230), indicador de actualización en la esquina (#231), arrastrar las cartas de Descubrir (#234), interacciones suaves y precarga de vistas (#233), y los totales de Estadísticas incluyen «Ya lo vi» (#229). 14 archivos en la release.
- Anterior: **v0.27.2** (2026-12-06): Pendientes envía cada serie una sola vez y carga las imágenes en diferido (#220, #225); búsqueda y página del Catálogo más rápidas (#221, #223); la biblioteca no se reescribe si no cambia y solo se empaquetan los subconjuntos latinos de Inter (#222). Auditoría de rendimiento completa (`docs/perf/2026-11-27-perf-audit.md`). 14 archivos en la release.
- Anterior: **v0.27.1** (2026-12-05): menos consultas SQL en Pendientes, Estadísticas, biblioteca y arranque, caché de títulos en En emisión, índices del filtro de géneros (#212-#218); sync y descargas sin pánico con el lock envenenado (#206); refactors (#201-#210). 14 archivos en la release.
- Anterior: **v0.27.0** (2026-11-27): En emisión ordenada por puntuación de AniList, portadas de AnimeFLV y series terminadas fuera de En emisión (#169, #170); webs de cada episodio como botones en Pendientes (#168); auditoría UI/UX aplicada (contraste WCAG AA, objetivos táctiles de 44 px, foco atrapado, estados vacíos y de carga, ajustes solo de escritorio ocultos en Android, errores al guardar ajustes; #175-#190); refactors de arquitectura sin cambio de comportamiento (#174-#198). 14 archivos en la release.
- Anterior: **v0.26.0** (2026-11-26): sincronización entre dispositivos por carpeta o Google Drive (fusión campo a campo con stamps ordenados, sin subir si no cambia; #163, #164); Android: escaneo con la pantalla apagada (servicio en primer plano, #162) que pide una vez el permiso de notificaciones (#165), episodios en el navegador del sistema (#160), secretos de Drive en el Keystore (#161). 14 archivos en la release.
- Anterior: **v0.25.0** (2026-11-25): Pendientes ya no cambia al cambiar de sitio activo (#153); "Ver" abre el sitio principal y clic en el episodio muestra un botón por web (#155); ventana y visor nunca bajo la barra de tareas (#151); reproductor limpio en MonosChinos, AnimeYT, Gogoanime y AnimeLand (#152); coherencia AniList en enlaces, traspasos de seguimiento y biblioteca (#154). 14 archivos en la release (Windows, macOS, Linux, `latest.json`).
- Anterior: **v0.24.3** (2026-11-07): las filas de catálogo sin enlazar (`anilist-<id>`) ya no se raspan como filas del sitio (animeyt.cc devolvía episodios de otras series que acababan en Pendientes: Goblin, Magic Repo Man...); se ignoran en Pendientes y una reparación única al arrancar borra los episodios ya guardados (510 en la base del autor) tras copiar la base a `animeontrack.sqlite.before-synthetic-repair` (#148).
- Antes: **v0.24.2** (2026-11-07): animeytx ya no guarda como pendiente el episodio sin emitir (#144).
- Antes: **v0.24.1** (2026-11-02): la temporada se lee también del slug de la página cuando el título no la lleva
  (Black Clover en animeyt; Re:Zero, Mashle, Aharen-san y Classroom of the Elite en jkanime/animeflv) y lo visto ya no se
  sincroniza entre temporadas distintas (#140).
- Antes: **v0.24.0** (2026-10-31; tag en `main`, instaladores firmados de Windows (.exe, .msi), macOS (.dmg) y Linux (.deb, .rpm, AppImage) y `latest.json` del updater en la release; actualización
  automática activa). Contenido en el README ("What's New in v0.24.0"): estadísticas exactas, estimaciones marcadas,
  reparación de temporadas mal enlazadas, una sola cuenta atrás, carga más fluida y la base de Android (#125-#138).
- Android: compila y funciona en un móvil real, pero **no se publica instalador** todavía.

## En `develop` sin publicar
- 2026-12-11 auditoría de UI (#281, en `develop`): spotlight vacío con menos de 4 series, chips de póster solapados,
  píldora del indicador de escaneo sin hover y por encima del lector, títulos de Pendientes de manga sin límite,
  «Ponerme al día» cortado en móvil, menús sin scroll, safe-area en fondos modales; manga alineado con anime en hover,
  chips, controles, animaciones y anillos de foco. Medido antes/después por CDP en una instancia aislada (1440x900 y
  390x844). Sin verificar: manga, lector e indicador con datos reales (medidos sobre réplicas) y un Android real.
- Paridad anime/manga, plan `docs/superpowers/plans/2026-12-11-ui-anime-manga-parity.md` (decisiones del autor:
  «Por empezar» para el estado planificado en anime y manga, barras de progreso verdes). En `develop`: base #286
  (tarjeta común `MangaPosterCard`, píldora «Cap N»/«Vol N», arreglo de portadas que no cambiaban), ficha de manga con
  la estructura de la de anime #287, Pendientes y Estadísticas de manga con la de anime #288. #287, #288 y #289 se
  midieron juntas antes del merge en una instancia aislada con mangas de prueba: anime quedó idéntico a la línea base.
  También en `develop`: biblioteca y catálogo de manga con la estructura de anime (#291) y la limpieza del CSS, helpers
  y claves de manga que quedaron sin uso (#292, sin cambios visibles: 0 de 185 grupos de anime y las pantallas de manga
  iguales a las pasadas anteriores, salvo la cabecera de los estantes del catálogo que corrigió #291). El plan está
  completo. Diferencias menores que se dejaron: el
  buscador de manga se estrecha cuando la barra lleva más controles y su estado vacío conserva el botón «Ir al catálogo».
  En #291 el Catálogo anime móvil dejó dos estantes en esqueleto (también ocurre al cargar solo anime; probable límite de
  AniList de la instancia de prueba, sin verificar; no reapareció en la última comprobación de #292, aunque su descripción no lo recoge). Sin verificar: el encabezado del anillo y el espaciado del mapa de calor en Estadísticas de manga (#288), un Android
  real, y unas 40 claves de i18n sin referencia literal que no se tocaron.
- #289 (en `develop`): la fila de relacionados de la hoja de anime y las filas del catálogo de manga ya no muestran una
  barra de scroll vacía (las del catálogo de anime ya la ocultaban); por decisión del autor la rueda normal desplaza la
  página y las filas se mueven con el dedo, el trackpad, Mayús+rueda o rueda lateral. Sin verificar: una pantalla
  táctil real.
- #280 títulos relacionados dentro de la app: la hoja de anime salta de un relacionado a otro con historial (botón,
  Escape o «atrás» del sistema); en manga, un manga relacionado abre su ficha y un anime la hoja.
- #282 estados de anime (Viendo, Planificado, Completado, En pausa, Dropeado) para todo el grupo entre sitios: solo
  Viendo llena Pendientes; En pausa, Dropeado y Planificado no se raspan. Las Completadas siguen buscando temporada
  nueva (episodio entero justo tras el último visto, o secuela en emisión por las relaciones del catálogo, con chip y un
  aviso por secuela). Sync con esquema 2: una app anterior rechaza el documento nuevo hasta actualizarse.
- #284 nota 0-10 y comentario personal en anime y manga, orden por nota en las bibliotecas, media y distribución en
  Estadísticas, y Descubrir pondera los géneros por tu nota (un anime dropeado pesa en negativo si no tiene nota).
- Sin verificar de #280/#282/#284: «atrás» físico de Android, un aviso real de temporada nueva de punta a punta, sync
  entre dos dispositivos con el esquema 2, `ScoreNote` sin test de componente (no hay entorno DOM en vitest).
- Límite aceptado del export: con numeración `NxM` exporta el mayor número de episodio entre temporadas.
- Decisión del autor pendiente: el nombre nuevo.
- Aniwaves: las series seguidas antes del cambio de dominio se reenlazan solas si el título coincide; si no, hay que
  buscarlas de nuevo.
- Drive: el archivo de sincronización duplicado no se borra a propósito (Drive v3 no permite un borrado seguro).
- Delegación: Antigravity sin cuota hasta el 2026-12-15 y Copilot responde 403.
- Sin verificar de v0.29.0: los instaladores, el aviso de AniList ante un 429 real, la animación de "mostrar más" a ojo
  y el menú de webs solo con teclado.
- Sigue sin verificar de v0.28.0: tema claro, dos descargas simultáneas de hosts distintos, el estado de error del
  indicador y las animaciones en pantalla táctil.
- Android: sin APK publicado (el job se salta sin los secretos; el autor lo deja pendiente).
- Pendiente del plan `docs/superpowers/plans/2026-12-06-speed-and-motion.md`: T5 solo en la parte de arranque. T6 hecho
  en #273 sin escáner externo (YARA/ClamAV/listas de hashes no implementados).

## Siguiente
- Auditoría de rendimiento cerrada; el #11 quedó sin cambios tras medirlo.
- Rendimiento sin tocar: `list_airing_season` ~256 ms (depende de la hora, no se cachea).
- Arquitectura: Hito 3.3-3.5 (puerto `SiteFetcher`, `buffer_unordered`, `ProgressSink`); trocear `db/series.rs` y `db/airing.rs` como catalog (#210).

## Abierto
- **Datos**: fechas de estreno parciales de AniList (`FuzzyDate`) necesitan una columna nueva (migración); las de
  animeytx ya se marcan (#270). Algunas filas reparadas quedan sin vínculo en vez de
  reenlazarse (ver PR #135).
- **Android pendiente**: OAuth de Drive (necesita un cliente Android de Google Cloud que crea el autor), segunda pasada
  de diseño móvil (en Android salen ajustes solo de escritorio: pantalla y modo ventana del reproductor), prueba de
  sincronización emulador+PC. Seguimientos: wake lock de 30 min, series duplicadas por clave título vs `al:N` entre
  dispositivos, archivo de sincronización duplicado en Drive no se borra.
  Compilar Android en Windows necesita el Modo desarrollador (enlaces simbólicos); sin él: compilar la lib, copiar el `.so`
  a `jniLibs/arm64-v8a` (o `x86_64` para el emulador `aot_test`) y `gradlew assembleArm64Debug -x rustBuildArm64Debug`; `CARGO_TARGET_DIR` corto.
- **Android** (plan `docs/superpowers/plans/2026-12-07-android-release.md`): faltan la clave de firma y sus tres
  secretos (`docs/android-release.md`, los crea el autor), el aviso de versión nueva, la prueba en móvil y OAuth de Drive.
- **Descargas no posibles**: Filemoon/Byse (captcha), Streamwish (anti-bot), Doodstream, Mega (cifrado), 1Fichier/Gofile/
  Fireload, AnimeLand.

## Cómo se publica
Ver "Git workflow" en `AGENTS.md`: versión en `package.json`, `src-tauri/Cargo.toml` (+ `Cargo.lock`) y
`src-tauri/tauri.conf.json`; el tag `vX.Y.Z` dispara `release.yml`. Siempre con el permiso explícito del autor.

## Herramientas de prueba
`node tools/sandbox/start.mjs` abre la app sobre una copia de la base real (ver `tools/sandbox/README.md`).
`AOT_DOWNLOAD_PREFER=<host>` y `AOT_CATALOG_SNAPSHOT_URL=<url>` solo para desarrollo.
