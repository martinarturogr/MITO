# pocketools_ui.py, pocketool_editor_ui.py y botón Pocketools de ui.py → mito-tui::{pocketools_ui, pocketool_editor_ui}

Origen:
- `core/app/mito/pocketools_ui.py` (113 líneas): `PocketoolsDialog`.
- `core/app/mito/pocketool_editor_ui.py` (453 líneas): `WorkDialog`, `PackageDialog`, `DiscardDialog`, `CommandEditor`, `GitDialog`, `PackageCommandsDialog`.
- `core/app/mito/ui.py`: botón `#pocketools` (línea 842), acción (1329-1377, despacho dentro de `on_button_pressed`, línea 1279), y uso de `ShortcutDialog` con `pocketool=True` (clase en 249; ramas en 270, 295-298, 326; llamada en `pocketool_editor_ui.py:442`).
- Test: `core/tests/test_pocketool_ui.py` (200 líneas, 7 tests).

Convención: `pu:NN` = `pocketools_ui.py:NN`; `pe:NN` = `pocketool_editor_ui.py:NN`; `ui:NN` = `ui.py:NN`; `t:NN` = `test_pocketool_ui.py:NN`. Las operaciones de backend remiten a sus contratos: `pocketools.md`, `pocketool_authoring.md`, `pocketool_git.md`, `pocketool_execution.md`.

## 1. Responsabilidad

Gestionar la pantalla de Pocketools: listar los paquetes configurados (`pocketool.<nombre>` en `config.properties`), sincronizar los que son repositorios Git, y crear, editar, revisar en Git y generar accesos directos para los comandos de cada paquete. Toda la escritura real está en el backend; este contrato describe solo la presentación, el orden de los pasos, los estados de los botones y los textos.

## 2. API pública

| Elemento | Línea | Entradas | Salida | Notas |
|---|---|---|---|---|
| `PocketoolsDialog(engine, profile=None)` | pu:26 | `engine`, `profile` (str o None) | `ModalScreen`; se cierra con `dismiss()` sin valor | Lee `sources(engine.root)` en el constructor (pu:30) |
| `PackageDialog(engine)` | pe:80 | `engine` | `dismiss(nombre)` si se crea; `dismiss(None)` si se cancela | Se cierra con el nombre devuelto por `create_package` (pe:119) |
| `DiscardDialog()` | pe:122 | — | `dismiss(True)` = descartar; `dismiss(False)` = cancelar | Confirmación de cambios sin guardar |
| `CommandEditor(engine, package, filename=None, content='', revision=None, profile=None)` | pe:153 | ver columna | `dismiss(bool)`: `True` si hubo al menos un guardado (pe:191, 194) | `filename` None = comando nuevo |
| `GitDialog(engine, package, preferred=())` | pe:245 | `preferred`: rutas marcadas por defecto | `dismiss(None)` (cierre normal por `WorkDialog.action_close`) | Se abre también sin `preferred` desde `PackageCommandsDialog` (pe:425) |
| `PackageCommandsDialog(engine, package, profile=None)` | pe:343 | `profile` = profile de referencia | `dismiss(None)` | Hub de un paquete: comandos, acceso directo, Git |
| `WorkDialog(engine)` | pe:30 | `engine` | clase base | Ver sección 3.1 |

Todas las clases de esta tabla son `ModalScreen` de `localized_ui` (pe:11, pu:4) salvo `WorkDialog`, que hereda de `ModalScreen` también (pe:17). Textual `Button`, `Input`, `Select`, `Static`, `TextArea`, `Checkbox`, `Vertical`, `VerticalScroll`, `Horizontal`, `DialogHeader` (`dialog_header.py`).

## 3. Diálogos

### 3.0 Convenciones comunes

- Cabecera: todos los diálogos con cabecera usan `DialogHeader(título, id_cierre)` (`dialog_header.py`: botón `×` con `tooltip='Cerrar'`). Ver `ui_dialogs.md`, sección `DialogHeader`.
- Escape: `BINDINGS = [('escape', 'close', 'Cerrar')]` en `PocketoolsDialog` (pu:13) y `WorkDialog` (pe:18). `DiscardDialog` usa `('escape', 'cancel', 'Cancelar')` (pe:123). `ModalScreen` traduce las descripciones (`localized_ui.py`).
- Panel: `.pocketool-panel` (pe:21) tiene ancho `90%`, máximo `120`, alto `auto`, máximo `95%`, relleno `1 2`, borde redondeado `#b5dc64`, fondo `#153429`. Pantalla modal: `align: center middle; background: #00000088`.
- Errores: `Static.pocketool-error` con `markup=False`. Con error: clase `error`, color `#ff9090` (pe:27) (`.pocketool-error.error`). En `PocketoolsDialog` el error de estado es `#ff7070` (pu:23).

### 3.1 `WorkDialog` (base de todos los diálogos de trabajo)

Clase base de `PackageDialog`, `CommandEditor`, `GitDialog` y `PackageCommandsDialog`. No tiene `compose`.

CSS (pe:19-28):

```css
WorkDialog { align: center middle; background: #00000088; }
.pocketool-panel { width: 90%; max-width: 120; height: auto; max-height: 95%; padding: 1 2; border: round #b5dc64; background: #153429; }
.pocketool-panel Horizontal { height: auto; }
.pocketool-panel Button { margin: 0 1 1 0; }
.pocketool-panel Input, .pocketool-panel Select { margin-bottom: 1; }
.pocketool-panel Static { height: auto; }
.pocketool-error { height: auto; max-height: 8; }
.pocketool-error.error { color: #ff9090; }
```

Estado:
- `busy` (pe:32): `False` al crear.
- `error(texto)` (pe:38-41): fija el texto del `.pocketool-error` y la clase `error` solo si `texto` es no vacío.
- `status(texto)` (pe:43-46): fija el texto y quita la clase `error`.

`perform(operation, callback)` (pe:48-56):
1. Si `busy`: sale sin hacer nada (sin mensaje).
2. `busy = True`; `status('Procesando…')` (pe:52, U+2026).
3. Guarda `self.controls` = todos los `Button, Input, Select, TextArea, Checkbox` con su `disabled` actual (pe:53) y los deshabilita todos (pe:54-55).
4. Lanza `background(operation, callback)` (worker de hilo, pe:58).

`background` (pe:58-67): `@work(thread=True, exclusive=True, exit_on_error=False)`. Ejecuta `operation()`. Si lanza `Exception`: `error = str(exc)` y `capture(self.engine.root, exc, operation='pocketools.authoring')` (pe:65-66). Después `app.call_from_thread(self.completed, result, error, callback)`.

`completed(result, error, callback)` (pe:69-77):
1. `busy = False`.
2. Si no está montado, sale.
3. Restaura `disabled` de cada control guardado en `self.controls` (pe:73-74).
4. `error(error or '')` (pe:75): en éxito borra el texto «Procesando…».
5. Si `error is None`: `callback(result)` (pe:77). En error el callback **no** se llama.

`action_close` (pe:34-36): si no `busy`, `dismiss(None)`. `CommandEditor` y `GitDialog` no sobrescriben el cierre salvo `CommandEditor` (ver 3.4).

### 3.2 `PocketoolsDialog(engine, profile)` (pu:12-113)

CSS (pu:14-24), literal:

```css
PocketoolsDialog { align: center middle; background: #00000088; }
#pocketools-dialog { width: 90%; max-width: 120; height: 80%; padding: 1 2; border: round #b5dc64; background: #153429; }
#pocketools-list { height: 1fr; margin-top: 1; }
.pocketool-row { height: auto; min-height: 5; padding: 1 0; border-top: solid #456451; align-vertical: middle; }
.pocketool-description { width: 1fr; height: auto; margin-right: 2; }
.pocketool-update { width: 12; min-width: 12; }
.pocketool-manage { width: 14; min-width: 14; margin-left: 1; }
#pocketools-status { height: auto; max-height: 6; margin-top: 1; }
#pocketools-status.error { color: #ff7070; }
```

Apertura: `ui:1374`, `PocketoolsDialog(self.engine, profile)`, sin callback. Constructor (pu:26-31): `engine`, `profile`, `configured = sources(engine.root)`, `busy = False`.

Widgets, en orden (`compose`, pu:41-54):

| # | Widget | id | Texto / contenido exacto | Notas |
|---|---|---|---|---|
| 1 | `Vertical` | `pocketools-dialog` | — | Contenedor |
| 2 | `DialogHeader` | `pocketools-close` | título `POCKETOOLS` | pu:43 |
| 3 | `Button` (primary) | `pocketools-create` | `Crear paquete` | pu:44. Nunca deshabilitado; ignorado si `busy` |
| 4 | `VerticalScroll` | `pocketools-list` | — | pu:45 |
| 4.x | por cada paquete `(index, name)` de `configured` (orden de `sources`): `Horizontal.pocketool-row` | — | — | pu:46-51 |
| 4.x.a | `Static` (markup off) | `pocketool-info-{index}`, clase `pocketool-description` | `description(name)` (ver 3.2.1) | pu:48 |
| 4.x.b | `Button` | `pocketool-update-{index}`, clase `pocketool-update`, `name=name`; texto `Actualizar` | Solo si `not is_live_source(root, name, source)` | pu:49-50 |
| 4.x.c | `Button` | `pocketool-manage-{index}`, clase `pocketool-manage`, `name=name`; texto `Comandos` | Siempre | pu:51 |
| 4.y | si `configured` está vacío: `Static` (markup activo) | — | `Añade pocketool.<nombre> en Configuración para configurar un repositorio Git o una carpeta local.` | pu:52-53 |
| 5 | `Static` (markup off) | `pocketools-status` | `Compartidas por todos los profiles. Los comandos locales están disponibles al guardar.` | pu:54. Valor inicial fijo |

Nota sobre el orden de `Actualizar`: el botón de actualizar aparece **antes** que `Comandos` dentro de la fila (pu:49-51).

Estado inicial: todos los botones habilitados; `#pocketools-status` sin clase `error`.

#### 3.2.1 `description(name)` (pu:33-39)

- `path = inside(engine.root/'pocketools', name)` (pu:34), fuera del `try`.
- `info(path)` (pu:36) dentro de `try`: `except (YitoError, OSError)` → `description = 'Sin sincronizar o pocketool.json no válido'` (pu:38).
- Devuelve `f'{name}\n{description}\n{configured[name]}'` (pu:39): nombre, descripción y origen (`pocketool.<nombre>`, la ruta o la URL) en tres líneas.

#### 3.2.2 Manejadores (`on_button_pressed`, pu:60-77)

1. `event.stop()`.
2. `pocketools-close` → `action_close()`.
3. `pocketools-create` y `not busy` → `push_screen(PackageDialog(engine), package_created)` (pu:64-66). `PackageDialog` se importa dentro del manejador.
4. Clase `pocketool-manage` y `not busy` → `push_screen(PackageCommandsDialog(engine, event.button.name, profile), reload_packages)` (pu:67-69).
5. Clase `pocketool-update` y `not busy`:
   1. `busy = True`; `app.busy = True` (pu:71-72).
   2. Deshabilita **todos** los `Button` del diálogo (pu:73-74).
   3. Quita la clase `error` de `#pocketools-status` (pu:75).
   4. Escribe `Sincronizando {name}…` (pu:76, U+2026).
   5. `synchronize(event.button.name)` (pu:77).

`action_close` (pu:56-58): si no `busy`, `dismiss()`.

#### 3.2.3 Callbacks

- `reload_packages(result=None)` (pu:79-81): `configured = sources(root)`; `await recompose()`. Se usa tras cerrar `PackageCommandsDialog`.
- `package_created(name)` (pu:83-87): `await reload_packages()`; si `name` no está vacío, `push_screen(PackageCommandsDialog(engine, name, profile), reload_packages)` (pu:86-87). Así, tras crear, se abre directamente el hub de comandos del paquete nuevo.

#### 3.2.4 Sincronización en segundo plano (`synchronize`, pu:89-100)

`@work(thread=True, exclusive=True, exit_on_error=False)`:
1. `app = self.app`; `error = None`.
2. `update(self.engine, name, log=lambda m: app.call_from_thread(app.write_log, m))` (pu:94). Backend: `pocketools.md`, `update(engine, name, log, *, expected_source=None)`. Cada línea de log (p. ej. `Sincronizando pocketool {p1}…`, `pocketools.py:169`) va al registro de la UI con `write_log`, sin nivel.
3. Si lanza `Exception as exc` (pu:95): `capture(engine.root, exc, operation='pocketools.update', component=name)` (pu:96-97); `error = str(exc)`; `app.call_from_thread(app.write_log, 'Error: {error}', 'error')` (pu:99).
4. `app.call_from_thread(self.finished, name, error)` (pu:100), siempre.

`finished(name, error)` (pu:102-113):
1. `busy = False`; `app.busy = False` (pu:103-104).
2. Si no está montado, sale (pu:105-106).
3. Habilita todos los `Button` (pu:107-108).
4. `status` = `#pocketools-status`; `set_class(bool(error), 'error')` (pu:110).
5. Texto (pu:111):
   - Error: `Error: {error}`.
   - Éxito: `{name} actualizada. Abre una nueva pestaña o aplicación para cargar su PATH.`
6. Refresca la descripción de la fila: `index = list(configured).index(name)`; `#pocketool-info-{index}` → `description(name)` (pu:112-113).

Nota: tras una sincronización correcta la fila no cambia de botones (no se recalcula `is_live_source`); ver Dudas.

### 3.3 `PackageDialog(engine)` (pe:80-119)

CSS: el de `WorkDialog` (3.1). Contenedor: `VerticalScroll.pocketool-panel` (sin id).

Widgets, en orden (`compose`, pe:81-94):

| # | Widget | id | Placeholder / texto exacto | Valor inicial | Deshabilitado |
|---|---|---|---|---|---|
| 1 | `DialogHeader` | `package-close` | título `Crear carpeta de Pocketools` | — | No |
| 2 | `Input` | `package-name` | placeholder `Nombre de la carpeta` | `''` | No |
| 3 | `Static` | — | `La carpeta se creará dentro de pocketools de MITO.` | — | — |
| 4 | `Static` (markup off) | `package-destination` | `str(engine.root / 'pocketools')` | ruta de `pocketools` | — |
| 5 | `Input` | `package-info` | placeholder `Descripción del paquete` | `''` | No |
| 6 | `Checkbox` | `package-git` | `Gestionar con Git` | `False` | No |
| 7 | `Input` | `package-url` | placeholder `URL Git HTTP/HTTPS` | `''` | **Sí** (inicial) |
| 8 | `Static` | — | `El repositorio remoto debe existir. MITO no crea repositorios en el servidor.` | — | — |
| 9 | `Static.pocketool-error` (markup off) | — | `''` | — | — |
| 10 | `Horizontal` | — | — | — | — |
| 10.a | `Button` (primary) | `package-save` | `Crear carpeta` | — | No |
| 10.b | `Button` | `package-cancel` | `Cancelar` | — | No |

Cambios:
- `package-git` (`on_checkbox_changed`, pe:96-98): `package-url.disabled = busy or not value`. Solo si `is_mounted`.
- `package-name` (`on_input_changed`, pe:100-106): intenta `identifier(value.strip())` (`storage.py:16-21`); si lanza `YitoError`, usa `''`. Actualiza `package-destination` a `engine.root / 'pocketools' / name`. Así, con nombre inválido la ruta termina en `.../pocketools/`.

Manejadores (`on_button_pressed`, pe:108-119):
1. `event.stop()`. Si `busy`, sale.
2. `package-close` o `package-cancel` → `action_close()` (`dismiss(None)`).
3. `package-save`:
   1. `name = package-name.value.strip()`.
   2. `description = package-info.value` (**sin** recortar, pe:116).
   3. `url = package-url.value.strip()`.
   4. `git = package-git.value`.
   5. `perform(lambda: author.create_package(engine, name, description, git, url), self.dismiss)` (pe:119).

Backend: `pocketool_authoring.md`, `create_package(engine, name, description, git=False, url='')` (pocketool_authoring.py:186-197). Devuelve el nombre registrado (`register` devuelve `name` en pocketool_authoring.py:183.), que llega a `dismiss(result)`.

Mensajes de error que muestra el diálogo (texto del backend, `str(exc)`):
- `Nombre no válido: {value!r}` (`storage.py:18`) si el nombre no cumple `[a-zA-Z0-9][a-zA-Z0-9_.-]{0,79}`.
- `Nombre reservado: {name}` (`storage.py:20`).
- `Pocketool repetida: {name}` (pocketool_authoring.py:190, `create_package`).
- `La carpeta ya contiene archivos. Usa Comandos si el paquete está registrado o elige otro nombre.` (pocketool_authoring.py:196).
- `Introduce una descripción para el paquete.` (pocketool_authoring.py:144 y 173, en `register`).
- `La carpeta ya existe. Elige usar una carpeta existente.` y `Selecciona una carpeta existente` (en `register`).
- `Configura una URL HTTP/HTTPS sin credenciales` (`network.py:49`) si la URL no es válida.

Resultado: éxito → `dismiss(name)` → `PocketoolsDialog.package_created(name)` (3.2.3). Cancelar o Esc → `dismiss(None)` → `package_created(None)`: solo recarga la lista (pu:83-84).

### 3.4 `CommandEditor(engine, package, filename, content, revision, profile)` (pe:145-235)

Editor de un comando (`.cmd` o `.ps1`). Hereda `WorkDialog`.

CSS (pe:146-151), literal:

```css
#pocketool-editor { height: 95%; }
#command-content { height: 1fr; min-height: 6; margin-bottom: 1; }
#command-name { width: 2fr; }
#command-kind { width: 1fr; }
```

Constructor (pe:153-162):
1. `package`, `original = filename`, `revision`.
2. `folder = author.source_folder(engine, package)` (pe:156). Lanza `YitoError` si el paquete no tiene carpeta local (texto: `Este paquete necesita una carpeta de trabajo local para editarlo.`, `pocketool_authoring.py:62`). La excepción sale al llamador (ver 3.5).
3. `names = engine.profiles()`; `profile = profile if profile in names else names[0] if names else None` (pe:157-158).
4. `templates = {kind: author.script_template(engine, kind, profile) for kind in ('cmd', 'ps1')}` (pe:159).
5. `content = content if filename else templates['cmd']` (pe:160).
6. `initial = (stem del filename o '', extensión en minúsculas sin punto o 'cmd', content)` (pe:161).
7. `saved = False`.

Widgets, en orden (`compose`, pe:164-178):

| # | Widget | id | Texto / placeholder | Valor inicial | Deshabilitado |
|---|---|---|---|---|---|
| 1 | `VerticalScroll.pocketool-panel` | `pocketool-editor` | — | — | — |
| 2 | `DialogHeader` | `command-close` | `Editar comando` | — | No |
| 3 | `Static` (markup off) | — | `{package} · {folder}` | — | — |
| 4 | `Horizontal` | — | — | — | — |
| 4.a | `Input` | `command-name` | placeholder `Nombre sin extensión` | stem o `''` | No |
| 4.b | `Select` | `command-kind` | opciones `CMD (.cmd)` → `cmd`, `PowerShell (.ps1)` → `ps1` | `initial[1]` | No. `allow_blank=False` |
| 5 | `TextArea` | `command-content` | — | `self.content` | No (ver 3.4.1) |
| 6 | `Static` (markup off) | — | `UTF-8 · CMD: %~dp0 · PowerShell: $PSScriptRoot` | — | — |
| 7 | `Static.pocketool-error` (markup off) | — | `''` | — | — |
| 8 | `Horizontal` | — | — | — | — |
| 8.a | `Button` | `command-folder` | `Abrir carpeta` | — | No |
| 8.b | `Button` (primary) | `command-save` | `Guardar` | — | No |
| 8.c | `Button` | `command-git` | `Guardar y revisar Git` | — | **Sí si** `not author.is_repository(folder)` (calculado una vez al componer, pe:177) |
| 8.d | `Button` | `command-close-bottom` | `Cerrar` | — | No |

#### 3.4.1 `TextArea` `command-content` (pe:171)

- Líneas numeradas: `show_line_numbers=True`.
- Sin ajuste de línea: `soft_wrap=False`. Las líneas largas se desplazan en horizontal; no se parten.
- Tabulación: `tab_behavior='indent'`. Tab indenta en lugar de mover el foco. Shift+Tab desindenta según los bindings de Textual. El original no fija el ancho de sangría: se usa el de Textual (no verificado en el código de MITO; ver Dudas).
- Altura: `1fr`, mínimo 6 líneas, margen inferior 1 (CSS de 3.4).
- Texto inicial: `self.content` (plantilla `cmd` para comando nuevo; contenido leído para existente).

Plantillas (`script_template`, `pocketool_authoring.py:15-28`):
- `cmd`: cabecera `@echo off\nchcp 65001 >nul\n\n`; prefijo de cada línea `::`.
- `ps1`: cabecera `# PowerShell\n\n`; prefijo `# `.
- Cuerpo: la línea traducida `Valores de referencia; las variables se calculan con el profile al ejecutar.`, luego `CLAVE=valor` por cada variable, y luego `Usa %MITO_WORKSPACE% en CMD o $env:MITO_WORKSPACE en PowerShell.` Todas con el prefijo. Termina con `\n\n`.
- Con `profile` None: `MITO_PROFILE=<profile>`, `MITO_ROOT`, `MITO_WORKSPACE=<root>/workspaces/<workspace>`, `HOME=<root>/home`.
- Con profile: `engine.context_variables(profile)` (contrato del motor). El test exige `MITO_PROFILE`, `MITO_WORKSPACE` y `HOME`, y que no aparezcan `env` del profile (t:155-167).

Sustitución de plantilla (pe:196-200, `on_select_changed`): solo si `is_mounted`, el select es `command-kind` **y** `not self.original` (comando nuevo):
- Si `editor.text` es **exactamente** una de las dos plantillas (`templates.values()`), se llama `editor.load_text(templates[event.value])`.
- Si el texto no coincide con ninguna plantilla (el usuario ya escribió), **no** se toca.
- Tras guardar por primera vez, `original` tiene valor y ya no se sustituye (pe:197).

Comando existente: cambiar `command-kind` no sustituye el contenido (pe:197). Ver Dudas (renombrado).

#### 3.4.2 Detección de cambios sin guardar

`values()` (pe:180-183) = `(command-name.value.strip(), command-kind.value, command-content.text)`.

`action_close` (pe:185-194):
- Si `busy`: sale sin hacer nada.
- Si `values() != initial`: `push_screen(DiscardDialog(), discarded)`. `discarded(yes)` → si `yes`: `dismiss(self.saved)` (pe:189-191).
- Si no hay cambios: `dismiss(self.saved)` (pe:194).

`initial` se actualiza solo tras guardar con éxito (pe:223, `self.initial = self.values()`). Por eso cambiar el nombre, el tipo o el texto cuenta como cambio aunque la plantilla sea la misma. Un error de guardado **no** actualiza `initial`, así que el diálogo de descartar sigue apareciendo (t:137-142).

Teclas: `escape` → `action_close` (heredado) (pe:18); `command-close` (cabecera) y `command-close-bottom` → `action_close` (pe:207-208).

#### 3.4.3 Botones (`on_button_pressed`, pe:202-218)

1. `event.stop()`. Si `busy`, sale.
2. `command-close` o `command-close-bottom` → `action_close()`.
3. `command-folder` → `perform(lambda: author.open_source(engine, package), lambda _: None)` (pe:209-210). Backend: `open_source` lanza `explorer.exe` sobre la carpeta (`pocketool_authoring.py:267-269`).
4. `command-save` o `command-git` (pe:211-218):
   1. `name, kind, content = values()`.
   2. `save()` dentro de `perform` (ver paso 5).
   3. `perform(save, lambda result: saved_result(result, action == 'command-git'))`.
5. `save()` (pe:213-217), en el hilo de trabajo:
   1. Si `author.source_folder(engine, package) != self.folder`: lanza `YitoError('La configuración cambió fuera del diálogo. Ciérralo y vuelve a abrirlo.')` (pe:215).
   2. Si no: `author.save_script(engine, package, name, kind, content, original, revision, expected_folder=folder)` (pe:216-217). Backend: `pocketool_authoring.md`, `save_script(engine, package, name, kind, text, original=None, expected=None, expected_folder=None)` (pocketool_authoring.py:229).

`saved_result(result, git)` (pe:220-235), en el hilo principal tras `completed` sin error:
1. `previous = original`; `original = result['filename']`; `revision = result['revision']`; `saved = True`.
2. `initial = values()` (no hay diálogo de descartar tras guardar).
3. Si `result['publish_error']`: `error('Guardado. La copia de MITO no se pudo actualizar: {p1}')` (pe:225). Si no: `status('Guardado y disponible en MITO.')` (pe:227).
4. Si `git`: `preferred = {original, 'pocketool.json'}`, más `previous` si existía; para cada `.ps1` añade su `.cmd` equivalente (pe:229-234). `push_screen(GitDialog(engine, package, preferred))` (pe:235). El editor **no** se cierra: queda debajo.

Mensajes de error que aparecen en `.pocketool-error` (texto de backend, `str(exc)`):
- `La configuración cambió fuera del diálogo. Ciérralo y vuelve a abrirlo.` (pe:215; `pocketool_authoring.py:244`).
- `El script cambió fuera del editor. Vuelve a abrirlo antes de guardar.` (`pocketool_authoring.py:248`). Es el texto que comprueba t:137.
- `Introduce el contenido del script, sin caracteres nulos.` (`save_script` si el texto está vacío o tiene `\0`, `pocketool_authoring.py:233`).
- `El editor admite scripts de hasta 1 MiB.` (`pocketool_authoring.py:239`).
- `Ya existe el comando {p1}.` (pocketool_authoring.py:252 y 255).
- `Usa un nombre sin extensión: letras, números, guion o guion bajo.` (`pocketool_authoring.py:33`, en `command_filename`) si el nombre no es válido.

### 3.5 `DiscardDialog()` (pe:122-142)

CSS (pe:124-128), literal:

```css
DiscardDialog { align: center middle; background: #00000088; }
#pocketool-discard { width: 62; height: auto; padding: 1 2; border: round #b5dc64; background: #153429; }
#pocketool-discard Horizontal { height: auto; }
```

Widgets, en orden (pe:130-135):
1. `Vertical#pocketool-discard`.
2. `Static`: `Hay cambios sin guardar. ¿Descartarlos?` (pe:132).
3. `Horizontal`: `Button#discard-cancel` `Cancelar`; `Button#discard-confirm` `Descartar`, `variant='warning'`.

Manejadores: `action_cancel` (escape) → `dismiss(False)` (pe:137-138). `on_button_pressed`: `event.stop()`; `dismiss(button.id == 'discard-confirm')` (pe:140-142).

### 3.6 `GitDialog(engine, package, preferred)` (pe:238-328)

CSS (pe:239-243), literal:

```css
#pocketool-git { height: 90%; }
#git-files { height: 1fr; min-height: 5; }
#git-files Checkbox { width: 100%; }
```

Constructor (pe:245-249): `package`, `preferred = set(preferred)`, `folder = author.source_folder(engine, package)` (puede lanzar, pe:248), `reviewed = None`.

Widgets, en orden (`compose`, pe:251-266):

| # | Widget | id | Texto / placeholder | Valor inicial | Deshabilitado |
|---|---|---|---|---|---|
| 1 | `VerticalScroll.pocketool-panel` | `pocketool-git` | — | — | — |
| 2 | `DialogHeader` | `git-close` | `Revisar Git` | — | No |
| 3 | `Static` (markup off) | — | `str(folder)` | — | — |
| 4 | `Static` (markup off) | `git-branch` | vacío; luego `Rama: {p1}` | `''` | — |
| 5 | `Static` | — | `Selecciona los archivos del commit. Los demás cambios se conservan.` | — | — |
| 6 | `VerticalScroll` | `git-files` | filas dinámicas (ver tabla de cambios) | vacío | — |
| 7 | `Input` | `git-message` | placeholder `Mensaje del commit` | `Pocketools: {package}` | No |
| 8 | `Input` | `git-url` | placeholder `URL Git HTTP/HTTPS` | `''` (luego `reviewed['url']`) | Según URL (ver abajo) |
| 9 | `Static` | — | `La subida incluye todos los commits pendientes de esta rama.` | — | — |
| 10 | `Static.pocketool-error` (markup off) | — | `''` | — | — |
| 11 | `Horizontal` | — | — | — | — |
| 11.a | `Button` | `git-refresh` | `Revisar cambios` | — | No |
| 11.b | `Button` | `git-commit` | `Crear commit` | — | **Sí** hasta que `mount_changes` lo habilite |
| 11.c | `Button` | `git-push` | `Commit y subir` | — | **Sí** hasta que `mount_changes` lo habilite |
| 11.d | `Button` | `git-upload` | `Subir commits` | — | **Sí** hasta que `mount_changes` lo habilite |

`git-url` (show_review, pe:281-282): `value = reviewed['url']` y `disabled = bool(reviewed['url'])`. Si `origin` ya existe, el campo es de solo lectura (no se puede cambiar desde MITO). Si no existe, el campo es editable y se usa para añadir `origin` en el commit (`pocketool_git.commit`, `pocketool_git.py:167-206`).

#### 3.6.1 Tabla de cambios (`mount_changes`, pe:285-296)

Por cada `item` de `reviewed['changes']` (en el orden que devuelve `review`):
- `Checkbox(Text(f'{item["status"]}  {item["path"]}'), value=item['path'] in preferred, id=f'git-file-{index}')`.
- El texto usa **dos espacios** entre estado y ruta (pe:289). El estado es el código de `git status --porcelain=v1` (dos caracteres, por ejemplo `??` o ` M`).
- Marcado al inicio: solo las rutas de `preferred` (pe:290).
- Si no hay cambios: `Static` `Sin cambios. Puedes reintentar la subida de commits pendientes.` (pe:291-292).

Al terminar (pe:293-296): `reviewed`, `busy = reviewed, False`. Después:
- `git-commit` y `git-push`: deshabilitados si no hay cambios (`not bool(changes)`).
- `git-upload`: deshabilitado si `not bool(reviewed['head'])` (no hay ningún commit en HEAD).

Estado `git-refresh`: siempre habilitado salvo `busy`.

#### 3.6.2 Flujo de revisión

- `on_mount` (pe:268-269) → `refresh_review()`.
- `refresh_review()` (pe:271-276): `reviewed = None`; deshabilita `git-commit`, `git-push`, `git-upload`; `perform(lambda: review(engine, folder), show_review)`. Backend: `pocketool_git.review(engine, folder)` (pocketool_git.py:143-164).
- `show_review(reviewed)` (pe:278-283): `busy = True`; `git-branch` = `Rama: {p1}` con `reviewed['branch']`; `git-url` como arriba; `run_worker(mount_changes(reviewed), group='git-view')`.
- `mount_changes` (pe:285-296): ver 3.6.1. Pone `busy = False` al final.

Errores de revisión que llegan a `.pocketool-error` (no llama a `show_review`, así que la rama y la tabla quedan como estaban):
- `Termina la operación pendiente de Git antes de guardar un commit.` (pocketool_git.py:151).
- `Resuelve los conflictos de Git antes de crear el commit.` (pocketool_git.py:159).
- Errores de `repository()` (pocketool_git.py:52) si la carpeta no es repositorio.

#### 3.6.3 Botones (`on_button_pressed`, pe:298-318)

1. `event.stop()`. Si `busy`, sale.
2. `git-close` → `action_close()`.
3. `git-refresh` → `refresh_review()`.
4. `git-commit`, `git-push` o `git-upload`, y `reviewed is not None`:
   1. `selected = [item['path'] for i, item in enumerate(reviewed['changes']) if query_one(f'#git-file-{i}', Checkbox).value]` (pe:307-309).
   2. `message = git-message.value` (sin recortar, pe:310).
   3. `url = git-url.value.strip()` (pe:311).
   4. `push = (id != 'git-commit')` (pe:312).
   5. Si `git-upload`: `selected = []` (pe:313-314). Para `git-upload` no se exige selección.
   6. Si no (commit o push) y `selected` vacío: `error('Selecciona los archivos que quieres incluir en el commit.')` y sale (pe:315-317).
   7. `perform(lambda: commit(engine, folder, reviewed, selected, message, url, push), git_done)` (pe:318). Backend: `pocketool_git.commit(engine, folder, reviewed, selected, message, url='', push=False)` (pocketool_git.py:167).

Si `reviewed is None` (p. ej. tras `git_done` o durante la revisión), la pulsación de commit/push/upload no hace nada.

Qué hace `commit` (`pocketool_git.py:167-206`, resumen para la UI): exige mensaje no vacío (`Introduce el mensaje del commit.`); si `push`, valida la URL con `validate_url`; vuelve a revisar y compara con `reviewed` (si cambió, `El repositorio cambió desde la revisión. Vuelve a abrir Git.`); exige que `selected` esté en la revisión y que haya selección si no hay push (`Selecciona los archivos que quieres incluir en el commit.`); añade `origin` si no existía; hace `git add -- <rutas>` y `git commit --only -m <mensaje> -- <rutas>`; si `push`, hace `git push -- <url> HEAD:refs/heads/<rama>`. Un fallo de push se devuelve como `push_error` sin deshacer el commit.

#### 3.6.4 `git_done(result)` (pe:320-328)

1. `reviewed = None` (pe:321): obliga a volver a pulsar «Revisar cambios».
2. Deshabilita `git-commit`, `git-push`, `git-upload` (pe:322-324).
3. Si `result['push_error']`: `error('Los archivos y commits locales se conservan. Falló la subida: {p1}')` (pe:326).
4. Si no: `status('Cambios subidos.')` si `pushed`, o `status('Commit creado.')` si no (pe:328).

Un error lanzado por `commit` (no `push_error`) llega como `error` a `completed`, no a `git_done`: `reviewed` no se borra, los botones vuelven a su estado previo y el usuario puede corregir y reintentar.

### 3.7 `PackageCommandsDialog(engine, package, profile)` (pe:331-453)

Hub de un paquete. CSS (pe:332-341), literal:

```css
#commands-location { height: auto; align-vertical: middle; margin-bottom: 1; }
#commands-path { width: 1fr; margin-right: 2; }
#commands-folder { margin: 0; }
#commands-entry { margin-bottom: 1; }
#commands-profile-label { margin-top: 1; margin-bottom: 1; }
#commands-profile { margin-bottom: 2; }
#commands-new { background: #24679a; color: #ffffff; }
#commands-new:hover { background: #317ca4; }
```

Constructor (pe:343-350): `package`, `profile`, `folder = None`; `folder = author.source_folder(engine, package)` dentro de `try` que captura `YitoError, OSError, ValueError` (pe:347-350). Si falla, `folder` queda `None` (paquete de solo lectura o URL).

Widgets, en orden (`compose`, pe:352-374):

| # | Widget | id | Texto / placeholder | Valor inicial | Deshabilitado |
|---|---|---|---|---|---|
| 1 | `VerticalScroll.pocketool-panel` | — | — | — | — |
| 2 | `DialogHeader` | `commands-close` | **nombre del paquete** (no se traduce) | — | No |
| 3 | `Horizontal` | `commands-location` | — | — | — |
| 3.a | `Static` (markup off) | `commands-path` | `str(folder)`; si `folder` es None, `sources(root)[package]` (URL o ruta configurada) | — | — |
| 3.b | `Button` | `commands-folder` | `Abrir carpeta` | — | Sí si `folder is None` |
| 4 | `Select` | `commands-entry` | opciones `(nombre, nombre)` de `commands(folder or installed)`; `prompt` `Selecciona un comando` | sin valor | No (ver `update_selection`) |
| 5 | `Static` | `commands-profile-label` | `Profile de referencia y acceso directo` | — | — |
| 6 | `Select` | `commands-profile` | opciones `(profile, profile)` de `engine.profiles()`; `prompt` `Selecciona un profile` | `profile` si existe; si no `Select.NULL` | No |
| 7 | `Horizontal` | — | — | — | — |
| 7.a | `Button` (primary, fondo `#24679a`) | `commands-new` | `Nuevo comando` | — | Sí si `folder is None` |
| 7.b | `Button` | `commands-edit` | `Editar` | — | Sí (inicial; ver `update_selection`) |
| 7.c | `Button` | `commands-shortcut` | `Acceso directo` | — | Sí (inicial; ver `update_selection`) |
| 8 | `Horizontal` | — | — | — | — |
| 8.a | `Button` | `commands-git` | `Revisar Git` | — | Sí si `folder is None` o `not is_repository(folder)` |
| 9 | Solo si `folder is None`: `Static` | — | `Editar copia local conserva los archivos y descarga el historial Git. Después, gestiona las actualizaciones desde Git.` | — | — |
| 10 | Solo si `folder is None`: `Button` | `commands-source` | `Editar copia local` | — | No |
| 11 | `Static.pocketool-error` (markup off) | — | `''` | — | — |

`commands(folder or installed)` (pe:358-359): si `folder` es None, lista los comandos de la copia instalada `inside(root/'pocketools', package)` (pe:358). Si esa ruta lanza excepción, **no** se captura (ver Posibles fallos).

#### 3.7.1 Estado de botones (`update_selection`, pe:376-383)

Se llama en `on_mount` (pe:385-386), tras cambiar `commands-entry` o `commands-profile` (pe:388-390), y tras cada `completed` (pe:392-394). Si no está montado, sale (pe:377-378).

- `selected = isinstance(entry, str) and bool(entry)`.
- `profile_value = commands-profile.value`.
- `commands-edit.disabled = busy or not selected or folder is None` (pe:382).
- `commands-shortcut.disabled = busy or not selected or not isinstance(profile, str) or not profile` (pe:383).

`commands-new` y `commands-git` se fijan en `compose` y **no** se recalculan en `update_selection`. Tras `refresh_commands` se recomponen.

#### 3.7.2 Acciones (`on_button_pressed`, pe:407-445)

Todo dentro de `try` que captura `(YitoError, OSError, ValueError)` → `error(str(exc))` (pe:444-445). `event.stop()` y `if busy: return` (pe:408-410).

| Botón | Acción exacta |
|---|---|
| `commands-close` | `action_close()` → `dismiss(None)` |
| `commands-source` | `perform(lambda: author.edit_local_copy(engine, package), lambda _: run_worker(refresh_commands(), group='commands-view'))` (pe:415-417). Backend: `pocketool_authoring.edit_local_copy` (pocketool_authoring.py:200-226) clona el historial Git en `core/staging` y lo une a la copia local |
| `commands-new` | `push_screen(CommandEditor(engine, package, profile=selected or None), refresh_commands)` (pe:418-421). `selected` es el valor de `commands-profile` si es str |
| `commands-folder` | `perform(lambda: author.open_source(engine, package), lambda _: None)` (pe:422-423) |
| `commands-git` | `push_screen(GitDialog(engine, package))` (pe:424-425), sin callback |
| `commands-edit` | Ver 3.7.3 |
| `commands-shortcut` | Ver 3.7.4 |

`refresh_commands(result=None)` (pe:396-405): si existe `#commands-profile`, lee su valor a `self.profile` (`None` si no es str o es vacío). Recalcula `folder` con `source_folder` (captura `YitoError, OSError, ValueError` → `None`). `await recompose()`. Después `update_selection()`.

Nota: `recompose` vuelve a crear `commands-entry` sin valor. El usuario debe volver a elegir el comando.

#### 3.7.3 `commands-edit` (pe:426-434)

1. `filename = commands-entry.value`. Si no es str o está vacío: `raise YitoError('Selecciona un comando')` → `error` (pe:427-429).
2. `selected = commands-profile.value` (puede ser `Select.NULL`; se pasa `None`).
3. `perform(lambda: author.read_script(engine, package, filename), lambda result: push_screen(CommandEditor(engine, package, filename, *result, profile=...), refresh_commands))` (pe:431-434).

`read_script` (pocketool_authoring.py:97-107) devuelve `(texto, sha256)`; se desempaqueta en `content` y `revision`. Errores (`str(exc)`): `El editor admite scripts de hasta 1 MiB.` (pocketool_authoring.py:100) y `El editor requiere UTF-8. Convierte el archivo o edítalo desde su carpeta.` (pocketool_authoring.py:106).

#### 3.7.4 `commands-shortcut` (pe:435-443)

1. `filename` como en 3.7.3 (`Selecciona un comando`).
2. `profile = commands-profile.value`. Si no es str o está vacío: `raise YitoError('Selecciona un profile')` (pe:436-438).
3. `target(engine, package, filename)` (pe:439-440, `pocketool_execution.target`, pocketool_execution.py:47-59). Valida antes de abrir el diálogo. Errores: `Pocketool no configurada: {p1}`, `La pocketool contiene enlaces no admitidos`, `No existe {p1}`, o errores de `info()` (`Falta un pocketool.json válido en la raíz del paquete`, `pocketool.json no contiene JSON válido`, `pocketool.json requiere un campo info de texto no vacío`).
4. `push_screen(ShortcutDialog(application=True, engine=engine, pocketool=True), lambda result: create_shortcut(profile, filename, result))` (pe:441-443). `ShortcutDialog` se importa de `ui` dentro del manejador (pe:441).

#### 3.7.5 `create_shortcut(profile, filename, result)` (pe:447-453)

1. `result is None` (cancelado): sale.
2. `badge, color, _, arguments = result` (pe:451). El tercer valor (`coupled`) siempre es `False` con `pocketool=True` (ui:326).
3. `perform(lambda: shortcut(engine, profile, package, filename, badge, color, arguments), lambda path: status('Acceso creado: {p1}'))` (pe:452-453). Backend: `pocketool_execution.shortcut(engine, profile, package, filename, badge=None, color=None, arguments=())` (pocketool_execution.py:159).

Texto de éxito: `Acceso creado: {path}`. Errores: los de `shortcut` (p. ej. `Elige un color de la paleta del icono`, icons.py:41-42), mostrados por `completed` en `.pocketool-error`.

### 3.8 `ShortcutDialog` con `pocketool=True` (ui.py:249-…)

Usado solo desde `commands-shortcut` (pe:441-443). Diferencias con el uso de accesos directos normales:
- `application=True`, `pocketool=True` (ui:270): **no** aparece el `Select#shortcut-coupled` `Proceso` (ui:270-272).
- `confirm()` devuelve siempre `coupled = False` (ui:326).
- Sin `entries`: no aparece `shortcut-entry` (ui:264, rama `if self.entries` de `compose`).

Widgets (orden):
1. `Label.title`: `Generar acceso directo`.
2. `Label`: `Argumentos`; `Input#shortcut-arguments` (sin valor inicial, sin placeholder).
3. `Label`: `Letras del icono (máximo 4)`; `Input#shortcut-badge` con valor `badge_text(engine)` (ui:275), `max_length=4`.
4. `Label`: `Color del fondo`.
5. `Grid#shortcut-colors` (4 columnas, 2 filas): `Button#shortcut-color-{name}` con etiqueta `name.capitalize()` para `negro, rojo, azul, naranja, rosa, verde, marron, morado` (`icons.py:19-24`). Fondo del color del `BADGE_COLORS` con texto blanco (ui:on_mount).
6. `Static#badge-error` (color `#ff9090`).
7. `Horizontal`: `Button#shortcut-cancel` `Cancelar`; `Button#shortcut-confirm` `Generar` (primary).

Estado: el color seleccionado inicial es `badge_color(engine)` (ui:292 y 303). Su botón muestra `✓ ` delante del nombre y borde `heavy white`. Al foco inicial: `#shortcut-badge`.

Manejadores:
- Clic en `shortcut-color-{name}`: `selected_color = name`; repinta.
- `shortcut-confirm`: `confirm()`.
- Cualquier otro botón (`shortcut-cancel`): `action_cancel()` → `dismiss(None)` (ui:341-351).
- Enter en `shortcut-badge` (ui:334-337): con `application=True`, pasa el foco a `shortcut-arguments`. Enter en cualquier otro campo: `confirm()`.
- `confirm()` (ui:315-330): valida `badge_text(None, value)` y `badge_color(None, selected)`; si `YitoError`, escribe `str(exc)` en `#badge-error` y no cierra. Si es válido: `dismiss((badge, color, False, split(arguments)))`.

Escape → `action_cancel` (`BINDINGS`, ui:250).

### 3.9 Test de `ShortcutDialog` (ver sección 7): solo se comprueba que `#shortcut-coupled` no existe.

## 4. Integración en `ui.py`

- Botón (ui:842): `Button(tr('Pocketools'), id='pocketools')`. Va entre `Configuración` (ui:841, `id='configuration'`) y `MCP - disabled` (ui:843). Siempre visible. Etiqueta traducida `Pocketools`.
- Despacho (ui:1279 `on_button_pressed`): `action = event.button.id` (ui:1280). Luego `profile = self.current_profile()` (ui:1329).
- Acción `pocketools` (ui:1370-1377):
  1. `from .pocketools_ui import PocketoolsDialog` y `from .storage import YitoError` (ui:1371-1372).
  2. `push_screen(PocketoolsDialog(self.engine, profile))` dentro de `try` (ui:1373-1374). Sin callback.
  3. `except (YitoError, OSError, ValueError) as exc`: `capture(engine.root, exc, operation='pocketools.open')` y `notify(str(exc), severity='error')` (ui:1376-1377). Sin `timeout` explícito.
  4. `return` (ui:1378).
- Esto solo captura errores del constructor (`sources`). Los errores de `compose` ocurren al montar y no pasan por este `try` (ver Posibles fallos F1).

## 5. Formatos de disco

Estos diálogos no escriben archivos directamente. Escriben a través del backend:
- `config.properties`: claves `pocketool.<nombre>` (lectura en `sources`, `pocketools.py:38-50`; escritura en `register`, `pocketool_authoring.py:122`). Ver `configuration_ui.md` y `pocketools.md`.
- `pocketools/<nombre>/`: carpeta de la copia local; `pocketool.json` obligatorio (`pocketools.py:52-63`).
- Comandos: `<carpeta>/<nombre>.cmd` o `.ps1`, UTF-8; `.ps1` con BOM UTF-8 (`pocketool_authoring.py:229-265`).
- Accesos directos: `desktop_path()` (ver `shortcuts.py`, fuera de este contrato).

## 6. Invariantes

1. Mientras `busy` es verdadero, todos los botones y campos de un `WorkDialog` están deshabilitados (pe:53-55) y el cierre está bloqueado (pe:35, pu:57).
2. Al terminar `perform`, los controles recuperan el estado que tenían antes (pe:73-74), y el callback solo se ejecuta sin error (pe:76-77).
3. `CommandEditor` no escribe nada si el usuario cancela o descarta (pe:189-194); solo `command-save`/`command-git` llaman a `save_script`.
4. Un comando guardado con error no actualiza `initial`: el diálogo de descartar sigue apareciendo (pe:223 solo en éxito; t:137-142).
5. `PocketoolsDialog` no muestra `Actualizar` para los paquetes locales vivos (`is_live_source`, pu:49; t:117-122).
6. Sincronizar (`update`) nunca se llama con `busy` activo: los botones se deshabilitan antes del worker (pu:73-74).
7. `GitDialog` no envía commit sin archivos seleccionados salvo en `git-upload` (pe:315-317; `commit` lo valida también, pocketool_git.py:180).
8. Tras `git_done` con éxito, `reviewed` es `None` y los botones de commit quedan deshabilitados hasta volver a revisar (pe:321-324).
9. El comando nuevo lleva la plantilla del `cmd` o `ps1` del profile de referencia; el editor sustituye la plantilla solo si el texto no ha sido editado (pe:196-200).
10. `PackageCommandsDialog.commands-shortcut` solo abre `ShortcutDialog` si el comando existe (`target`) y hay profile (pe:436-440).

## 7. Casos límite y errores

- Crear paquete con el mismo nombre que uno existente: `Pocketool repetida: {name}` (backend, `create_package`).
- Crear paquete con carpeta llena: `La carpeta ya contiene archivos. Usa Comandos si el paquete está registrado o elige otro nombre.`
- `PackageDialog` con `git` marcado y URL vacía: el backend exige la URL (`Configura una URL HTTP/HTTPS sin credenciales`). El diálogo no valida antes de enviar.
- Paquete con URL (no local) en `PackageCommandsDialog`: `folder` es `None`; `commands-new`, `commands-edit`, `commands-folder` y `commands-git` quedan deshabilitados; aparecen `Editar copia local` y su explicación. Mensaje del backend al intentar editar: `Este paquete necesita una carpeta de trabajo local para editarlo.` (pocketool_authoring.py:62, sin `folder`, `CommandEditor` no se puede abrir).
- `CommandEditor` con `filename` cuyo archivo ha cambiado fuera: `El script cambió fuera del editor. Vuelve a abrirlo antes de guardar.` (t:137).
- Guardar comando con publicación fallida (`publish_error`): `Guardado. La copia de MITO no se pudo actualizar: {p1}`; el archivo sí queda guardado y `saved` es verdadero.
- `GitDialog` sin archivos marcados: `Selecciona los archivos que quieres incluir en el commit.` (pe:316).
- Push fallido: `Los archivos y commits locales se conservan. Falló la subida: {p1}` (pe:326).
- `commit` con repositorio modificado desde la revisión: `El repositorio cambió desde la revisión. Vuelve a abrir Git.` (pocketool_git.py:177).
- `PackageCommandsDialog` sin selección de profile: `commands-shortcut` deshabilitado (pe:383) y, si se fuerza, `Selecciona un profile` (pe:438).
- `ShortcutDialog` con badge vacío o inválido: `#badge-error` muestra el mensaje de `badge_text`; no cierra (ui:315-330).

## 8. Mensajes de estado y error (textos exactos)

| Origen | Cuándo | Texto exacto | Severidad / lugar |
|---|---|---|---|
| pe:52 | `perform` | `Procesando…` | `status` en `.pocketool-error` (U+2026) |
| pu:76 | Inicio de sync | `Sincronizando {p1}…` | `#pocketools-status` |
| pu:99 | Error de sync | `Error: {p1}` (log) | `write_log(…, 'error')` |
| pu:111 | Fin sync con error | `Error: {p1}` | `#pocketools-status` clase `error` |
| pu:111 | Fin sync correcto | `{p0} actualizada. Abre una nueva pestaña o aplicación para cargar su PATH.` | `#pocketools-status` |
| pu:38 | `info` falla | `Sin sincronizar o pocketool.json no válido` | texto de la fila |
| pu:53 | Sin paquetes | `Añade pocketool.<nombre> en Configuración para configurar un repositorio Git o una carpeta local.` | `Static` |
| pu:54 | Estado fijo | `Compartidas por todos los profiles. Los comandos locales están disponibles al guardar.` | `#pocketools-status` |
| pe:132 | Descartar | `Hay cambios sin guardar. ¿Descartarlos?` | `DiscardDialog` |
| pe:85 | Paquete | `La carpeta se creará dentro de pocketools de MITO.` | `Static` |
| pe:90 | Paquete | `El repositorio remoto debe existir. MITO no crea repositorios en el servidor.` | `Static` |
| pe:172 | Comando | `UTF-8 · CMD: %~dp0 · PowerShell: $PSScriptRoot` | `Static` |
| pe:227 | Guardado | `Guardado y disponible en MITO.` | `.pocketool-error` (sin clase) |
| pe:225 | Guardado, copia fallida | `Guardado. La copia de MITO no se pudo actualizar: {p1}` | `.pocketool-error` (`error` en la clase) |
| pe:215 | Configuración cambiada | `La configuración cambió fuera del diálogo. Ciérralo y vuelve a abrirlo.` | `.pocketool-error` |
| pe:256 | Git | `Selecciona los archivos del commit. Los demás cambios se conservan.` | `Static` |
| pe:260 | Git | `La subida incluye todos los commits pendientes de esta rama.` | `Static` |
| pe:280 | Git | `Rama: {p1}` | `#git-branch` |
| pe:292 | Git sin cambios | `Sin cambios. Puedes reintentar la subida de commits pendientes.` | fila de la lista |
| pe:316 | Git sin selección | `Selecciona los archivos que quieres incluir en el commit.` | `.pocketool-error` |
| pe:326 | Push fallido | `Los archivos y commits locales se conservan. Falló la subida: {p1}` | `.pocketool-error` |
| pe:328 | Commit | `Cambios subidos.` / `Commit creado.` | `status` |
| pe:253 | Git | `Revisar Git` | `DialogHeader` |
| pe:292 | Git | `Sin cambios. Puedes reintentar la subida de commits pendientes.` | fila |
| pe:358-374 | Hub | `Selecciona un comando`, `Selecciona un profile`, `Profile de referencia y acceso directo`, `Editar copia local conserva los archivos y descarga el historial Git. Después, gestiona las actualizaciones desde Git.` | varios |
| pe:452-453 | Acceso directo | `Acceso creado: {p1}` | `status` |
| pe:427-438 | Hub | `Selecciona un comando` / `Selecciona un profile` | `error` (vía `except`, pe:444-445) |
| ui:1376 | Pocketools no se abre | `str(exc)` | `notify(severity='error')` |

Los textos con `{p1}` o `{p0}` se sustituyen con `tr(texto, p1=...)`.

## 9. Test `test_pocketool_ui.py` (7 tests)

Clase `PocketoolUiTests(AsyncTestCase)` (t:31). `setUp` (t:32-39): engine en directorio temporal, `initialize()`, perfil `one` con `workspace=one`, `apps=[]`, `env={}`; `source = root/'pocketools/tools'`. `PocketoolApp` (t:18-28): `Translator('español')`, `busy=False`, `write_log` vacío; arranca con `PocketoolsDialog(engine,'one')` salvo que se pase `screen`.

| # | Test | Línea | Pasos | Aserciones exactas |
|---|---|---|---|---|
| 1 | `test_create_edit_and_shortcut_flow` | t:46 | Con `patch('mito.error_tracking.capture')`, tamaño `(140, 48)`. (1) `click #pocketools-create`. (2) `#package-name` = `tools`. (3) Comprueba que no existen controles de carpeta. (4) Pulsa `#package-info` = `My commands`; `click #package-save`; `settle`. (5) `click #commands-new`. (6) `#command-name` = `hello`; `#command-content` = `@echo off\necho hello\n`; `click #command-save`; `settle`. (7) `click #command-close-bottom`. (8) `#commands-entry` = `hello.cmd`; `click #commands-shortcut`. (9) `#shortcut-badge` = `TEST`; `#shortcut-arguments` = `"hello world" -v`; `click #shortcut-color-verde`; `patch mito.pocketool_execution.shortcut` que devuelve `one - tools-hello.lnk`; `click #shortcut-confirm`; `settle`. | `app.screen` es `PackageCommandsDialog` (t:58); `#commands-edit` y `#commands-shortcut` deshabilitados (t:59-60); `len(query('#commands-apply')) == 0` (t:61); `app.screen` es `CommandEditor` (t:63); existen `source/hello.cmd` y `engine.root/pocketools/tools/hello.cmd` (t:68-69); `app.screen` es `ShortcutDialog` (t:74); `len(query('#shortcut-coupled')) == 0` (t:75); `link.call_args.args[1:6] == ('one','tools','hello.cmd','TEST','verde')` (t:82); `link.call_args.args[6] == ['hello world','-v']` (t:83). Además, t:50-54: `#package-folder, #package-mode, #package-browse` ausentes; `#package-destination` contiene `str(source)` |
| 2 | `test_selection_controls_edit_and_shortcut_even_after_refresh` | t:85 | Registra `tools` (`register(…,'new')`) y guarda `hello.cmd` con `save_script`. Abre `PackageCommandsDialog(engine,'tools','one')`. (1) Para `commands-edit` y `commands-shortcut`: comprueba deshabilitado y llama `screen.on_button_pressed(Button.Pressed(button))`. (2) `#commands-entry` = `hello.cmd`; pausa. (3) `#commands-profile.clear()`; pausa. (4) `#commands-entry.clear()`; pausa. (5) `screen.perform(lambda: None, lambda _: None)`; `settle`. (6) `await screen.refresh_commands()`; pausa. | (1) `app.screen is screen` tras cada pulsación (t:96). (2) `#commands-edit` y `#commands-shortcut` habilitados (t:99-100). (3) `#commands-shortcut` deshabilitado y `#commands-edit` habilitado (t:103-104). (4) `#commands-edit` deshabilitado (t:107). (5) ambos deshabilitados (t:110-111). (6) ambos deshabilitados (t:114-115) |
| 3 | `test_live_package_has_no_snapshot_update_button` | t:117 | Registra `tools` (`'new'`). Abre `PocketoolApp` por defecto (`PocketoolsDialog(engine,'one')`) | `len(query('.pocketool-update')) == 0` (t:121); `len(query('.pocketool-manage')) == 1` (t:122) |
| 4 | `test_discard_and_external_conflict_keep_unsaved_editor_content` | t:124 | Registra `tools`. Abre `CommandEditor(engine,'tools')`, con `capture` parcheado. (1) `#command-name` = `hello`; `#command-content` = `echo first`; `click #command-save`; `settle`. (2) Escribe `echo external` en `source/hello.cmd`. (3) `#command-content` = `echo editor`; `click #command-save`; `settle`. (4) `click #command-close-bottom`. (5) `click #discard-cancel`. | (3) `.pocketool-error` contiene `fuera del editor` (t:137). `#command-content.text == 'echo editor'` (t:138). (4) `app.screen` es `DiscardDialog` (t:140). (5) `app.screen` es `CommandEditor` (t:142) |
| 5 | `test_discard_confirm_dismisses_editor_without_fatal` | t:144 | Registra `tools`. Abre `CommandEditor(engine,'tools')` (sin `capture` parcheado). (1) `#command-content` = `echo changed`. (2) `click #command-close-bottom`. (3) `click #discard-confirm`; `settle`. | (2) `app.screen` es `DiscardDialog` (t:150). (3) `app.screen` no es `CommandEditor` ni `DiscardDialog` (t:153) |
| 6 | `test_template_documents_selected_profile_without_overwriting_edits` | t:155 | Registra `tools`. Crea perfil `two` con `workspace=shared-work` y `env={API_SECRET: private-value}`. Abre `PackageCommandsDialog(engine,'tools','two')`. (1) `click #commands-new`. (2) `#command-kind` = `ps1`; pausa. (3) `#command-content.load_text('Write-Host custom')`; `#command-kind` = `cmd`; pausa. | (1) el texto empieza por `@echo off\nchcp 65001 >nul\n` (t:162); contiene `::MITO_PROFILE=two` (t:163), `::MITO_WORKSPACE=<root>/workspaces/shared-work` (t:164), `::HOME=<root>/home` (t:165); no contiene `private-value` (t:166) ni `API_SECRET` (t:167); `workspaces/shared-work` no existe (t:168). (2) contiene `# MITO_PROFILE=two` (t:171) y no contiene `@echo off` (t:172). (3) el texto sigue siendo `Write-Host custom` (t:176) |
| 7 | `test_git_includes_only_checked_paths_and_exposes_retry` | t:178 | Registra `tools`. Parchea `mito.pocketool_git.review` → `reviewed` (rama `main`, head `abc`, url `https://example.invalid/tools.git`, cambios `hello.cmd` (`??`) y `unrelated.txt` (` M`)) y `mito.pocketool_git.commit` → `{committed: True, pushed: False, push_error: 'offline'}`. Abre `GitDialog(engine,'tools',{'hello.cmd'})`. (1) `settle`. (2) `click #git-push`; `settle`. (3) `click #git-refresh`; `settle`. (4) `click #git-upload`; `settle`. | (1) `#git-file-0` marcado; `#git-file-1` no marcado (t:188-189). (2) `commit.call_args.args[3] == ['hello.cmd']` (t:192); `args[6]` verdadero (t:193); `.pocketool-error` contiene `offline` (t:194); `#git-push` deshabilitado (t:195). (4) `commit.call_args.args[3] == []` (t:200) |

Los tests 1-7 usan `click(pilot, selector)` y `settle(app, pilot)` (`settle`: pausa, `workers.wait_for_complete()`, pausa; t:41-44).

Nota: el test 7 pulsa `#git-refresh` y `#git-upload` entre medias; el paso 3 es necesario porque tras el push `reviewed` se pone a `None` (pe:321).

## 10. Dependencias

- `mito.pocketools`: `info`, `sources`, `update`, `is_live_source` (`pocketools.md`).
- `mito.pocketool_authoring`: `create_package`, `source_folder`, `script_template`, `commands`, `read_script`, `save_script`, `open_source`, `edit_local_copy`, `is_repository` (`pocketool_authoring.md`).
- `mito.pocketool_git`: `review`, `commit` (`pocketool_git.md`).
- `mito.pocketool_execution`: `target`, `shortcut` (`pocketool_execution.md`).
- `mito.ui.ShortcutDialog` (importado dentro de `commands-shortcut`).
- `mito.storage`: `YitoError`, `identifier`, `inside`.
- `mito.error_tracking.capture`.
- `mito.dialog_header.DialogHeader`, `mito.localized_ui.ModalScreen`, `mito.i18n.tr`.
- `mito.engine.Engine` (`profiles()`, `root`, `context_variables`).
- Textual: `work`, `Button`, `Checkbox`, `Input`, `Select`, `Static`, `TextArea`, `VerticalScroll`, `Horizontal`, `Vertical`, `Text` (`rich.text`).

## 11. Notas para Rust

- Crates: `mito-tui` (vistas) y `mito-pocketools` (backend). Ratatui no tiene `Select` ni `TextArea` integrados: `Select` = lista desplegable propia; `TextArea` = editor propio con numeración de línea, `soft_wrap` desactivado y Tab que indenta.
- `WorkDialog` → un estado `Busy` con lista de controles a deshabilitar y un canal de respuesta al bucle principal. Mismo orden: deshabilitar, trabajar, restaurar, callback solo sin error.
- Las plantillas de comandos (`script_template`) y la detección de cambios (`values() != initial`) son funciones puras con tests de tabla.
- Los textos de la sección 8 son el contrato visual; los colores y anchos son los CSS de cada sección.
- El test 7 (GitDialog) necesita un backend de Git simulado: en Rust, un trait `GitBackend` con `review` y `commit`, implementado en memoria para el test.
- `Checkbox` con `Text(f'{status}  {path}')`: la ruta se muestra tal cual (sin escapar marcado; ratatui no interpreta marcado).

## Dudas

- **D1. Renombrado al cambiar el tipo de un comando existente.** Cambiar `command-kind` de un comando existente cambia la extensión, y `save_script` borra el archivo anterior (`pocketool_authoring.py:258`, `old.unlink()`). El diálogo no avisa. ¿Es intencionado?
- **D2. Enter en el alta de paquete.** `PackageDialog` no tiene `on_input_submitted`: Enter en `package-name` o `package-info` no crea la carpeta. `ShortcutDialog` sí responde a Enter (ui:334-340). ¿Debe Rust enviar con Enter en el alta de paquete?
- **D3. «Guardar y revisar Git» tras una edición externa de Git.** El botón `command-git` se calcula una vez al componer (pe:177). Si el usuario hace `git init` mientras el editor está abierto, el botón sigue deshabilitado. ¿Debe reevaluarse tras guardar?
- **D4. Mensaje de commit por defecto.** El mensaje es `Pocketools: {paquete}` (pe:258) y no se valida en la UI (la comprobación está en `commit`). ¿Debe la UI mostrar un aviso antes de enviar?
- **D5. Sincronización y estado de la fila.** Tras `Actualizar`, la fila muestra la descripción nueva, pero no se recalcula si `Actualizar` debe seguir visible (`is_live_source` no se vuelve a evaluar). ¿Es correcto?
- **D6. Descripción de error poco informativa.** Cualquier fallo de `info()` se muestra como `Sin sincronizar o pocketool.json no válido` (pu:38), sin el motivo real (p. ej. `pocketool.json no contiene JSON válido`). ¿Debe mostrarse el motivo?
- **D7. Control inexistente en el test.** El test 1 comprueba `len(query('#commands-apply')) == 0` (t:61). No existe ningún `commands-apply` en el original. ¿Es un residuo de una versión anterior? ¿Debe el port tener un botón de aplicar?
- **D8. Sangría de Tab.** `tab_behavior='indent'` (pe:171) no fija el ancho de sangría ni el comportamiento de Shift+Tab. ¿Debe fijarse en el port (p. ej. 4 espacios)?
- **D9. Esc durante una operación.** Con `busy`, Esc y el botón de cierre no hacen nada y no muestran aviso (pe:35, pu:57). ¿Debe mostrarse `Procesando…` como aviso?
- **D10. Pocketools sin paquete para comandos.** `PackageCommandsDialog` acepta `profile` None: `commands-shortcut` queda deshabilitado, pero `commands-new` sigue activo (pe:418-421). ¿Es correcto que el editor use la plantilla sin profile (`MITO_PROFILE=<profile>`, pocketool_authoring.py:17-21)?

## Posibles fallos del original

- **F1. Errores de `compose` sin capturar.** `PocketoolsDialog.compose` llama a `is_live_source` (pu:49) y `inside` (pu:34, dentro de `description`, fuera del `try`). Si fallan, el error sale al montar el diálogo, después de que `ui:1373-1377` ya no lo capture. Lo mismo para `PackageCommandsDialog.compose`: `sources(...)[self.package]` (pe:356) lanza `KeyError` si el paquete ya no está configurado; `inside(...)` (pe:358) y `commands(...)` (pe:359) no están protegidos cuando `folder` es `None`.
- **F2. `busy` puede quedar atascado.** `GitDialog.show_review` pone `busy = True` (pe:279) y `mount_changes` lo pone a `False` (pe:293). Si `mount_changes` lanza (p. ej. al montar los `Checkbox`), `busy` queda `True`: el diálogo ya no cierra ni responde a botones.
- **F3. Errores de validación del usuario registrados como incidencias.** `background` (pe:65-66) llama a `capture` para cualquier `Exception`, incluidos `YitoError` de validación esperados (`Ya existe el comando…`, `La configuración cambió…`). Ensucia el registro de errores con errores normales.
- **F4. Copia instalada sin comprobar.** `PackageCommandsDialog.__init__` (pe:347-350) captura los errores de `source_folder`, pero `compose` lista `commands(self.folder or installed)` (pe:358-359) sobre la copia instalada sin capturar nada. Un `pocketool.json` inválido en esa copia produce una excepción al montar el diálogo, no un mensaje en `.pocketool-error`. Bajo.
- **F5. Plantilla sustituida solo por igualdad exacta.** `on_select_changed` (pe:199) compara el texto exacto con la plantilla. Un espacio o salto de línea añadido por el usuario impide la sustitución sin aviso. Es intencionado según el comentario implícito, pero no está documentado.
- **F6. Botón de Git no se recalcula.** `command-git` (pe:177) se calcula al componer. Si la carpeta cambia de estado mientras el editor está abierto, el botón no se actualiza (ver D3).
- **F7. Ruta de destino con nombre inválido.** Con un nombre inválido, `package-destination` muestra `…/pocketools/` (pe:105-106, `name = ''`). El error solo aparece al pulsar Crear. Confuso, pero no bloquea.
