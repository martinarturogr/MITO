# Changelog

Formato basado en [Keep a Changelog](https://keepachangelog.com/es-ES/1.1.0/);
el proyecto sigue [SemVer](https://semver.org/lang/es/).

## [Sin publicar]

### Añadido

- F0: workspace Cargo con los crates de la arquitectura, CI (fmt, clippy, tests, docs,
  cargo-deny), ADRs, plan, matriz de paridad y recursos del original.
- F1: núcleo compartido en `mito-core` (`Message`, `Error`, rutas confinadas, JSON atómico,
  `Operation`, `Layout`, lock de mutación), `config.properties` con comentarios conservados,
  log JSON por línea con saneado y rotación, registro local de errores y pánicos,
  persistencia con junctions y hardlinks, y `mito-i18n` con los 24 idiomas incrustados y
  detección del idioma de Windows.
- F2: `mito-transfer` con descargas HTTP/HTTPS (reintentos, reanudación con `Range`,
  reintento sin verificar TLS, detección de portales, cancelación de lecturas
  bloqueadas), verificación de 14 algoritmos de hash y extracción validada de ZIP, TAR
  (gzip/xz/bzip2) y 7z/RAR mediante 7-Zip.
- F3: `mito-catalog` con el modelo de manifiestos Scoop, huella idéntica a la del
  original, clasificación de compatibilidad, búsqueda con ranking, snapshots de buckets
  (refresco desde el ZIP de GitHub sin extraerlo, importación local, consulta diaria de
  manifiestos instalados) y filtros de buckets.
- F4: `mito-engine` con profiles, inventario `.mito.json`, construcción del entorno y
  shims, instalación con dependencias, staging, publicación con rollback, copias por
  profile, componentes (actualizar, eliminar, versiones) y lanzamiento de aplicaciones,
  binarios y shells; puntos de extensión para las fases posteriores (ADR 0009).
- F4: CLI `mito.exe` con los subcomandos del original (`installed`, `logs`, `doctor`,
  `bucket`, `search`, `profile`, `install`, `activate`, `deactivate`, `shell`, `run`) y
  `mito.cmd` en la raíz; los comandos de fases posteriores se reconocen y avisan de que aún
  no están disponibles.
- F5: bootstrap de 7-Zip, innounp y Windows Terminal desde `mito.exe` (bienvenida en
  consola, hashes fijados, reinstalación por versión), límite de longitud de la raíz,
  `settings.json` del Terminal privado con perfiles por profile, `YitoTerminal.exe` con el
  icono de MITO, identidad de la barra de tareas y los comandos `start`, `bootstrap` y
  `terminal`.
- F6: interfaz de texto (`mito-tui`, ratatui) integrada en `mito.exe`: `mito` y
  `mito ui [--profile]` abren la aplicación con barra lateral (profiles y acciones),
  Inicio (componentes con casilla, Abrir, Info, Actualizar, Eliminar y «Actualizar
  todos»), catálogo (búsqueda, filtros por bucket, tabla, detalle, Instalar y
  Manifiesto), panel de log con «Copiar log», diálogos modales, indicador de ocupado,
  progreso con cancelación y aviso de paso largo. La terminal se restaura siempre,
  también con un pánico.
- F7: hooks del catálogo con PowerShell (`pre_install`, `installer.script` e
  `installer.file`) en `mito-engine::hooks`, con el preámbulo y el entorno del original
  y los helpers `Expand-*` que vuelven al subcomando oculto `mito.exe hook-expand`
  (ADR 0012); `post_install` sigue omitiéndose. Recursos de bucket (`$bucketsdir`) con
  copia privada por instalación antes de `pre_install`.
  Extractores de instaladores como datos en `mito-transfer`: MSI (base leída con
  `msi.dll` en solo lectura, CAB incrustados con el 7-Zip privado; todos los CAB se
  validan antes de copiar nada), bundles WiX 3 Burn (sección `.wixburn`, manifiesto XML,
  tamaños y hashes) e Inno Setup (`innounp` privado, listado estricto y publicación solo
  si lo extraído coincide). `archives::extract` despacha MSI e Inno con las nuevas opciones
  `innounp` e `inno_root`; el motor restaura los nombres declarados de Inno (`,N`) y
  elige la raíz `{app}` o `{code_X}` desde `extract_dir`.
- F8 (host): `mito-desktop` con las aplicaciones del host (inventario, descubrimiento en
  los accesos del menú Inicio y del escritorio leídos con `IShellLinkW`, lanzamiento
  independiente, `--owned` en un Job y `--coupled`), los enlaces de datos y caché del host
  hacia `home/AppData` y la exposición inversa con apartado y restauración, los selectores
  nativos de archivo y carpeta con `localize_script`, y el comando `host-run`.
- F8 (accesos): `mito-desktop` con los accesos de escritorio de aplicaciones, del host y
  de la terminal de MITO (`.lnk` nativos con `IShellLinkW`, registros en `core/state`,
  colisión numerada y reescritura al publicar una versión) e iconos con insignia
  (algoritmo, colores y caché del original, con Aileron embebida). `mito` pasa a
  biblioteca con dos binarios, `mito.exe` y `mitow.exe` (sin consola, errores en
  `logs/mito.log`), `run --owned` con Job Object real, `run --coupled`, `app-shortcut` y
  `shortcut` (ADR 0013).
- F8 (TUI): la interfaz de texto activa lo de Windows: «Agregar aplicación del host» (con la
  lista de hallazgos y el selector nativo), filas del host (Abrir, Cache/Data ✓/✗, Acc.
  directo, Info y Eliminar), «Acc. directo» de cada aplicación y de «Gestionar profile»
  (letras y color del icono), «Extensiones ✓/✗» («Abrir con»), «Protocolos» (reclama
  esquemas y los vigila cada 5 s mientras el diálogo está abierto), «Host · ✓/✗» y el
  selector «Proceso» de «Abrir» (`attached` lanza acoplado). El escritorio, el `AppData`
  del host, el registro y los selectores se inyectan (`Integration`) para probar sin tocar
  el sistema.
- F9: red con paridad del original. `mito-transfer::network` (proxies con la semántica de
  `urllib`, sesión sin redirecciones y con cookies, sondas, formulario del portal, proxy
  del sistema con PAC/WPAD) y `mito-engine::network` (configuración, comprobación de
  Internet, login de portal, diagnóstico con propuesta de claves, `apply` e `intercept`);
  las descargas aplican los proxies de `config.properties` en cada intento. La interfaz
  muestra el botón INTERNET con sondeo silencioso y los diálogos de configuración de red y
  de credenciales; `run` y `host-run` piden las credenciales del portal con un diálogo
  nativo; el bootstrap detecta el proxy, ofrece guardarlo y permite entrar en el portal
  desde la consola. Las credenciales nunca se guardan ni se registran.
- F10: Pocketools con paridad del original. `mito-engine::pocketools` (orígenes en
  `config.properties`, snapshots locales y por Git sin checkout, hooks ni filtros,
  publicación con respaldo, autoría de paquetes y comandos, revisión, commit y push con
  `git.exe`, ejecución con el entorno del profile en un Job Object), la pestaña de MITO y
  los accesos directos de comandos (`mitow.exe pocketool-run`), el comando
  `pocketool-run` y, en la interfaz, el botón «Pocketools» con la lista de paquetes, el
  alta, el editor de comandos (editor multilínea con números de línea), la revisión de
  Git y el centro de comandos de cada paquete.
