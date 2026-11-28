# pocketool_execution.py → mito-engine::pocketool_execution (y mito-terminal / mito-desktop para accesos)

Origen: `core/app/mito/pocketool_execution.py` (184 líneas). Tests: 6 de los 25 de `core/tests/test_pocketool_authoring.py` (`AuthoringTests`, líneas 90, 214, 243, 258, 288, 293). Los demás tests del mismo archivo están en `pocketool_authoring.md` y `pocketool_git.md`.

Convención: `pocketool_execution.py:NN` es la línea del original. Los mensajes entre comillas son literales en español que pasan por `tr()`.

## Responsabilidad

Resolver, en el momento de lanzar, los comandos instalados de un paquete pocketool (`.cmd` y `.ps1`) y ejecutarlos o abrirlos en una pestaña de MITO con el contexto del profile activo. Deriva lanzadores `.cmd` de los `.ps1` que no tienen un `.cmd`, mantiene los accesos directos (`.lnk`) registrados y codifica los argumentos. Nunca escribe comandos del usuario.

## 1. API pública del original

| Función | Línea | Entradas | Salida | Errores (mensaje exacto) |
|---|---|---|---|---|
| `LAUNCHER_HEADER` | 12 | (constante) | `'@rem MITO generated PowerShell launcher\n'` | — |
| `launcher_content(filename)` | 15 | `filename: str` (nombre del `.ps1`) | `str` con LF (contenido exacto, sección 3.1) | nunca |
| `generated_launcher(path)` | 22 | `path: Path` | `bool` | nunca (devuelve `False` si no aplica o falla la lectura) |
| `prepare_commands(payload)` | 30 | `payload: Path` (raíz del paquete) | `None` | Los de `command_filename` se capturan (`:39`). `OSError` al escribir sin capturar |
| `target(engine, package, filename)` | 47 | `engine`, `package: str`, `filename: str` | `Path` (fichero existente) | «Pocketool no configurada: {p1}» (`:51`). «La pocketool contiene enlaces no admitidos» (`:54`). Los de `info`. Los de `script_path`: «Nombre de comando no válido: {p1}» (`pocketool_authoring.py:86`). «No existe {p1}» (`:58`) |
| `encoded_arguments(arguments)` | 62 | `list \| tuple` de `str` | `str` base64 | «Argumentos no válidos.» (`:64`) |
| `decoded_arguments(value)` | 68 | `value: str` base64 | `list` de `str` | «Argumentos no válidos.» (`:74`) |
| `terminal_command(engine, profile, package, filename, arguments=())` | 77 | `profile`, `package`, `filename`, `arguments` | `list[str]` (argv de Windows Terminal) | Los de `command_filename` («Usa un nombre sin extensión: letras, números, guion o guion bajo.», `pocketool_authoring.py:33`), `identifier`, `engine.profile`, `target`, `batch_command` (jobs, no revisado aquí), «Argumentos no válidos.» (`:64`) |
| `launch(engine, profile, package, filename, arguments=())` | 96 | igual | `0` | Los de `terminal.prepare` y `terminal_command`; `OSError` de `Popen` sin capturar |
| `shortcut_command(engine, profile, package, filename, arguments=())` | 103 | igual | `list[str]` (argv del acceso directo) | Los de `terminal_command` |
| `migrate_shortcuts(engine)` | 112 | `engine` | `None` | Nada se propaga por registro. Captura `YitoError`, `OSError`, `ValueError`, `TypeError`, `KeyError`, `subprocess.SubprocessError`. Registra con `logging` el aviso «Could not migrate Pocketool shortcut %s» (`:136`) |
| `execute(engine, profile, package, filename, arguments=())` | 139 | igual | `int` (código de salida) | Los de `target`, `engine.execution_context`, `batch_command`, `ProcessJob.spawn` (sin capturar) |
| `shortcut(engine, profile, package, filename, badge=None, color=None, arguments=())` | 159 | igual + `badge`, `color` | `Path` del `.lnk` escrito | Los de `terminal_command`, `badge_text`, `badge_color`, `application_icon`, `desktop_path`, `write_link` (`shortcuts.py`). `read_json` sin capturar. `identifier` para `profile` y `package` |

Constantes internas: ninguna más.

## 2. Formatos de disco

### 2.1 Lanzador `.cmd` generado (dentro del paquete, junto al `.ps1`)

Se escribe junto a cada `<nombre>.ps1` que no tiene un `.cmd`, `.bat`, `.exe` ni `.com` homónimo (`pocketool_execution.py:41-44`). Contenido exacto (ver 3.1). Ejemplo para `hello.ps1`, 206 bytes con CRLF:

```
@rem MITO generated PowerShell launcher\r\n
@echo off\r\n
"%SystemRoot%\System32\WindowsPowerShell\v1.0\powershell.exe" -NoLogo -NoProfile -ExecutionPolicy Bypass -File "%~dp0hello.ps1" %*\r\n
exit /b %errorlevel%\r\n
```

### 2.2 `core/state/pocketool-shortcuts/<tag>.json`

Registro de cada acceso directo. Escrito con `write_json` (`storage.py:59-72`): UTF-8 sin BOM, `indent=2`, `ensure_ascii=False`, LF y un `\n` final. Claves (en el orden de `shortcut`, líneas 182-183):

| Clave | Tipo | Contenido |
|---|---|---|
| `path` | `str` | Ruta absoluta del `.lnk` en el escritorio |
| `profile` | `str` | Profile (`identifier`, minúsculas) |
| `package` | `str` | Paquete (`identifier`, minúsculas) |
| `command` | `str` | Nombre completo del comando, p. ej. `hello.cmd` |
| `badge` | `str` | Texto de insignia (de `badge_text`) |
| `color` | `str` | Color (de `badge_color`) |
| `arguments` | `list[str]` | Argumentos guardados tal cual |
| `launcher` | `str` | Siempre `'pythonw'` en el original (`:183`) |

Ejemplo (adaptado de `test_pocketool_authoring.py:268-269`):

```json
{
  "path": "C:\\Users\\ejemplo\\Desktop\\one - tools-hello.lnk",
  "profile": "one",
  "package": "tools",
  "command": "hello.cmd",
  "badge": "TEST",
  "color": "verde",
  "arguments": ["a;b", "two words"],
  "launcher": "pythonw"
}
```

Nombre del fichero: `tag + '.json'`, con `tag = sha256(f'{profile}/{package}/{filename}')[:16]` (hex, 16 caracteres; líneas 168-171). `filename` es el nombre tal como lo pasó el llamador (con extensión y capitalización originales); `profile` y `package` ya están en minúsculas.

### 2.3 Acceso directo `.lnk`

Nombre: `f'{profile} - {package}-{Path(filename).stem}.lnk'` (línea 175). Si existe y no es la ruta registrada, se prueba `'{stem} (2).lnk'`, `(3)`, etc. (líneas 177-180). Icono: `core/assets/branding/pocketools.ico` aplicado a través de `application_icon(engine, 'pocketool-' + tag, badge, icono, color=color)` (líneas 169-170). El `.lnk` lo escribe `shortcuts.write_link` (ver `shortcuts.md`).

### 2.4 Lock

- `shortcut()` toma `mutation(engine.root)` (`mutation.lock`, línea 164) durante todo su cuerpo.
- `launch`, `execute`, `migrate_shortcuts`, `prepare_commands` y `terminal_command` no toman lock propio. `execute` obtiene el contexto con `engine.execution_context`, que sí toma `mutation(root)` (`engine.py:539`).

## 3. Comportamiento detallado

### 3.1 `launcher_content(filename)` y su comparación byte a byte

Literal producido (concatenación de las líneas 16-19, las cadenas de Python usan `\\` para una barra invertida):

```
@rem MITO generated PowerShell launcher\n
@echo off\n
"%SystemRoot%\System32\WindowsPowerShell\v1.0\powershell.exe" -NoLogo -NoProfile -ExecutionPolicy Bypass -File "%~dp0<filename>" %*\n
exit /b %errorlevel%\n
```

donde `<filename>` es el argumento (siempre `<stem>.ps1` en las llamadas del original). Sin BOM, ASCII puro.

En disco se escribe con `Path.write_text(content, encoding='utf-8', newline='\r\n')` (línea 44): cada `\n` se convierte en `\r\n` al escribir. El contenido en memoria sigue siendo LF.

`generated_launcher(path)` (líneas 22-27):

1. Devuelve `False` si `path.suffix.lower() != '.cmd'`, si es enlace o junction.
2. `expected = launcher_content(path.with_suffix('.ps1').name).replace('\n', '\r\n').encode('utf-8')`. Para `hello.cmd` el nombre esperado es `hello.ps1`.
3. Abre en binario y lee `len(expected) + 1` bytes. Devuelve `True` solo si esos bytes son **iguales** a `expected`. El `+1` hace que un byte de más (p. ej. una línea extra del usuario) produzca `False`.

Comparación: el contenido generado para `hello.ps1` tiene 206 bytes (CRLF incluidos). Cualquier cambio de un solo byte, incluido un cambio de fin de línea a LF, hace que el archivo se considere personalizado y no se retire ni se sobrescriba.

### 3.2 `prepare_commands(payload)` (líneas 30-44)

Se ejecuta antes de publicar (`pocketools.py:161`, `:177`) y al guardar en una copia viva (`pocketool_authoring.py:261`).

1. **Limpieza de huérfanos** (líneas 32-34). Para cada `path` de `payload.glob('*.cmd')` (solo nivel raíz): si es fichero, **no** existe su `.ps1` homónimo y `generated_launcher(path)` es verdadero, se borra. Así desaparece el lanzador de un `.ps1` renombrado o convertido.
2. **Generación** (líneas 35-44). Para cada `path` de `list(payload.glob('*.ps1'))`:
   a. `command_filename(path.stem, 'ps1')` (importado de `pocketool_authoring`). Si lanza `YitoError`, se salta el archivo (no es un nombre admitido).
   b. Si existe `path.with_suffix(ext)` para `ext` en `('.cmd', '.bat', '.exe', '.com')`, se salta: el usuario ya tiene un comando homónimo.
   c. Escribe `path.with_suffix('.cmd')` con `launcher_content(path.name)`, UTF-8, CRLF.

Consecuencia: un `.ps1` cuyo nombre no pasa `command_filename` no recibe lanzador, pero `commands()` (`pocketool_authoring.py:74-81`) no valida nombres y sí lo lista. Ver Dudas D3.

### 3.3 `target(engine, package, filename)` (líneas 47-59)

1. `package = identifier(package)`.
2. Si `package not in sources(engine.root)`: «Pocketool no configurada: {p1}» (línea 51, `p1` = paquete en minúsculas).
3. `folder = inside(engine.root/'pocketools', package)`. Si `folder` es enlace o junction: «La pocketool contiene enlaces no admitidos».
4. `info(folder)` (valida `pocketool.json`).
5. `path = script_path(folder, filename)` (`pocketool_authoring.py:84-90`). Rechaza valores que no son `str`, vacíos, con directorio, o con extensión distinta de `.cmd`/`.ps1`.
6. Si `not path.is_file()`: «No existe {p1}» (`p1` = `filename`).
7. Devuelve `path`.

Este es el único punto de resolución de comandos. Los lanzadores (`launch`, `execute`, `shortcut`) lo llaman antes de tocar nada, así que un comando ausente nunca crea un `.lnk` ni abre una pestaña.

### 3.4 `encoded_arguments` y `decoded_arguments` (líneas 62-74)

Codificación (`encoded_arguments`):

1. Rechaza con «Argumentos no válidos.» si `arguments` no es `list` ni `tuple`, si algún elemento no es `str`, o si algún elemento contiene `\0`.
2. `json.dumps(list(arguments), ensure_ascii=True)`: todo queda en ASCII (los caracteres no ASCII se escapan `\uXXXX`).
3. `base64.b64encode(...)` sobre esos bytes ASCII, con relleno estándar. Resultado: `str` ASCII.

Decodificación (`decoded_arguments`):

1. `base64.b64decode(value, validate=True)`: rechaza caracteres fuera del alfabeto base64 (`!!!` falla).
2. `json.loads(bytes)` (acepta UTF-8/16/32 detectado).
3. `encoded_arguments(arguments)` valida el resultado: debe ser una lista de `str` sin `\0`. Por eso `{}` y `[1]` fallan aunque sean JSON válido.
4. `ValueError` o `TypeError` (base64, JSON, UTF-8) se convierten en «Argumentos no válidos.». Los `YitoError` de `encoded_arguments` se propagan con el mismo mensaje.

Motivo (comentario de línea 91-92 en el original y `ARCHITECTURE.md`): los argumentos viajan en Windows Terminal como un único token base64, así `;` no se interpreta como separador de acciones de pestaña.

### 3.5 `terminal_command(engine, profile, package, filename, arguments=())` (líneas 77-93)

1. `profile, package = identifier(profile), identifier(package)`.
2. `command_filename(Path(filename).stem, Path(filename).suffix.lower()[1:])`: valida nombre y tipo (línea 81). Un nombre no admitido lanza «Usa un nombre sin extensión: letras, números, guion o guion bajo.».
3. `engine.profile(profile)`: falla si el profile no existe (no verificado aquí).
4. `path = target(engine, package, filename)`. Si `path.suffix.lower() == '.cmd'`: `batch_command(path, arguments, {})` (línea 86) solo para validar comillas y saltos de línea antes de crear un acceso. Su resultado se descarta.
5. `argv = terminal.command(engine, profile)` (`terminal.py:46`): argv base de Windows Terminal para el profile.
6. `argv[argv.index('--title') + 1] = f'{package}/{filename} ({profile})'` (línea 89): título de pestaña.
7. `index = argv.index('-m')`; `argv[index + 2:] = ['pocketool-run', '--owned', '--profile', profile, '--package', package, '--entry', filename, '--arguments64', encoded_arguments(arguments)]` (líneas 90-92). Sustituye el comando de MITO por el subcomando `pocketool-run --owned` y el JSON de argumentos en base64.
8. Devuelve `argv`.

Notas: `--owned` hace que `pocketool-run` ejecute el comando en la pestaña (ver `cli.md`) y pause al salir (`cli_f8.md`). `--arguments64` es el canal de argumentos.

### 3.6 `launch(engine, profile, package, filename, arguments=())` (líneas 96-100)

1. `terminal.prepare(engine)` (`terminal.py:74`). Esto también ejecuta `migrate_shortcuts` (`terminal.py:127`).
2. `subprocess.Popen(terminal_command(...), cwd=engine.root)`. No espera al proceso.
3. Devuelve `0`.

### 3.7 `shortcut_command(...)` (líneas 103-109)

1. `terminal = terminal_command(...)`.
2. `child = terminal[terminal.index('-m') + 2:]`.
3. `child.remove('--owned')`. Deja `pocketool-run` sin `--owned`: el acceso directo no abre una pestaña propia, usa el lanzador sin consola.
4. Devuelve `[str(engine.root/'core/tools/python/pythonw.exe'), '-B', '-I', '-X', 'utf8', '-m', 'mito', *child]`.

Comentario de línea 104-105: el acceso no se asocia al ejecutable de Terminal compartido, para que Windows no use el icono de la ventana de MITO. El icono sale del `.lnk` (pocketools.ico).

En Rust, el argv equivalente es `[core\bin\mitow.exe, pocketool-run, --profile, …, --arguments64, …]` (ver Notas para Rust).

### 3.8 `migrate_shortcuts(engine)` (líneas 112-136)

Se llama en cada `terminal.prepare`. Solo migra registros **antiguos**.

1. `folder = core/state/pocketool-shortcuts`. Recorre `folder.glob('*.json')`.
2. Para cada registro, dentro de un `try` (líneas 118-136):
   a. `data = read_json(registry)`. Si no es `dict`: `ValueError('Invalid Pocketool shortcut record')`, que se captura como registro malo.
   b. Si `data.get('launcher') == 'pythonw'`: se salta (ya migrado).
   c. `path = Path(data['path'])`. Se salta si no es fichero, no es `.lnk` o es enlace.
   d. `values = (engine, data['profile'], data['package'], data['command'], data.get('arguments', []))`.
   e. `old = terminal_command(*values)` (argv actual, con `--owned`). `argv = shortcut_command(*values)` (argv nuevo, sin `--owned`, con `pythonw`).
   f. `targets = [core/tools/windows-terminal/WindowsTerminal.exe, core/tools/windows-terminal/YitoTerminal.exe]`.
   g. `if retarget_link(path, targets, old[1:], argv)`: `write_json(registry, dict(data, launcher='pythonw'))`. `retarget_link` (en `shortcuts.py`) reescribe el `.lnk` solo si su destino y argumentos siguen coincidiendo con `old`, conservando `IconLocation` y demás propiedades (tests líneas 258-286).
3. Cualquier `YitoError`, `OSError`, `ValueError`, `TypeError`, `KeyError` o `subprocess.SubprocessError` en un registro: `logging.getLogger(__name__).warning('Could not migrate Pocketool shortcut %s', registry, exc_info=True)`. Continúa con el siguiente.

Idempotente: tras una migración correcta el registro lleva `launcher: "pythonw"` y no se vuelve a tocar (test línea 274, `retarget.assert_called_once()`).

### 3.9 `execute(engine, profile, package, filename, arguments=())` (líneas 139-156)

1. `path = target(engine, package, filename)`.
2. `env, workspace = engine.execution_context(profile)` (`engine.py:537`): toma `mutation(root)`, calcula el entorno del profile y crea `workspaces/<workspace>` (`mkdir(parents=True, exist_ok=True)`).
3. Si `.cmd`: `argv = batch_command(path, arguments, env)` (jobs; no revisado aquí).
4. Si no (`.ps1`): `powershell = Path(os.environ.get('SystemRoot', 'C:/Windows')) / 'System32/WindowsPowerShell/v1.0/powershell.exe'`. `argv = [str(powershell), '-NoLogo', '-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', str(path), *arguments]`.
5. `job = ProcessJob()` (`processes.py`). `process = job.spawn(argv, cwd=workspace, env=env, creationflags=0)`. `spawn` añade `CREATE_SUSPENDED` (`0x4`, `processes.py:101`) antes de `creationflags`.
6. `result = process.wait()`; `job.wait_empty()` (espera a que el árbol de procesos del Job termine, incluidos los hijos); `return result`.
7. `finally: job.close()`.

El entorno del proceso de MITO no se modifica (test línea 307: `dict(os.environ) == before`). El entorno del hijo es solo `env`.

### 3.10 `shortcut(engine, profile, package, filename, badge=None, color=None, arguments=())` (líneas 159-184)

Ejecutado bajo `mutation(engine.root)` (línea 164):

1. `profile, package = identifier(profile), identifier(package)`.
2. `prepare(engine)` (terminal, incluye `migrate_shortcuts`).
3. `argv = shortcut_command(engine, profile, package, filename, arguments)`. Valida el comando (sección 3.5 y 3.3).
4. `badge = badge_text(engine, badge)`; `color = badge_color(engine, color)`.
5. `tag = hashlib.sha256(f'{profile}/{package}/{filename}'.encode()).hexdigest()[:16]`.
6. `icon = application_icon(engine, 'pocketool-' + tag, badge, core/assets/branding/pocketools.ico, color=color)`.
7. `registry = core/state/pocketool-shortcuts/<tag>.json`. `old = read_json(registry) if registry.exists() else {}`.
8. `destination = desktop_path()`. `destination.mkdir(parents=True, exist_ok=True)`.
9. `stem = f'{profile} - {package}-{Path(filename).stem}'`. `path = destination/(stem+'.lnk')`. Mientras `path.exists()` y `str(path) != old.get('path')`: `path = destination/f'{stem} ({number}).lnk'`, `number` desde 2.
10. `write_link(path, argv, engine.root, icon)` (`shortcuts.py`).
11. `write_json(registry, {path, profile, package, command: filename, badge, color, arguments: list(arguments), launcher: 'pythonw'})`.
12. Devuelve `path`.

Test de referencia (línea 214, sección 6): el nombre del `.lnk` es `one - tools-hello.lnk` (paso 9).

## 4. Invariantes

1. Ningún lanzador o acceso ejecuta un comando sin pasar por `target()`, que valida que el paquete está configurado, que la carpeta no es enlace, que `pocketool.json` es válido y que el archivo existe.
2. El lanzador `.cmd` generado se reconoce solo por su contenido exacto (206 bytes para `hello`). Los lanzadores personalizados (cualquier byte distinto) nunca se borran ni se sobrescriben.
3. `prepare_commands` no sobrescribe un `.cmd` con el mismo nombre que un `.ps1`: el `.cmd` existente tiene prioridad.
4. Los argumentos viajan solo en base64 de JSON ASCII. Ningún argumento pasa como texto en la línea de comandos de Terminal ni en el `.lnk`.
5. Un acceso directo siempre apunta al lanzador sin consola (`pythonw`/`mitow`) y nunca a `--owned`.
6. El entorno del profile se calcula con `execution_context` una sola vez por ejecución, con el lock de `mutation`.
7. `migrate_shortcuts` no modifica un `.lnk` cuyo destino o argumentos no coinciden (`retarget_link` devuelve `False`, test línea 283-286).
8. La resolución de `SystemRoot` usa solo el entorno del proceso de MITO, nunca el del profile.

## 5. Casos límite y errores

- Selección vacía en el diálogo (`None` o `''`): `target` lanza `YitoError` por `script_path` (test línea 90). En Rust se modela como `Option::None`.
- Argumentos con `\0`, no `str`, o no lista: «Argumentos no válidos.».
- Base64 con caracteres no válidos (`!!!`) o JSON que no es lista (`{}`, `[1]`): «Argumentos no válidos.» (test línea 288).
- `config.properties` vacío tras crear el acceso: `target` falla con «Pocketool no configurada: tools» (test línea 238-241).
- Registro de acceso con `launcher` distinto de `pythonw` pero `path` ausente: se registra el aviso y se continúa.
- `.lnk` modificado manualmente: `retarget_link` devuelve `False`, el registro no cambia y no hay error visible.
- Un `.ps1` con nombre no admitido (p. ej. `a&b.ps1`) no recibe lanzador, aunque `target()` lo acepta si existe el archivo exacto. Ver Dudas D3.
- `shortcut()` con `badge` o `color` no válidos: los errores de `badge_text`/`badge_color` se propagan antes de escribir nada.

## 6. Casos de test del original

Clase `AuthoringTests` de `core/tests/test_pocketool_authoring.py`. `setUp` (líneas 21-27): `Engine(base/'mito')` inicializado, `folder = base/'source'`. `create()` (línea 29) llama a `author.register(engine, 'tools', folder, 'My tools', 'new')`.

| Test | Línea | Qué comprueba | Datos de entrada | Salida esperada |
|---|---|---|---|---|
| `test_missing_selection_is_a_user_error_not_a_type_error` | 90 | `target` rechaza selecciones vacías con `YitoError`, no con `TypeError` | `create()`; valores `Select.NULL`, `type(Select.NULL)()`, `None`, `''` para `filename` | Cada caso: `execution.target(engine,'tools',value)` lanza `YitoError` |
| `test_shortcut_resolves_updated_copy_and_carries_profile_and_data` | 214 | El acceso usa el nombre `one - tools-hello.lnk`, el argv de `pythonw`, codifica los argumentos sin inyección, pasa el icono y el color, y `execution_context`/`target` resuelven la copia | `create()`; `save_script` de `hello.cmd` con `echo test`; perfil `one` con `env={'TEST_PROFILE':'one'}`; `WindowsTerminal.exe` tocado; `desktop_path` → `base/desktop`; `application_icon` y `write_link` parcheados; `shortcut(engine,'one','tools','hello.cmd','TEST','verde', ['with spaces','&echo injected','semi;colon','%PATH%',''])` | `path.name == 'one - tools-hello.lnk'`. `argv[0] == core/tools/python/pythonw.exe`. `'--owned' not in argv`. `'pocketool-run' in argv`. `'&echo injected' not in argv`. Argumentos decodificados = la lista original. Icono `args[3] == core/assets/branding/pocketools.ico`, `color == 'verde'`. `execution_context('one')`: `env['TEST_PROFILE'] == 'one'`, `workspace == workspaces/one`. `target(...) == pocketools/tools/hello.cmd`. Tras vaciar `config.properties`: `target` lanza `YitoError` |
| `test_shortcut_launcher_opens_owned_terminal_with_mito_icon` | 243 | `launch` usa `YitoTerminal.exe` cuando existe y añade `--owned` con argumentos codificados | `create()`; `hello.cmd` con `echo hello`; perfil `one`; `WindowsTerminal.exe` y `YitoTerminal.exe` tocados; `prepare` y `subprocess.Popen` parcheados; `launch(engine,'one','tools','hello.cmd',['a;b','two words'])` | `argv[0] == windows-terminal/YitoTerminal.exe`. `'--owned' in argv`. Argumentos decodificados = `['a;b','two words']` |
| `test_registered_terminal_shortcuts_migrate_once_and_keep_metadata` | 258 | Migración de un registro antiguo una sola vez; un `.lnk` no coincidente se deja intacto | `create()`; `hello.cmd`; perfil `one`; `WindowsTerminal.exe` tocado; `custom name.lnk`; registro `core/state/pocketool-shortcuts/example.json` = `{path, profile:'one', package:'tools', command:'hello.cmd', badge:'TEST', color:'verde', arguments:['a;b','two words']}`; `retarget_link` parcheado a `True`, luego a `False` | Primera y segunda `migrate_shortcuts`: `retarget` llamado **una** vez con `path == link`, `old_targets == [WT, YT]`, `'--owned' in old_args`, `'--owned' not in new_argv`, `new_argv[0] == pythonw.exe`. Registro = `dict(data, launcher='pythonw')`. Con `retarget` a `False`: registro = `data` original |
| `test_argument_payload_validation` | 288 | `decoded_arguments` rechaza base64 no válido, JSON no lista, lista con no-`str` | `'!!!'`; `base64(b'{}')`; `base64(b'[1]')` | Cada caso lanza `YitoError` |
| `test_execution_uses_profile_context_and_job_without_mutating_host_environment` | 293 | `execute` usa el contexto del profile, el Job, `-File`, los argumentos al final, y no altera el entorno del host | `create()`; `hello.ps1` con `Write-Output test`; perfil `one` con `env={'POCKETOOL_TEST':'one'}`; `mito.processes.ProcessJob` parcheado con `wait()` = `7`; `execute(engine,'one','tools','hello.ps1',['two words','&literal'])` | Devuelve `7`. `spawn.kwargs['cwd'] == workspaces/one`. `spawn.kwargs['env']['POCKETOOL_TEST'] == 'one'`. `argv[-2:] == ['two words','&literal']`. `'-File' in argv`. `os.environ` sin cambios. `job.close()` llamado una vez |

## 7. Dependencias

- `pocketool_authoring.py`: `command_filename` (31), `script_path` (84). Importaciones diferidas en ambos sentidos: `pocketool_execution.py:36,48,79` y `pocketool_authoring.py:78,249` (importa `generated_launcher`).
- `pocketools.py`: `info`, `sources` (importados a nivel de módulo, línea 10).
- `storage.py`: `YitoError`, `identifier`, `inside`, `mutation`, `read_json`, `write_json`.
- `i18n.py`: `tr`.
- `terminal.py`: `command` (46), `prepare` (74), `migrate_shortcuts` se llama desde `prepare` (127).
- `shortcuts.py`: `application_icon`, `badge_text`, `badge_color`, `desktop_path`, `write_link`, `retarget_link` (no revisados en detalle aquí; ver `shortcuts.md`).
- `jobs.py`: `batch_command(path, arguments, env)`. Se usa en `terminal_command` (86), `execute` (145). Ver `jobs.md`.
- `processes.py`: `ProcessJob` (`spawn` en 99-101, `wait`, `wait_empty`, `close`).
- `engine.py`: `profile` (88), `installed`, `bins`, `context_variables` (523), `execution_context` (537).
- Stdlib: `base64`, `json`, `os`, `subprocess`, `pathlib`, `hashlib`, `logging`.

## Notas para Rust

- Los accesos directos de MITO **ya no usan `pythonw.exe`**. Se lanzan con `core\bin\mitow.exe` (ADR 0013, «Lanzador sin consola»). El argv de `shortcut_command` pasa a `[core\bin\mitow.exe, pocketool-run, --profile, …, --package, …, --entry, …, --arguments64, …]`, sin `-B -I -X utf8 -m mito` ni `--owned`. Los tests que comprueban `pythonw.exe` (líneas 228, 280) se adaptan a `mitow.exe`.
- La **migración** (`migrate_shortcuts`) de los accesos antiguos a `mitow.exe` corresponde a F11 (ADR 0013, línea 38). No está en F10. En F10 se portan `launch`, `execute` y `shortcut` con `mitow.exe`; la migración de registros heredados se deja tal como en el original, o se marca como pendiente hasta F11.
- Partición de crates (ADR 0002): `prepare_commands`, `generated_launcher`, `launcher_content`, `target`, `encoded_arguments`, `decoded_arguments` y `execute` van a `mito-engine::pocketool_execution`. `terminal_command`, `launch`, `shortcut_command` y `migrate_shortcuts` dependen de `mito-terminal`. `shortcut` depende de `mito-desktop::shortcuts` (F8). Según ADR 0002, `mito-engine` no puede depender de `mito-terminal` ni de la capa de escritorio; esas funciones se implementan en el crate superior y se llaman desde allí.
- `ProcessJob`: `mito-win::jobs` (F8). `execute` lo consume desde `mito-engine`. `mito-engine` ya depende de `mito-win` (ADR 0002). `unsafe` solo en `mito-win`.
- Argumentos: `serde_json` con salida ASCII (escapado `\uXXXX`) y `base64` estándar con relleno. Validar que la lista son `String` sin `\0`.
- Lanzador `.cmd`: reproducir el contenido de 3.1 con CRLF. La comparación de `generated_launcher` debe ser **byte a byte** con la lectura de `len+1` bytes.
- `tag`: SHA-256 de `profile/package/filename` en UTF-8, primeros 16 caracteres hex (igual que `hashlib`).
- `identifier` y `command_filename`: mismas reglas que en el original (ver `pocketools.md`, sección Notas).
- Los tests de `AuthoringTests` de los líneas 214, 243 y 258 dependen de `desktop_path`, `write_link`, `application_icon` y `retarget_link` parcheados. En Rust, usar traits inyectables en el crate de escritorio.

## Dudas

- D1. El campo `launcher` se escribe como `'pythonw'` (línea 183), aunque el lanzador es ahora `mitow.exe`. ¿En Rust se escribe `"mitow"` o se mantiene `"pythonw"` por compatibilidad con registros de la instalación previa?
- D2. `--arguments64 ""` se trata como ausente (`__main__.py`: `if args.arguments64`), y se usa `args.arguments` en su lugar. ¿Es intencionado?
- D3. `target()` acepta cualquier nombre de archivo existente `.cmd`/`.ps1` (por ejemplo `a&b.ps1`) pero `command_filename` no. ¿Un archivo con nombre no admitido debe ser ejecutable desde la UI o solo desde `pocketool-run`?
- D4. `shortcut()` mantiene `mutation(root)` mientras llama a `prepare(engine)`. `terminal.command` y `prepare` no se revisaron aquí; si alguno toma `engine.environment` (`engine.py:519`), el lock de `msvcrt` no es reentrante en el mismo proceso. ¿Se verifica antes de portar?
- D5. `launch()` devuelve `0` sin esperar al proceso. ¿Es el comportamiento esperado de `pocketool-run` sin `--owned`?
- D6. `decoded_arguments` no limita el tamaño del argumento. La línea de comandos de Windows tiene un límite de 32767 caracteres. ¿Debe validarse en Rust?

## Posibles fallos del original

- F1. `migrate_shortcuts` captura solo una lista cerrada de excepciones (`pocketool_execution.py:134`). Un `AttributeError` o un error no previsto de `retarget_link` aborta la migración de **todos** los registros siguientes y, como `prepare()` la llama, puede impedir abrir el terminal (`terminal.py:127`).
- F2. `shortcut()` lee `read_json(registry)` sin capturar (`:172`). Un registro corrupto impide crear o actualizar el acceso, sin mensaje específico.
- F3. `prepare_commands` escribe el lanzador con `write_text`, no con `atomic_bytes`. Un corte deja un `.cmd` truncado. Ese archivo ya no coincide con el contenido esperado y se considera personalizado: aparece en `commands()` y nunca se regenera.
- F4. `terminal_command` sustituye `argv[index+2:]` asumiendo que existen `--title` (`:88`) y `-m` (`:90`). Un cambio en `terminal.command` provoca `ValueError` no capturado.
- F5. `shortcut()` compara `str(path) != old.get('path')` (`:178`) de forma sensible a mayúsculas. Una ruta registrada con capitalización distinta a la del disco produce un duplicado `(2).lnk`.
- F6. `shortcut()` escribe el registro (`:181-183`) después de crear el `.lnk` (`:181`). Un fallo de `write_json` deja un acceso sin registro: no se podrá migrar ni actualizar.
