# Última pasada antes de publicar (2026-12-25)

`develop` en 0154eef (#344 a #367) frente a la 1.3.1 publicada. Ubuntu 26.04, WebKitGTK 2.52.6; paquetes hechos y probados en
contenedores de Ubuntu 24.04. Siempre con datos inventados o una copia. **Ningún fallo que impida publicar.**

Siguen abiertos y fuera de `develop`: #368, #369 y #370 (tercera tanda) y #371 (de esta pasada).

## Probado

| Qué | Resultado |
|---|---|
| **Base**: `tsc`, 641 tests de la interfaz, colores, capas, clippy, 1892 tests de Rust, 28 e2e | Todo bien (20 tests de Rust ignorados, como siempre) |
| **`.deb`** encima de la 1.3.1 | Series, episodios y ajustes idénticos; nombre, icono y lanzador bien; el reproductor propio reproduce |
| **AppImage** en un sistema sin WebKit ni GStreamer | Arranca con los mismos datos y reproduce |
| **Primer arranque** con red | Bien en X11 (AppImage) y en Wayland (binario del `.deb`), también reproduciendo |
| **Primer arranque** sin red (X11) | Lo dice y deja reintentar o elegir otra web |
| **TioAnime** | Mega, Voe y YourUpload reproducen; pantalla completa bien. El Mega de un episodio no arrancó; con otro episodio, sí |
| **JKAnime** | Desu reproduce; Magi, Mega y Streamwish cargan y caben, sin llegar a verlos reproducir |
| **MonosChinos** | Mega, Voe y Savefiles reproducen; cambio de servidor bien |
| **GogoAnime** | Reproduce; pantalla completa y vuelta bien |
| **AnimeFLV** | Voe reproduce y cabe |
| **AnimeYT** | Cabe, reproduce y pantalla completa, pero solo tras la comprobación de robot (ver nota) |
| **Selección** en bibliotecas y catálogos, de anime y manga | Escape, Cancelar, atrás y el lote salen de la selección sin cambiar de pantalla. El foco vuelve a «Seleccionar» con Cancelar y con el lote; con Escape se queda en la tarjeta |
| **Alt+Izquierda** | No hacía nada en Linux: arreglado en #371 |
| **Lote largo en Listas** (4035 títulos), atrás a mitad | La barra se cierra, el lote termina y no se pierde nada |
| **Flechas de capítulo** del lector de manga | Primero y último desactivados; de derecha a izquierda cambian de lado; no marcan como leído |
| **Barra de la novela** (#365) | Arrastrarla no marca; llegar al final con la rueda, sí |
| **Textos de actualizar** (#362) | Bien en es, en y ca |
| **Web que no abre** (#360) | Puerto cerrado, certificado malo y nombre inexistente: mensaje en los tres idiomas. Con 403, 404 o un marco roto se deja la página |
| **Aviso de GStreamer** (#364) | Sale con los cuatro conjuntos de complementos que quité, en los tres idiomas; con todo instalado, reproduce |
| **Terminar una serie** | La tarjeta espera a la ventana principal si el reproductor está a pantalla completa; con siguiente temporada y con la pregunta del final se ven las dos, sin taparse, a 1280 y 940 |
| **60 aperturas y cierres del visor** | 227 MB (221 en la 1.3.1), un solo proceso web. Reproductor propio, 30 veces: 203 MB |
| **Congelar el proceso** 45 s, en reposo y reproduciendo | Responde en unos 0,2 s, sin reinicio ni `hang.log` |
| **16 pantallas** en oscuro y claro, 1280 y 940, es y ca | Sin errores de la app. «Ajustes» sigue cortado a 940 en español (ya conocido) |

Las webs se miraron a 1280x832 y 940x600.

CPU en reposo con 1500 títulos inventados, en % de un núcleo, sin ninguna animación en marcha:

| | Pendientes | En emisión | Biblioteca | Catálogo | Estadísticas | Ajustes |
|---|---|---|---|---|---|---|
| 1.3.1 | 45,8 | 6,3 | 0,2 | 18,5 | 0,3 | 0,3 |
| `develop` | 3,5 | 3,8 | 0,2 | 1,5 | 0,8 | 0,2 |

**Nota sobre AnimeYT.** Mi guion pulsó dos veces, sin mirar, «Click to show that you're not a robot» de Filemoon (en MonosChinos y en
AnimeYT). No debía. En AnimeYT el vídeo empezó después de eso, así que no vale como prueba de que vaya sin intervención: hay que
abrirlo a mano.

## Anuncios

| Servidor | Qué se ve |
|---|---|
| Savefiles | Un anuncio de vídeo de 10-15 s (`vidwestxyz.com`) mientras las listas no están preparadas, unos 18 s tras el primer arranque o una actualización. Después se para. En la 1.3.1 también salía |
| Voe | Ninguno en unos 20 s. Contacta con `feafree.org` y `periodpennavigation.com`, además de su espejo `brittanytotalunder.com` |
| Mixdrop | Ninguno, pero el vídeo no llega a empezar (abajo) |

## Fallos

| Fallo | Cómo repetirlo | Estado |
|---|---|---|
| Alt+Izquierda no vuelve atrás en Linux | Biblioteca, «Seleccionar», Alt+Izquierda | Arreglado en #371, con teclas reales antes y después |
| Alt+Izquierda descarta la tarjeta en Descubrir | Descubrir, Alt+Izquierda. Por el código, también en Windows y en la 1.3.1 | Arreglado en #371 |
| Savefiles: la imagen se congela y el tiempo sigue | Un episodio concreto de MonosChinos, servidor Savefiles | No es de la app: igual en la 1.3.1 y en WebKitGTK solo |
| Mixdrop no empieza | Cualquier vídeo suyo de los probados | No es de la app: igual en WebKitGTK solo |
| Si falla parte de un lote y ya se ha pulsado atrás, no se ve el mensaje y los fallidos quedan seleccionados | Solo leído en el código (`ListasView.tsx`, `BulkActionBar.tsx`) | Sin arreglar, menor |
| La barra de servidores de AnimeYT se ve gris claro al reproducir | AnimeYT, reproducir y no mover el ratón | Sin arreglar, estético |

## Sin probar

- Suspender el equipo de verdad (solo se congeló el proceso), sonido, gráfica y escalado reales, y KDE.
- El actualizador, el `.rpm`, Google Drive y la sincronización entre dos equipos.
- Pantalla completa en JKAnime y MonosChinos. En AnimeFLV (Voe) ni la F ni el doble clic la activaron, y no probé su botón.
- El botón de la siguiente temporada en la tarjeta de fin de serie, y el primer arranque sin red en Wayland.
- Windows: #365, #368, #369 y #371 solo se han usado en Linux (en Windows pasa la CI).

---

# Validación en Linux de la pasada de experiencia (2026-12-25)

Qué se ha probado en Linux de lo que lleva `develop` sin publicar (#345-#347, plan `2026-12-24-experience-pass.md`), qué fallos
han salido y qué se ha hecho con ellos. Commit final probado: **`87abf65`**. No se ha tocado `main`, ni tags, ni releases.

**En corto**: lo nuevo funciona en Linux. Han salido siete fallos que merecía la pena arreglar y están en `develop`; cuatro son solo de
Linux (tres de la app y uno de las pruebas). Quedan detalles menores apuntados abajo, varios en archivos que lleva otro equipo.

## Equipo
Ubuntu 26.04.1, kernel 7.2.9, GNOME 50 en **Wayland** (también X11 con Xvfb y Xwayland), WebKitGTK **2.52.6-0ubuntu0.26.04.2**, GStreamer 1.28.2.
Gráficas: Intel UHD 630 y AMD Radeon RX 5500M. No hay KDE. Se ha usado siempre la caja de pruebas, con una biblioteca inventada
o una copia; nunca los datos de la app instalada. Las pruebas en Wayland son en un GNOME real sin pantalla, con ratón y teclado simulados.

## 1. Comprobaciones base
| Comprobación | `61ca31b` (al empezar) | `87abf65` (al acabar) |
| --- | --- | --- |
| `cargo clippy -D warnings` | limpio | limpio |
| `cargo test` | 1868 pasan, 19 ignorados | 1870 pasan, 0 fallan, 19 ignorados |
| `npx tsc --noEmit` | bien | bien |
| `npx vitest run` | 595 (88 archivos) | 592 (88 archivos), 0 fallan |
| `npm run build` | bien | bien |
| `check-css-tokens` | 36 (límite 36) | 36 (límite 36) |
| `arch-check` | ok | ok |
| `npm run test:e2e` | 28 passed, 0 failed | **28 passed, 0 failed** |

**Paquetes** (de `b442303`): el `.deb` y el AppImage arrancan en Wayland y en X11, con y sin `WEBKIT_DISABLE_DMABUF_RENDERER=1`
(8 combinaciones). Ventana en 0,4-1,1 s, viva a los 6 s y sin errores en el registro. En 1 de 13 arranques del `.deb` en X11, con la máquina
cargada, no se pintó la barra de título propia; no se ha repetido en 12 más. El `.deb` se ha extraído, no instalado.

## 2. Lo nuevo, usando la app
| Punto | Resultado | Cómo |
| --- | --- | --- |
| Fin de una serie | Funciona | Con el botón de Pendientes, la ficha y la nota; a la vez que la pregunta de «episodio acabado» salió el fallo 5, ya arreglado. Sin probar: con el reproductor propio a pantalla completa y que una sincronización entre equipos no la enseñe |
| Deshacer | Funciona | Un episodio, varios y «Marcar todo como visto»; también con otras cuatro series marcadas en medio. Se niega si la serie se volvió a marcar |
| Descargas | Funciona | Parar, volver a empezar y matar la app a media descarga |
| Botón que pide confirmar | Funciona | Una pulsación pregunta, vuelve solo a los 4,8 s, con Escape, al perder el foco y al pulsar fuera; la doble pulsación no borra |
| Descubrir | Funciona | A 940x600 se ven los tres botones y deshacer; cada decisión deshecha con Ctrl+Z y con el botón, que solo retrocede una (igual en v1.3.1) |
| Mapa de estadísticas | Funciona | 0,0 % de procesador en reposo |
| Sin conexión | Funciona | Red cortada de verdad: el primer uso avisa a los 3,5 s y se puede reintentar; actualizar responde a los 0,3 s |
| Biblioteca tras una ficha, foco de las pestañas | Funciona | El contador cambia al volver; el borde del foco se ve entero |
| Seguridad | Funciona | Las páginas del visor no llegan a las órdenes de la app ni a direcciones internas. La descarga oculta es el fallo 1. Los JSON y EPUB enormes, solo con tests unitarios |

**`feature/night-polish`** (`d3294a9`, sin fusionar): «999+» cabe a 940 px, la búsqueda de la biblioteca se lee, la biblioteca de manga
cuenta títulos y Ctrl+K abre en modo manga. Sin confirmar: que ahí salga primero el manga, y que «En emisión» descanse sin el foco
(mi ventana siempre lo tenía).

## 3. Diferencias con Windows
| Punto | ¿Hay que cubrirlo? |
| --- | --- |
| Permisos de las páginas (cámara, avisos...) | No: WebKitGTK los niega |
| Descargas de una página oculta | Sí, hecho (#349) |
| Visor sin conexión | **Sí, pendiente**: queda una página en blanco con un texto técnico en inglés («Error resolving…»). Hay que atender `load-failed`; `fix/night-viewer-error` solo cubre Windows |
| `AOT_ADBLOCK_LOG` | Solo existe en Windows; en Linux los filtros los aplica WebKit y no dice qué corta. No urge |

## 4. Fallos arreglados
1. **Alta, seguridad, solo Linux.** Una página abierta en una ventana oculta podía guardar archivos en Descargas sin preguntar.
   Ya en v1.3.1. WebKitGTK guarda lo que se le ofrece si nadie lo cancela. → #349 (`viewer_guard.rs`, `deny_downloads`).
2. **Media.** Deshacer «Marcar todo como visto» devolvía mal las fechas de los episodios. Ya en v1.3.1. → #348 (`commands/seen.rs`).
3. **Media, solo Linux.** La ventana se abría a 940x600 y no a 1280x832 en Wayland: 4 de 4 en v1.3.1, 0 de 4 después. GTK dice 0x0 antes de
   dibujar, y el ajuste a la pantalla la encogía. → #350 (`window_fit.rs`).
4. **Media, solo Linux.** Tras una actualización de WebKitGTK que cambie el formato, las listas de anuncios ya compiladas no se podían leer y nadie las
   rehacía: quedaba solo la lista corta, para siempre y sin aviso. Reproducido 2 de 2; ahora se rehacen en la misma sesión, y las viejas
   sirven mientras se compilan las nuevas. Ya en v1.3.1. → #351 (`ad_block/webkit.rs`).
5. **Media.** La pregunta «has llegado al final» tapaba del todo el «Deshacer» de Pendientes a 940x600. Esas dos piezas están igual en
   v1.3.1. → #352 (`watched.css`, `finished-show.css`).
6. **Baja.** Tras pulsar «Deshacer» y apartar el ratón, el aviso siguiente no se iba nunca: 2 de 2 antes, 0 de 2 después. El
   componente es el mismo de v1.3.1. → #352 (`UndoToast.tsx`).
7. **Baja, pruebas.** En GNOME los e2e salían a internet: el proxy que cierra la red no se tenía en cuenta. → #353 (`tools/e2e/app.mjs`).

Cada PR: revisión independiente de solo lectura, CI verde y merge `--no-ff`.

## 5. Fallos sin arreglar
| Gravedad | Fallo | Por qué se deja |
| --- | --- | --- |
| Media | Visor sin conexión en Linux (sección 3) | Es de la rama de otro equipo; falta su mitad de Linux |
| Baja | `.seg-btn`, `.chip-toggle` y `.spotlight-nav` salen en la letra del sistema y no en Inter: les falta `font-family: inherit` | `styles.css`, de otro equipo |
| Baja | JKAnime a 940x600 pierde la barra de servidores (a 1280x800 está) | `clean_player`, de otro equipo |
| Baja | AnimeYT: franja blanca bajo el vídeo (46 px a 1280x800, 37 a 940x600) | `clean_player`, de otro equipo |
| Baja | AnimeFLV, servidor «HLS»: negro. La web enmarca un `.m3u8` suelto y WebKitGTK no lo abre como página | Límite del motor; los otros servidores van |
| Baja | TioAnime, servidor Mega del episodio probado: no arranca, tampoco en un WebKitGTK sin la app. Voe y YourUpload van | No es de la app |
| Baja | Si la red rechaza la conexión, o falla el certificado, cada web espera 40 s (`scraper_engine.rs:455`) | No pasa al estar sin conexión |
| Baja | El primer arranque de todos pasa unos 15 s sin las listas completas de anuncios | Hay que compilarlas; la lista corta sí está |
| Baja | «Escaneando listado de estrenos» sale en español en los otros idiomas (`commands/scan.rs:224`) | El texto también sirve para reconocer la fase (`lib/progress.ts`): pide un cambio aparte |
| Baja | En Wayland la ventana mide 1280x869: GTK suma los 37 px de una barra que no se ve | En 1366x768 se abre maximizada y cabe |
| Baja | Un aviso de error que sustituye a otro en los 200 ms de su salida, usando solo el teclado, puede quedarse | Visto al leer el código; muy raro |
| Baja | «Marcar todo como visto»: si falla la segunda parte y también su reversión, la primera queda marcada. Y deshacer no se entera de marcas que llegan por sincronización | Visto al leer el código |
| Baja | Novelas de LNORI: la letra capital queda pegada a la palabra siguiente | No es de Linux; sin investigar |

## 6. Búsqueda de fallos de Linux
- **Ventana** (Wayland, dos monitores): arrastrar, doble clic, maximizar, los bordes y esquinas, mínimo, minimizar y pasar al otro
  monitor, bien. Escalas de 125, 150 y 200 %, solo el arranque.
- **Visor** (con clics de verdad; ningún clic abrió ventanas de anuncios):

| Web | Durante la validación | En `87abf65` |
| --- | --- | --- |
| Gogoanime (Wayland) | Arranca sola, saltar intro, S, pantalla completa, sigue donde se dejó | Igual; saltar no repetido (el vídeo ya iba más allá) |
| TioAnime | Voe y YourUpload | Voe |
| MonosChinos | Mega y Filemoon | Mega |
| JKAnime | Desu, Magi y Mega; Tengu caído en la propia web | Desu |
| AnimeLand | Reproduce | Reproduce |
| Aniwaves | Reproduce | Reproduce con un clic |
| AnimeFLV | Voe y MP4Upload | No repetida |
| AnimeFenix | Reproduce | No repetida |
| AnimeYT | Reprodujo tras tres clics de mi guion | **Sin reproducir**: el reproductor pide pulsar «para verificar que eres humano» y ahí me he parado. Igual con el binario de antes de #351. Quizá uno de los tres clics de antes cayó en esa comprobación; hay que probarla a mano |
| AnimoraTV | Caída (fallo TLS) | No repetida |

- **Reproductor propio** (Wayland): MP4 y TS, pantalla completa con F y doble clic, Escape, flechas y espacio; sin tarjeta de sonido también abre.
- **Animaciones**: 60 cambios de pestaña seguidos y 10 fichas con transición sin errores; peor fotograma 53 ms. Hubo una parada de 3 s en
  una app recién abierta que no se repitió en 3 intentos. Lista de 697 títulos: 29 ms por fotograma de mediana al desplazarla
  (14 ms con DMABUF desactivado).
- **Consumo en reposo** (versión release, 60 s por pantalla): Pendientes 0,4 %, En emisión 1,9 %, Biblioteca 0,3 %, Catálogo 0,5 %, Estadísticas 0,3 %. Ajustes dio
  4,3 % una vez y 0,0-0,1 % en dos medidas posteriores. De 382 a 465 MB. Ninguna animación en marcha.
- **Memoria con el uso**: 10 episodios abiertos y cerrados, de 474 a 476 MB. Tras media hora de pruebas variadas, unos 1000 MB; 120 cambios de
  pestaña más no la suben (1009, 1010, 935, 953).
- **Manga y novelas**: lector en tira y por páginas, teclado, descarga y lectura sin conexión, bien.
- **Lo demás**: Ctrl+K, teclas 1-6, ayuda, claro y oscuro, foco del teclado siempre visible, avisos del escritorio y tráiler, bien. Tras
  40 s con el proceso congelado la app sigue sin reiniciarse. Exportar, importar y los tres idiomas, en los e2e.

## 7. Sin probar
KDE; sonido real; suspender el equipo de verdad; entrar en Google Drive; instalar el `.deb` y el actualizador; más de 1000 títulos en una
lista; usar la app un rato largo a 125, 150 y 200 %; y lo marcado arriba como «sin probar», «sin confirmar» o «no repetida».

# Tercera tanda (2026-12-25)

Incluye lo que quedaba de la segunda. Equipo: Ubuntu 26.04, GNOME 50 en Wayland, WebKitGTK 2.52.6. Sistema limpio: contenedores de Ubuntu
24.04 con WebKitGTK 2.52.6. Siempre con bibliotecas inventadas y en carpetas temporales. Casi todo se probó en Xvfb, sin tarjeta gráfica; se dice
dónde fue en Wayland.

**Commits probados**: `8fe9355` (develop con #355 a #358), `c7541c5` (#359) y `c318667` (develop con #359 a #364). Los tres pasan `tsc`,
vitest, `clippy`, `cargo test --lib` y los 28 e2e. Con el equipo compilando a la vez, los e2e dieron 2 y 3 fallos distintos cada vez;
repetidos con menos carga, `c318667` pasó los 28. `8fe9355` no se repitió.

## Pull requests
| PR | Qué | Estado |
| --- | --- | --- |
| #357 | Pasar al siguiente espejo en cuanto una web no abre | Fusionado |
| #358 | Letra capital de LNORI | Fusionado |
| #360 | Aviso cuando una web no abre, también en Linux, y fuera el velo negro que lo tapaba en los dos sistemas | Fusionado |
| #362 | Textos de progreso en el idioma de la app | Fusionado |
| #364 | El reproductor dice qué falta si no hay GStreamer | Fusionado |
| #365 | Novelas: arrastrar la barra hasta el final marca el capítulo | Fusionado |
| #368 | Biblioteca: mover varias a «Por empezar» ya no las saca | Abierto |
| #369 | La tira se abre en la página donde se dejó | Abierto |

## Probado, falla y sin probar
| Punto | Resultado | Cómo |
| --- | --- | --- |
| Web que no abre: puerto cerrado, nombre que no existe, certificado malo, sin red | Probado | Red aparte, quitando la ruta y la interfaz. «Reintentar» y la vuelta de la red cargan la misma dirección, con su consulta y su `#` |
| Un marco que falla no tapa el vídeo; 403, 404, descarga y navegación cancelada tampoco | Probado | Tres marcos rotos con el vídeo en marcha |
| #359: iconos, letra, ficha, catálogo, listas largas, nota | Probado, con fallos menores | Comentario en #359 |
| #355: encuadre en cinco webs reales, y cambio de servidor | Probado, con fallos que ya estaban | Comentario en #355 |
| #356: cuándo se da por leído, varios y «Deshacer», 25 y «Parar» | Probado, con fallos | Comentario en #356 |
| Barras superpuestas de GTK | Probado: igual que las clásicas | La app pone su propia barra de 10 px. En la tira ya marcaba; en novelas no, arreglado en #365 |
| `.deb` y AppImage encima de 1.3.1 | Probado | Series, episodios y ajustes idénticos; nombre, icono y lanzador correctos. Los paquetes se numeraron 1.3.2 solo para la prueba |
| Vídeo con los paquetes | Probado | `.deb` y AppImage, en X11 y en GNOME Wayland aislado. El AppImage, sin GStreamer ni WebKit en el sistema |
| Primer arranque con y sin red | Probado en X11 con el AppImage | Sin red lo dice y deja reintentar o elegir otra web |
| Sin plugins de GStreamer | Fallaba, arreglado en #364 | Negro con sonido, mudo o colgado, según lo que faltase |
| Memoria tras 30 aperturas y cierres | Probado: vuelve a su sitio | De 303 a 203 MB en el visor y de 314 a 246 en el reproductor; un solo proceso web. 1.3.1, igual |
| Suspender y reanudar | **Solo simulado** | Con los procesos congelados 70 s, en reposo y reproduciendo, sigue sin reiniciarse. Congelada 35 s, una descarga continúa donde iba, con la conexión cortada y con la conexión muerta |
| Tarjeta de fin de serie con el reproductor a pantalla completa | Probado | Espera a que se vuelva a la ventana principal |
| Una sincronización no enseña esa tarjeta | **Solo leído en el código** | El aviso sale únicamente de marcar episodios (`commands/seen.rs`) |
| «En emisión» descansa sin el foco | Probado | 0 pases en 20 s; en 1.3.1, 3 |

## Fallos sin arreglar
| Gravedad | Fallo | Ya en 1.3.1 |
| --- | --- | --- |
| Media | JKAnime: un anuncio flotante tapa controles y se queda el clic (`clean_player.js`, `markChain`) | Sí |
| Media | AnimeFLV con MP4Upload: ni botón de saltar ni progreso; el reproductor da duración 0:00 | Sí |
| Media | Doble clic en la marca de un capítulo: se pierde «Deshacer» y quedan marcados los anteriores (`useMarkUndo.ts`) | No tenía «Deshacer» |
| Media | Contador de una novela: «Deshacer» devuelve el número, no las marcas (`NovelProgress.tsx`) | No comparable |
| Media-baja | Obra terminada leída hasta el 200 de 201: siguen pendientes 200.5 y 201 (`numbering.rs`) | Sí |
| Baja | Nota: al arrastrar se ve «6.5 · Guardado» y no se guarda; y con las flechas se pierde el anillo del foco | No |
| Baja | Manga dice «0 títulos» cuando no ha podido leer la lista | Sin mirar |
| Baja | «Ajustes» se corta en la barra a 940 px en español y al 150 % | Sí |
| Baja | AnimeFenix: lista de servidores en gris claro sobre blanco | Sí |
| Baja | El visor se ve blanco entre 0,6 y 2 s antes del velo | Sí |
| Baja | Tira: con una última página muy alta marca antes del final | Sí |

## Sin probar
Suspender el equipo de verdad; tarjeta gráfica, escalado del escritorio y sonido reales; KDE; Google Drive y la sincronización entre dos equipos; el
actualizador; el primer arranque en Wayland; AnimeYT reproduciendo (pide comprobar que eres humano); la comprobación real de Cloudflare;
AnimoraTV (caída); pantalla táctil; webs reales de novelas; y #365, #368 y #369 en Windows.

## Propuesta: los secretos en Linux
Hoy `google_client_secret` y `gdrive_refresh_token` están en texto plano en `settings`, en un fichero con permisos 0644.

**Qué y con qué.** Como en Android: una clave aleatoria de 32 bytes en el llavero, y los secretos cifrados con ella en `settings` con prefijo
propio (`lss1:`). El AES-256-GCM ya está (`secure_store::aks`). Crate: `oo7` 0.7 (Rust puro, MIT; GNOME Keyring, KWallet y KeePassXC), sobre el
`zbus` 5 que ya entra con `notify-rust`; la alternativa es `secret-service` 6. Hay que comprobar que su modo `tokio`, que cambia el de `zbus`
para todos, no rompe las notificaciones. Sin su almacén en fichero: dejaría la clave al lado de lo que protege.

**Sin llavero o bloqueado.**
- *No hay*: como hoy, con la base en 0600 y una línea en Ajustes que lo diga.
- *Bloqueado*: no se pide la contraseña al arrancar, sino al usar Drive; la copia automática se salta ese turno.
- *La clave ya no está*: Drive dice «hay que volver a conectar» y no se borra lo guardado. Hoy `unprotect` responde vacío en todos los casos:
  tendría que distinguir «bloqueado».
- La lectura va en un hilo aparte, con límite de tiempo y sin tener cogido `state.db`.

**Pasar los que ya hay.** Con el llavero abierto: crear la clave, guardarla y volver a leerla; cifrar cada secreto, descifrarlo y comparar;
escribir los dos en una transacción, y solo si nadie los ha cambiado (como en `lib.rs` para Android). Si algo falla, queda el texto plano y se
intenta en el siguiente arranque. Al acabar, `VACUUM` y `wal_checkpoint(TRUNCATE)`, porque el texto viejo sigue en el fichero. Las copias ya
subidas a Drive lo conservan. Restaurar en otro equipo, o volver a una versión anterior, obliga a conectar de nuevo.
