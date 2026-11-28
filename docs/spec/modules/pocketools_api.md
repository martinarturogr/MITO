# API de Rust y decisiones de Pocketools (F10)

Complementa los contratos de comportamiento [pocketools.md](pocketools.md),
[pocketool_execution.md](pocketool_execution.md), [pocketool_git.md](pocketool_git.md),
[pocketool_authoring.md](pocketool_authoring.md) y [pocketools_ui.md](pocketools_ui.md).
Aquí se fija dónde vive cada pieza y qué se corrige del original; el resto del
comportamiento es el del original.

## Capas

| Pieza | Crate | Motivo |
|---|---|---|
| `pocketools.py` (orígenes, `info`, `paths`, snapshots local y Git, `update`, `git_executable`) | `mito-engine::pocketools` | Lee `config.properties` y publica en `pocketools/` |
| `pocketool_git.py` (`Git`, `initialize`, `clone`, `review`, `commit`, `file_stamp`) | `mito-engine::pocketools::git` | Ejecuta `git.exe` como el original |
| `pocketool_authoring.py` | `mito-engine::pocketools::authoring` | Escribe en la carpeta de trabajo y registra el origen |
| `pocketool_execution.py`: `prepare_commands`, lanzador `.cmd`, `target`, argumentos en base64, `execute` | `mito-engine::pocketools::execution` | `execute` usa la extensión `Jobs` (Job Object de F8) |
| `terminal_command` / `launch` (pestaña de MITO) | `mito-terminal` | El motor no conoce la terminal (ADR 0002) |
| `shortcut` / `shortcut_command` / `migrate_shortcuts` | `mito-desktop::shortcuts` | Accesos e iconos de F8 (ADR 0013: destino `mitow.exe`) |
| `pocketool-run` | `mito` | CLI |
| `PocketoolsDialog`, `PackageDialog`, `CommandEditor`, `GitDialog`, `PackageCommandsDialog`, `DiscardDialog` y el botón «Pocketools» | `mito-tui` | Interfaz |
| Editor multilínea (`TextArea` de Textual: números de línea, sin ajuste, Tab indenta) | `mito-tui::widgets::text_area` | Widget propio |

- `ConfigPocketools` implementa la extensión `Pocketools` (`paths`) leyendo
  `config.properties` y pasa a ser la predeterminada de `Extensions`.
- Git se ejecuta siempre como proceso (`git.exe`), con los mismos argumentos, `-c` y
  variables de entorno que el original, `stdin` nulo y `CREATE_NO_WINDOW`. El proxy sale de
  `mito_engine::network::proxy_environment`.
- Todas las operaciones de Git y de disco son síncronas y devuelven `Result`; la interfaz
  las llama desde hilos, como `@work(thread=True)`.

## Correcciones del original (se documentan en `docs/PARITY.md`)

- **pocketools F1/F6**: `paths()` ignora (y registra) las claves `pocketool.` inválidas en
  lugar de romper el entorno de todos los profiles.
- **pocketools F2**: `git_executable` salta los componentes con rutas `bins` no portables.
- **pocketools F3**: `git_snapshot` limpia el entorno de Git con el mismo criterio que
  `Git` (todas las `GIT_*` fuera, `GIT_ATTR_NOSYSTEM=1`).
- **pocketools F4**: un directorio ilegible en la copia local es un error con mensaje.
- **pocketools F5/F7**: los `rename` de la publicación reintentan unos segundos si el
  antivirus deniega el acceso, como `clone`, y la restauración del respaldo también.
- **pocketools D5**: `core/staging` se crea si falta.
- **execution D1**: el registro de accesos escribe `"launcher": "mitow"`. Un registro con
  `"pythonw"` es del original y lo migra F11 (ADR 0013); el original trata `"mitow"` como
  un registro que no necesita retarget de Windows Terminal, sin efecto.
- **execution F1/F2**: la migración de accesos aísla cada registro (cualquier error se
  registra y sigue con el siguiente) y un registro corrupto cuenta como vacío.
- **execution F3**: el lanzador `.cmd` generado se escribe de forma atómica.
- **execution F5**: la ruta registrada de un acceso se compara sin distinguir mayúsculas.
- **git F1**: con HEAD separado, el error dice que hay que estar en una rama, no `Git: `.
- **git F2**: `stdin` nulo en todas las llamadas.
- **git F4**: un fallo al limpiar la carpeta temporal del clon no sustituye al error real.
- **git F5**: un nombre de archivo que no es UTF-8 es un error con mensaje, no un fallo.
- **authoring F1**: leer un script que no existe dice «No existe {p1}», no el límite de 1 MiB.
- **authoring F3**: si no se puede borrar el archivo anterior al cambiar el tipo, se informa.
- **ui F1–F4**: los errores al abrir los diálogos se muestran en el diálogo; `busy` no
  puede quedarse atascado; los errores de validación esperados no se registran como
  incidencias en `logs/mito.log`.

Se mantiene el original en lo demás (clon con historial completo, plantilla con rutas
absolutas, mensaje genérico «Sin sincronizar o pocketool.json no válido», etc.). En la
interfaz: Intro envía el botón principal, como en el resto de diálogos de la TUI; Tab
indenta 4 espacios (valor de Textual).

## Criterios de aceptación

1. Los 36 tests del original (`test_pocketools.py`, `test_pocketool_authoring.py`,
   `test_pocketool_ui.py`) tienen su equivalente en Rust.
2. Ciclo completo contra un repositorio Git local (`file://` o carpeta bare temporal):
   crear paquete con Git, editar y guardar un comando, revisar, commit y push, clonar en
   otra instancia, sincronizar y ejecutar con `pocketool-run` desde un profile.
3. Ningún test toca el escritorio, el registro ni el `PATH` real; Git se usa contra
   repositorios temporales (los tests que lo necesitan se saltan con aviso si no hay `git`).
4. `cargo fmt`, `clippy -D warnings` y `cargo test --workspace` en verde.
