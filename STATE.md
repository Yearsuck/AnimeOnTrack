# Estado de AnimeOnTrack

Instantánea del 2026-12-31 (publicada: v1.5.2; `develop` cambia SkyNovels por otras dos webs, sin publicar). Se reescribe tras cada merge a `develop`, cada release y antes de compactar una
conversación (ver "Docs that travel with the code" en `AGENTS.md`). Lo que no está aquí hay que mirarlo en git.

## Sin publicar (#399 y las webs nuevas de novelas en español)
- **SkyNovels** fuera (#399). En su lugar, **Saitou Translations** (novela ligera japonesa, unas 60 obras) y **Devilnovels** (casi todo
  chino o coreano, que AniList no tiene: aquí sirven unas seis novelas, entre ellas Re:Zero desde el arco 5).
- Los títulos están traducidos: `src-tauri/src/novel/aliases.rs` dice qué novela de AniList es cada una. Las que no están en la tabla se
  eligen a mano en la ficha.
- La primera lista de Devilnovels tras abrir la app tarda más de un minuto (su índice son cien ficheros lentos); las siguientes, menos de
  un segundo. Lo ya guardado se ve al momento.
- Descartadas: Pancho Novelas (solo coreanas y chinas), MatchaNovels, Tradux Militia, Ichijou, NOVA y novelasligera.com (lo prohíben o
  piden una comprobación de acceso).

## Lo que trae la v1.5.2 (2026-12-31, #391-#397)
Repaso de punta a punta de la v1.5.1. Qué se probó, qué se arregló y las mejoras por orden:
`docs/superpowers/plans/2026-12-31-end-to-end-review.md`.
- **Copia de Drive** (#391): un ordenador nuevo pisaba la única copia antes de poder restaurarla.
- **Progreso** (#391): se desmarcaban episodios en los otros dispositivos.
- **StreamSB** (#393): los episodios antiguos que se abrían en ese servidor, ya cerrado, pasan al siguiente.
- **Pantallas** (#392), **emparejamiento** (#395), **descargas** (#396: «Deshacer» conserva los ficheros) y **dependencias** (#394).
- Comprobado en Windows con el ejecutable de la v1.5.1: el salto en pantalla completa en una web real dentro de la app.
- **SkyNovels no funciona**: la web cerró la API que usaba la app (HTTP 410). Quitada en `develop`, sin publicar: sus condiciones
  prohíben extraer capítulos con programas y las páginas públicas solo dan los 50 primeros.
- Sin verificar: una cuenta real de Drive, dos ordenadores y Android.

## Lo que trae la v1.5.1 (2026-12-31, #377-#389)
- **Saltar en pantalla completa** (#389): el botón y la tarjeta del final se veían, pero el clic llegaba al reproductor de la web,
  que se paraba o salía de pantalla completa. Reproducido y comprobado en Edge sin ventana con cuatro reproductores. Sin verificar:
  las webs reales dentro de la app, Linux y Android.
- **Saltar la intro y los créditos** falla en menos episodios (#382): listas que juntan varias temporadas (unos 430 episodios de
  8.300 en una biblioteca real), reintentos a los 2, 8, 30 y 120 s, y en un vídeo de otra duración el botón ofrece lo que quede.
  Límite: el 21 % de los episodios de la muestra no tiene intro en AniSkip, y un especial numerado en medio de una lista desplaza
  uno la temporada siguiente.
- **AnimeFLV** (#383): una serie que la web no tiene recibía los episodios de otra temporada. Las filas guardadas antes no se borran solas.
- **Estadísticas** (#384): los días para acabar una serie y los minutos ya no cambian entre dos lecturas de los mismos datos.
- **Calidad del código** (#377-#380, #385-#387): plan y detalle en `docs/superpowers/plans/2026-12-30-code-quality-pass.md`.
- **CI y releases más rápidos** (#381): un PR tarda unos 130 s con caché (antes, 226 s) y el instalador de Windows entre 265 y 327 s (antes,
  742 s). El primer release tras un cambio de dependencias compila de cero si no se espera a la ejecución de `main`.
- **APK**: el trabajo de Android fallaba siempre por una acción que pide un paquete retirado; ahora compila (477 s con caché). Para publicarlo faltan
  los tres secretos `ANDROID_*` (`docs/android-release.md`). Sin probar: la firma y añadirlo a un release.
- Sin verificar: la intro en una ventana real, las webs reales tras el cambio de registro, y un teléfono.

## Lo que trae la v1.5.0 (2026-12-29, #375)
- **Dos dispositivos a la par con un código**, en la misma red y sin cuentas (Ajustes, Tus datos, «Con un código»). Cómo va por
  dentro: «Pairing with a code» en `AGENTS.md`.
- Probado en Linux con dos copias de la app en un ordenador: 31 pruebas de punta a punta, tres de ellas emparejando.
- Sin verificar: dos equipos distintos (el autor lo prueba con Linux y Windows), el cortafuegos de Windows, Android. El manga no
  viaja en la sincronización.

## Lo que trae la v1.4.0 (2026-12-25, #344-#372)
- **Visores**: el reproductor de cada web encaja en la ventana, menos anuncios, y un mensaje claro si la web no abre.
- **Al acabar una serie**: una tarjeta para puntuarla y con lo que viene después.
- **Pantallas**: un fallo de lectura se dice y se puede reintentar, el mismo gesto en todas las rejillas, iconos dibujados.
- **Manga**: deshacer marcas, cola de descargas que se puede parar, flechas entre capítulos, numeración.
- **Seguridad**: las webs abiertas no llegan a la app, a direcciones privadas, a descargas ni a permisos.
- **Linux**: tamaño de la ventana, listas de anuncios, aviso si faltan componentes de GStreamer, Alt+Izquierda, la tira de manga
  donde se dejó.
- Probado en Linux (`docs/superpowers/plans/2026-12-25-linux-validation.md`), 28 pruebas de punta a punta incluidas, y en Windows
  con el ejecutable de release y una copia de los datos: Alt+Izquierda en Descubrir y en la selección, mover varias series a la vez,
  AnimeYT reproduciendo con el servidor OK, el lector de manga con una web caída y todas las pantallas.
- Android, en un teléfono de verdad (Android 17, APK de depuración, tras publicar): primer uso, marcar, selección con Atrás, todas
  las pestañas, Descubrir y el lector de manga, sin cierres. «Ver» abre el navegador del teléfono, como estaba previsto.
- Sin verificar: el actualizador, el MSI, el `.rpm` y la barra de novelas (#365) en Windows. En el teléfono, las descargas.
- Plan de la tanda y lo que se dejó así: `docs/superpowers/plans/2026-12-24-experience-pass.md`.

## Lo que trae la v1.3.1 (2026-12-24)
- **Mega**: con «Pasar al siguiente», el episodio nuevo se abría pero se quedaba parado (desde la 1.1.0). El guion del visor no
  conocía el botón de Mega, que no carga el vídeo hasta que se pulsa.
- Probado en Linux con la app empaquetada, TioAnime y una copia de los datos: el arreglo, el botón del final, el paso nuevo del
  recorrido, las 28 pruebas de punta a punta, el sonido en los dos reproductores y Black Clover entero en AnimeYT. El programa
  del `.deb` arranca de cero y con datos. Sin verificar: el arreglo en Windows, el AppImage, instalar el `.rpm` y el actualizador.
- Menor, sin arreglar: con la ventana al ancho mínimo la pestaña «Ajustes» sale algo cortada.

## Lo que trae la v1.3.0 (2026-12-24, #341)
- **Un solo botón al final**: «Siguiente episodio», que marca el que acaba, y una ✕. Con «Pasar al siguiente» espera 5 segundos
  mientras se llena el contorno. Los cuadros sobre el vídeo dejan ver la imagen. El recorrido de anime pregunta si saltar la intro
  y si pasar solo. Plan: `docs/superpowers/plans/2026-12-24-next-episode-button.md`.
- Probado en Windows con vídeos reales, en el reproductor propio y en TioAnime. En Linux, ver la v1.3.1.
  Sin verificar: el modo de movimiento reducido.

## Lo que trae la v1.2.0 (2026-12-24, #338-#340)
- **Descargas en Pendientes**: sin texto en las casillas (se llenan mientras baja, una línea verde al borde cuando está), y
  «Descargarlo todo» cuenta solo lo que falta por bajar.
- **Web principal**: solo decide dónde se busca y se abre primero. Antes cambiaba la biblioteca, las listas, «Esta temporada» y
  los episodios de la ficha; y el primer escaneo de una web nueva duplicaba series y seguía temporadas que no tocaban.
- **Reproductor propio** para los descargados (`src/player/`, sección en `AGENTS.md`): saltar la intro, seguir donde se dejó,
  imagen al pasar por la línea, velocidad y siguiente episodio. Probado en Linux con vídeos reales y con la app empaquetada.
  La pantalla completa va también en GNOME con Wayland (con teclas simuladas). El sonido, probado en la v1.3.1.
- **Pruebas de punta a punta** (`npm run test:e2e`, Linux, 28 pruebas, fuera del CI): la app empaquetada con una biblioteca
  inventada, vídeos, clics y teclas de verdad. Encontraron que el reproductor montaba un instante el episodio anterior con el
  número del siguiente; corregido. Aparte, con red: una descarga real de 141 MB vista en el reproductor, y otra que pasó sola
  de tres servidores caídos al siguiente (cancelada a medias por lenta).

- **Arreglos de la prueba en Windows** (#340, 2026-12-24, con una copia de los datos): el cuelgue de toda la app al crear una
  ventana, el siguiente episodio que no pasaba solo a más de 1×, el vídeo de relleno de YourUpload, los `.ts`, «En emisión» que
  solo crecía y lo visto en webs que no se siguen.
- **Lo descargado se comprueba al arrancar**: un archivo que falta, el relleno o uno demasiado corto dejan de contar y se pueden
  volver a bajar. Solo se borra el relleno (dura 281,9 s exactos); sin la carpeta de descargas no se desmarca nada.
- **AnimeYT, series largas**: la página solo trae el último bloque de 50 episodios y la app lo daba por la lista entera (Black
  Clover empezaba en el 151, y lo anterior no se podía ver, marcar ni desmarcar). Ahora se lee entera; la ficha la relee sola.
- **Títulos con vocales largas** (ō, ū): se enlazan con AniList al escanear. Con los datos reales, 7 de los 9 que había.

- **Probado en Linux** (2026-12-24, antes de los tres puntos anteriores): los 28 tests de punta a punta (nuevo: un `.ts` en el reproductor
  propio, el paso solo a 1,5× y volver a empezar un episodio), visores y reproductor abiertos con 122 series actualizándose, y el
  relleno de YourUpload rechazado en una descarga real. Con datos reales, «En emisión» pierde solo un duplicado; Pendientes,
  Biblioteca y estadísticas no cambian.

## Abierto
- **Anuncios en Windows, marcos dentro de marcos**: el filtro de WebView2 no informa de las peticiones de un reproductor que va en el
  marco de otro marco, así que nada se bloquea ahí. Visto en AnimeYT, servidor Epsilon (`peeplayer.com`): tarjeta para adultos sobre
  el vídeo. El filtro se registra igual que en la 1.3.1.
- Una temporada nueva en una web sin fechas, si su título no se enlaza con AniList, no sale en «En emisión» hasta que se enlaza o
  se sigue. Enseñarla antes traería de vuelta las series que acabaron hace años.
- Las estadísticas se mueven un poco al añadir webs (la franquicia sale del título de cada web). Usar un título único por serie
  cambiaba de 525 a 552 animes con datos reales: hace falta otra idea.
- Sin probar en Windows ni Android: los capítulos para leer sin conexión. El paso de descarga del recorrido de manga solo tiene test.
- Sin probar en Windows: que el actualizador baje la versión nueva y compruebe la firma, el MSI, las otras cinco webs de novelas,
  tema claro, escalas, idiomas y uso largo. Android, sin probar nada de esto.
- Fallos menores y webs caídas: en la descripción de la #311. Entre ellos, MangaTaro y Atsumaru numeran distinto e inflan los
  pendientes.

## Lo que trae la v1.1.0 (2026-12-24)
- **Resumen del año**: 13 páginas que pasan solas, años anteriores y dos imágenes para guardar. No cuenta lo marcado de golpe.
- **Fechas entre ordenadores**: el JSON y la sincronización llevan el día de cada episodio (y el JSON, el de cada capítulo). Un
  archivo de antes no los trae: hay que exportar otra vez desde el ordenador viejo con esta versión.
- **Descargas**: prueba todos los servidores y las demás webs, no se queda a 0 y el fallo es solo un icono.
- **Reproductor**: tiempos de AniSkip según la duración del vídeo, y al acabar «Visto, y ver el N» encima del vídeo.
- **Tráileres**: YouTube daba el error 153 en la app instalada en Linux; ahora se ven.
- **Textos** revisados en los tres idiomas, con los géneros traducidos.
- Probado en Linux con una copia de la base. Sin verificar: Windows, Android, que el siguiente episodio se abra sin preguntar en
  una web real.

## Publicado
- Última versión: **v1.5.2** (2026-12-31), descrita arriba. Antes, **v1.5.1** (2026-12-31), **v1.5.0** (2026-12-29), **v1.4.0** (2026-12-25), **v1.3.1**, **v1.3.0**, **v1.2.0** y **v1.1.0** (2026-12-24), también arriba.
- **v1.0.0** (2026-12-24, #315-#335). Sin migración de la base de datos.
  - Prueba de punta a punta antes de publicar, en Windows, con el instalador NSIS y un identificador aparte: instalar, reinstalar
    encima, usuario nuevo, copia de una biblioteca real (sin pérdidas), ver, descargar, manga, ajustes y reinicio. Encontró que la
    insignia de Pendientes y la lista podían diferir en uno tras enlazar en segundo plano; corregido.
    Sin verificar: el actualizador desde la 0.39.0, y Linux y Android a mano.
  - **Equipos modestos (#335, 2026-12-24)**. Plan y medidas: `docs/superpowers/plans/2026-12-24-small-computers.md`.
    - Una ruedecita oculta redibujaba la ventana sin parar: dibujar en reposo baja del 6-9 % de un núcleo al 0-1 %.
    - En Windows la app suelta memoria cuando no está delante: con un episodio abierto, de unos 680 a 310-340 MB a los 30 s.
    - El proceso de la app pasa de unos 90 a unos 50 MB. El motor gráfico de WebView2 sigue siendo casi todo (200-350 MB).
    - Sin verificar: un equipo lento o de 4 GB de verdad, gráficas antiguas, Linux y Android a mano.
  - **Velocidad (#333, 2026-12-24)**. Plan y medidas: `docs/superpowers/plans/2026-12-24-speed-pass.md`.
    - Pendientes, Biblioteca, En emisión, Estadísticas, los filtros del Catálogo y el gusto de Descubrir se calculan en segundo
      plano tras cada cambio: de 25-190 ms a menos de 0,05 ms cuando ya están listos. CPU en reposo tras arrancar: del 1 % al
      3-6 % de un núcleo.
    - El reproductor limpio tapa antes la página de la web y la insignia de Pendientes siempre dice lo mismo que la lista.
    - Probado en Windows con el ejecutable de release y una copia de la base. Sin verificar: Linux a mano, cuánto se ve la
      página antes del reproductor, otras webs que TioAnime y una sincronización completa del catálogo.
  - **La primera vez (#332, 2026-12-24)**. Plan y medidas: `docs/superpowers/plans/2026-12-24-first-run.md`.
    - Tras el idioma sale «¿Qué has visto ya?»: trae la lista pública de AniList o MyAnimeList por nombre de usuario (o el
      archivo de MyAnimeList), sagas enteras con un clic y pegar una lista. También desde Biblioteca y Pendientes vacías,
      Ajustes y Ctrl+K. «▶ Ver» en el Catálogo abre el primer episodio que falta.
    - animeyt.cc titula igual todas las temporadas: sus secuelas no se enlazaban y ahora sí. Lo que se está viendo y no está en
      la web activa se busca en las demás.
    - Probado en Windows con el ejecutable de release y datos vacíos: 575 títulos de AniList, marcar, guardar, Pendientes y
      Death Note hasta el reproductor. Sin verificar: Linux y Android a mano, un archivo real de MyAnimeList, una lista privada
      y pegar una lista en la pantalla real (solo tests).
    - El catálogo de arranque publicado tiene unos dos meses; subir uno nuevo espera el permiso del autor.
  - **Tanda de la noche del 2026-12-24** (#315-#326 y #328-#331, sin release a petición del autor). Sin migración ni cambio del
    formato de sincronización. Plan y medidas: `docs/superpowers/plans/2026-12-23-overnight-adblock-motion-speed.md`.
    - **Bloqueo de anuncios (#317)**: el filtro llega a los reproductores incrustados (antes solo a la página), las listas se
      actualizan solas y las ventanas emergentes reciben una ventana falsa.
    - **Reproductor**: sigue en el minuto donde se dejó y pregunta al acabar (#319), saltar intro y créditos con AniSkip
      (#321, botón, automático o nada en Ajustes), «Seguir viendo» en Pendientes (#322),
      abre el último servidor que elegiste y viste en esa web, con su nombre real en los botones (#329).
    - **Nuevo**: «Tu 2026 en anime» en Estadísticas, con imagen para guardar (#323); «¿Qué veo hoy?» en Pendientes, una lista que
      cabe en el tiempo que hay (#324); la saga completa en orden de estreno en la ficha (#326); búsqueda rápida Ctrl+K, botón
      del siguiente episodio en la ficha y movimiento más fluido (#316); luz de la portada en la ficha (#325).
    - **Velocidad (#318)**: enlazado de arranque, Descubrir, sincronización de progreso y estadísticas entre un 10 y un 50 % menos.
    - **Arreglos**: los menores de la #311 (#315) y Dr. STONE 2, que se volvía a enlazar con la primera temporada en cada
      arranque (#320).
      El vídeo empezaba de cero en los servidores con JW Player en vez de seguir donde se dejó (#328), y las sinopsis de TioAnime y MonosChinos enseñaban `d&iacute;a` (#331).
    - Probado en Windows con el ejecutable de release sobre una copia de la base: «Seguir viendo» abre el episodio, sigue en su
      minuto, sale «Saltar créditos», pregunta al acabar y «Visto, y ver el 2» marca y abre el siguiente; el resumen del año y
      su imagen; una fila de «¿Qué veo hoy?», un título de la saga y el servidor recordado en TioAnime.
    - Sin verificar: Linux y Android a mano, la app instalada con su instalador, el botón de saltar con el vídeo en pantalla
      completa real, los créditos seguidos de una escena, la actualización de las listas en una app abierta varios días, la
      página de manga del resumen con lecturas reales y las mejoras de tiempo medidas desde la interfaz.
    - Límites: el servidor recordado solo va en TioAnime, AnimeFLV, JKAnime y MonosChinos, y no en espejos de otro dominio. Filemoon y AnimeYT piden comprobación humana y Doodstream no resolvía. Una película que AniList no enlaza como
      precuela o secuela se queda en «Relacionados».
      La cuenta de anuncios bloqueados puede perder los últimos segundos al cerrar la app.
- Antes: **v0.39.0** (2026-12-23, #313): capítulos de manga, manhwa y novelas para leer sin conexión (ficha,
  Pendientes, ajustes), lecturas repetidas de Pendientes y En emisión desde memoria (15 ms a 1 ms), un capítulo que ya está en
  disco se abre sin preguntar a su web, y la insignia de Pendientes cuenta capítulos en modo manga. Probado en Linux con
  descargas reales y la red cortada. Plan: `docs/superpowers/plans/2026-12-23-offline-reading-and-speed.md`.
- Antes: **v0.38.1** (2026-12-23, #308, #310 y #311). La 0.38.0 se retiró a los pocos minutos; su borrador está borrado.
  - **Arreglos de la pasada en Windows (#311)**: Pendientes se entera de que una descarga acabó, «Elegir web» vuelve a
    preguntar a las webs con lista antigua, la barra de servidores no tapa el vídeo de GogoAnime, AnimeLand no guarda
    episodios de otras series y las portadas de Aniwaves cargan. En Windows también: instalador y actualización desde la
    0.37.0 sin perder datos, primer arranque sin conexión, novelas en español e inglés.
  - **CI (#310)**: unos 2 min en Linux y 3 en Windows con caché (antes 9 y 11 en frío).
  - **Novelas**: siete webs de texto (LNORI, LibRead, Baka-Tsuki, ReadNovelFull, Bunkobon, TuNovelaLigera, SkyNovels); en
    Pendientes salen con el mismo bloque que anime y manga, con «Leer».
  - **Manga**: diez fuentes consultadas a la vez y un emparejador que tolera variantes del título; de 60 títulos populares se
    leen 57 en español (antes 42) y 60 en inglés. Tira vertical en manhwa/manhua y cambio automático de fuente.
  - **Una sola app**: Pendientes, Biblioteca, Catálogo, ficha y Estadísticas comparten componentes en anime y manga.
  - **Velocidad**: HTTP directo antes que el navegador (listado 9,9 s a 0,76 s; refresco sin novedades 7,9 s a 0,7 s),
    respuestas de AniList guardadas, una sola petición para el inicio de manga.
  - **Recorrido guiado** sobre la app real, uno de anime y otro de manga; seguir una serie trae sus episodios al momento;
    «Elegir web» busca en las demás y descarga; la primera vez solo se pregunta el idioma.
  - **Linux**: los botones de servidor del reproductor limpio funcionan, los desplegables siguen el tema y la app ya no se
    cae al abrir una ficha con el renderizado por software.
  - **Sitios**: AnimeLand y Aniwaves vuelven a leerse; JKAnime lista todas las series en emisión.
  - Sin verificar: Android, tema claro a 960 px en todas las pantallas, el recorrido en móvil, el
    `<select>` de servidores de AnimeFenix, MonosChinos en el reproductor limpio.
  - MangaDex: se piden también los títulos «erotica» (Berserk, Vagabond), decisión del autor; «pornographic» no.
  - Plan: `docs/superpowers/plans/2026-12-22-manga-novels-speed-parity.md`.
- Antes: **v0.37.0** (2026-12-21): botón «Descargar todo» en Pendientes, y el progreso que espera episodios
  cuenta en la biblioteca (al enlazar a otro sitio ya no se perdía). Sin verificar: el botón pulsado en la app real.
- Antes: **v0.36.0** (2026-12-21): importar la biblioteca desde el JSON exportado (`db/import.rs`), el export
  lleva estado, nota y comentario, y el progreso pendiente ya no se pierde al enlazar o fusionar una fila. Probado con un
  fichero real de 5.272 anime sobre una copia de la base (5.229 importados, 43 sin identificar). Sin verificar: el botón
  en la app real, el enlace en segundo plano tras importar y Android.
- Antes: **v0.35.0** (2026-12-20): soporte de Linux (#301). Detalle de lo arreglado y probado:
  - 2026-12-20 **soporte de Linux** (rama `fix/linux-support`). Arreglado: el scraper no estaba implementado fuera de
    Windows (0.34.0 en Linux no podía escanear ningún sitio; ahora `eval()` usa WebKitGTK), el bloqueador de anuncios
    del visor no hacía nada (filtro de contenido WebKit con la lista de hosts), «mostrar en carpeta» devolvía
    `not supported`, se mostraba un desinstalador que solo existe en Windows y los paquetes no traían los plugins de
    GStreamer. CI pasa clippy también en Linux. Probado en Ubuntu 26.04 (WebKitGTK 2.52): escaneo y refresco de
    animeytx, tioanime, animeflv, jkanime, gogoanime, monoschinos y animefenix (jkanime falló una vez y funcionó dos),
    portadas, reproductor limpio, una descarga completa abierta en el reproductor del sistema, bloqueo de un host de
    anuncios, `.deb` y AppImage construidos y arranque del AppImage.
- Antes: **v0.34.0** (2026-12-19): lectura de novelas ligeras dentro de la app (Baka-Tsuki y ReadNovelFull en inglés, TuNovelaLigera en español) y Weeb Central y Mangapill como fuentes de manhwa (#296-#298). Sin verificar en la app real: maquetación, teclado, tema y «atrás» de Android del lector, y un manhwa leído de punta a punta. Detalle en la entrada siguiente.
- Antes: **v0.33.0** (2026-12-12): estados de anime (Viendo, Por empezar, Completado, En pausa, Dropeado) para todo el
  grupo entre sitios, solo Viendo llena Pendientes y las Completadas siguen buscando temporada nueva (#282); nota 0-10 y
  comentario personal en anime y manga con orden por nota, estadísticas y pesos en Descubrir (#284); títulos relacionados
  que se abren dentro de la app con historial (#280); pantallas de manga (biblioteca, catálogo, Pendientes, Estadísticas
  y ficha) con la estructura de anime, barras de progreso verdes y píldora «Cap N»/«Vol N» (#286-#288, #291; #292 quitó
  el CSS, helpers y claves de manga sin uso, sin cambios visibles); la auditoría de UI (#281: banner con menos de 4
  series, chips solapados, indicador de escaneo sin hover y sobre el lector, «Ponerme al día» cortado en móvil, menús
  sin scroll, safe-area en fondos modales) y las filas del catálogo sin barra de scroll vacía (#289). Plan de paridad:
  `docs/superpowers/plans/2026-12-11-ui-anime-manga-parity.md`, completo. **El sync pasa al esquema 2: una app anterior rechaza el documento nuevo
  hasta actualizarse, hay que actualizar todos los dispositivos.** 14 archivos en la release (la tarea del APK de
  Android se salta sin secretos). Sin verificar: «atrás» físico de Android en los relacionados, un aviso real de
  temporada nueva de punta a punta, sync entre dos dispositivos reales con el esquema 2, `ScoreNote` sin test de
  componente (no hay entorno DOM en vitest), el encabezado del anillo y el espaciado del mapa de calor en Estadísticas de
  manga, una pantalla táctil real, el lector y el indicador de escaneo con datos reales (#281 los midió sobre réplicas), un
  Android real, y unas 40 claves de i18n sin referencia literal que no se tocaron. En #291 el Catálogo anime móvil dejó
  dos estantes en esqueleto en una pasada (también ocurre al cargar solo anime; probable límite de AniList de la
  instancia de prueba; no reapareció en la última comprobación de #292, aunque su descripción no lo recoge). Diferencias
  menores que se dejaron: el buscador de manga se estrecha con más controles y su estado vacío conserva «Ir al catálogo».
- Anterior: **v0.32.0** (2026-12-11): «Ponerme al día» en Pendientes, fechas estimadas con «≈», contador de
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

## Notas antiguas y pendientes
- Lo que `develop` tiene sin publicar está arriba del todo.
- Salió en 0.34.0:
- 2026-12-19 manhwa y novelas (#296-#298, en `develop`): Weeb Central y Mangapill como fuentes de capítulos en inglés; lectura de novelas ligeras dentro de la app (`novel/`: Baka-Tsuki y ReadNovelFull en inglés, TuNovelaLigera en español; lector de texto, lista de capítulos, caché `novel_cache` de 100 MB, tablas `novel_*` aditivas). Plan: `docs/superpowers/plans/2026-12-19-manhwa-and-light-novels.md`. Cada PR pasó 2-3 rondas de revisión independiente. Sin verificar: ninguna de las dos cosas se ha usado en la app real (solo tipos, build, tests y tres pruebas en vivo de las fuentes); maquetación, teclado, tema y «atrás» de Android del lector; un manhwa leído de punta a punta; las imágenes de Mangapill con el User-Agent de la app. Límites: los números de capítulo de novela son posiciones de la lista de cada sitio, las marcas de lectura van solo por número (dos idiomas con el mismo número comparten marca), Royal Road, Scribble Hub y FreeWebNovel dan 403 (Cloudflare), Weeb Central omite series con capítulos solo con prefijo de temporada (Tower of God), la API de Olympus no resolvía (no integrada). Reddit no se pudo consultar: Reddit bloquea las herramientas; las fuentes salen de la lista de plugins de LNReader y de sondeos a mano.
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
- **Sin arreglar, sitios** (vistos el 2026-12-20, fallan en cualquier sistema):
  - AnimoraTV: `www.animoratv.com` devuelve un error TLS, también con `curl`; la app lo muestra como página que no
    llegó a estar lista.
- **Linux, limitaciones**: las descargas no pasan por
  antivirus, las credenciales de Drive se guardan sin cifrar y no hay desinstalador en la app.
- **Linux, sin verificar**: reproducción de vídeo dentro del visor (el servidor probado respondía «File no longer
  accessible»; WebKitGTK declara H.264 por MSE), tráilers de YouTube, lectura de manga y novelas, copia y
  sincronización con Drive, «mostrar en carpeta», actualización automática, AppImage en otra distribución y escaneo
  desde el build de release. En Linux `tools/sandbox` se maneja con `webkit.mjs` (`--headless`).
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
`node tools/sandbox/start.mjs` abre la app sobre una copia de la base real (ver `tools/sandbox/README.md`);
con `--no-port`, sin el puerto de depuración por el que Defender puede matarla.
`AOT_DOWNLOAD_PREFER=<host>` y `AOT_CATALOG_SNAPSHOT_URL=<url>` solo para desarrollo.
