# Repaso de punta a punta de la v1.5.1 (2026-12-31)

Encargo: buscar fallos y mejoras en toda la app. Los fallos confirmados se arreglan con su prueba; las mejoras quedan aquí,
ordenadas, sin hacer.

## Qué se probó
- El release publicado: `latest.json`, todas las descargas y todas las firmas.
- Todas las pruebas del repositorio y las 31 de punta a punta en Linux (Docker).
- El ejecutable de release en Windows, con otro identificador y una copia de una biblioteca real: todas las pantallas, refresco de
  128 series (16,6 s), lector de manga, descarga de un episodio y su reproducción.
- **Saltar en pantalla completa en una web real dentro de la app** (TioAnime con YourUpload): funciona con uno y con dos clics y no
  sale de la pantalla completa. Era lo que la v1.5.1 dejó sin verificar.
- Lectura del código por zonas: pantallas, sincronización, copia, descargas, emparejamiento y base de datos.

## Qué se arregló
| PR | Fallos |
|---|---|
| #391 | La copia de Drive que un ordenador nuevo pisaba; progreso que se desmarcaba en los otros dispositivos; fechas inventadas al juntar episodios repetidos; dos ordenadores con la misma identidad tras restaurar |
| #392 | El refresco llevaba a Pendientes sin pedirlo; fallos que no se decían; doble clic en «Ver» |
| #393 | Episodios antiguos que se abrían en StreamSB, cerrado (13 de 60 en TioAnime) |
| #394 | Dependencias con avisos de seguridad |
| #395 | Emparejamiento: quitar un dispositivo no lo cortaba, y otros |
| #396 | Descargas: el borrado automático no esperaba a «Deshacer», y otros |

Comprobado después, con todos los arreglos juntos: 31 de 31 pruebas de punta a punta en Linux; en un ejecutable de release en Windows,
el episodio que se abría en StreamSB pasa solo a VidGuard, y el fichero de un episodio marcado sigue a los 3 s y se borra a los 19 s.

## Averiado fuera de la app
**SkyNovels** (novelas en español) ha cerrado la API que usaba la app: contesta HTTP 410, «APP_UPDATE_REQUIRED». La web nueva tiene otra
(`/v1/`) y su `robots.txt` prohíbe las rutas que dan la lista entera de capítulos. Se ha quitado
(tras la v1.5.2): sus condiciones prohíben extraer capítulos con programas y saltarse el cifrado del lector, y las páginas públicas solo
listan los 50 primeros. TuNovelaLigera sigue siendo la otra en español.

## Mejoras, por orden
1. **Progreso por delante de la web.** Con 12 vistos en otro sitio y 8 en la web, los otros cuatro se olvidan. Se intentó y se retiró:
   hace falta que la sincronización pueda bajar ese número, que `SeenMarks` lo guarde para deshacer, y aplicarlo antes de
   `after_new_episodes`. Va junto con dos vecinos: desmarcar no baja el progreso que espera en las filas gemelas, y la exportación
   usa el número de la web en las series numeradas de corrido, así que importar puede marcar de más.
2. **Restaurar una copia**: guardar varias copias previas, no una; comprobar la versión del esquema; borrar una restauración a medias
   vieja en vez de reintentarla; y cerrar el hueco entre el cambio de fichero y el borrado de `-wal`/`-shm`.
3. **Validar lo que llega por sincronización**: nota, estado y texto se guardan sin las comprobaciones de la pantalla.
4. **Un cambio hecho durante una sincronización** se da por enviado y no sale hasta el cambio siguiente.
5. **Descargas**: decir el motivo del fallo (disco lleno, sin permiso) en vez de uno general.
6. **Errores sin decir** en `BackupCard` (el primero), `StartPicks`, acciones de listas; y uno en crudo en `player/Screen.tsx`.
7. **Una sola ventana de visor**: cada episodio abre otra. Es decisión de producto.
8. El refresco no detecta una ficha abierta desde la búsqueda rápida.
9. Un marco hostil dentro de una web puede contestar la tarjeta del final.
10. **Emparejar**: caduca si el otro está sincronizando; que un dispositivo se vaya mientras se quita otro puede dejar al segundo en la
    lista; y si otra copia de la app ocupa la dirección vieja del que falta, se lee «quitado» en vez de «apagado».
11. «Deshacer» deja de contar con el puntero encima: pasados 15 s devuelve las marcas, pero ya no los ficheros.
12. `rusqlite` 0.41, por un aviso de SQLite que solo afecta a una base de datos hostil.

## Sin verificar
Una cuenta real de Drive, dos ordenadores distintos, Android, y los servidores Voe y VidGuard (la prueba automática no llegó a ver su
vídeo en 20 s; puede que pidan un clic de verdad).
