# Estado de AnimeOnTrack

Instantánea del 2026-12-11, tarde (v0.31.0 publicada, `develop` con #268-#276 sin publicar). Se reescribe tras cada merge a `develop`, cada release y antes de compactar una
conversación (ver "Docs that travel with the code" en `AGENTS.md`). Lo que no está aquí hay que mirarlo en git.

## Publicado
- Última versión: **v0.31.0** (2026-12-11): mangas rediseñados con estados de lectura, manhwa, manhua y novelas ligeras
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
- Candidata a **v0.32.0** (minor: hay `feat`), solo con el sí del autor:
  - #268 un fallo de render en una vista muestra una tarjeta con «Recargar» y deja viva la barra superior.
  - #269 «Ponerme al día» en Pendientes (marca lo atrasado con deshacer).
  - #270 fechas estimadas de animeytx marcadas con «≈» (columna `series.next_episode_estimated`).
  - #271 novelas: contador por tomos (o capítulos en novelas web), con historial para estadísticas.
  - #272 fuentes de manga: estado por fuente («no buscado», «no para tus idiomas»), nueva búsqueda de emparejamientos
    muertos (404), elegir el título a mano, DNS que descarta IPs privadas, cuerpos de MangaDex con límite.
  - #273 descargas: estructura MP4/TS comprobada entera antes de guardar (T6).
  - #274 locks envenenados recuperados en vez de pánico (`lock_util.rs`).
  - #275 Tauri 2.13 (tao 0.38: arregla el pánico al cerrar sesión en Windows).
  - #276 exportar la biblioteca a JSON o CSV desde Ajustes.
- Sin verificar de lo anterior: el pánico de cierre de sesión con un cierre real, la actualización automática desde
  0.31.0 a un build con Tauri 2.13, el CSV en Excel real, exportar y Tauri 2.13 en Android en un móvil.
- Decisiones del autor pendientes: plan #267 (estados de anime y nota personal: ¿estrellas o 0-10?, ¿seguir buscando
  temporadas nuevas en series Completadas?), el nombre nuevo, publicar v0.32.0.
- Límite aceptado del export: con numeración `NxM` exporta el mayor número de episodio entre temporadas.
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
