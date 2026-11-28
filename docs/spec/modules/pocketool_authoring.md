# pocketool_authoring.py → mito-engine::pocketool_authoring

Origen: `core/app/mito/pocketool_authoring.py` (269 líneas). Tests: 12 de los 25 de `core/tests/test_pocketool_authoring.py` (`AuthoringTests`, líneas 32, 50, 60, 71, 97, 123, 138, 150, 165, 175, 187, 202). Los demás tests del archivo están en `pocketool_execution.md` (6) y `pocketool_git.md` (7).

Convención: `pocketool_authoring.py:NN` es la línea del original. Los mensajes entre comillas son literales en español que pasan por `tr()`. La UI que llama a estas funciones (`pocketool_editor_ui.py`) tiene su propio contrato.

## Responsabilidad

Autoría de paquetes pocketool en la carpeta de trabajo del usuario: crear o adoptar un paquete (`register`, `create_package`), clonar un remoto para editarlo con su historial (`edit_local_copy`), leer y guardar scripts `.cmd`/`.ps1` con control optimista de conflictos (`read_script`, `save_script`), y publicar la copia en `pocketools/<nombre>` cuando el origen es externo. Guardar nunca ejecuta comandos.

## 1. API pública del original

| Función | Línea | Entradas | Salida | Errores (mensaje exacto) |
|---|---|---|---|---|
| `script_template(engine, kind='cmd', profile=None)` | 15 | `engine`, `kind: 'cmd' \| 'ps1'`, `profile: str \| None` | `str` (plantilla, LF) | Los de `engine.context_variables` si `profile` (no `None`) |
| `command_filename(name, kind)` | 31 | `name: str`, `kind: 'cmd' \| 'ps1'` | `str` = `name + '.' + kind` | «Usa un nombre sin extensión: letras, números, guion o guion bajo.» (`:33`). Los de `identifier` («Nombre reservado: {p1}» / «Nombre no válido: {p1}») |
| `checked_folder(engine, value)` | 38 | `engine`, `value: str` (ruta absoluta) | `Path` resuelto | «Selecciona una carpeta con ruta absoluta.» (`:41`). «La pocketool contiene enlaces no admitidos» (`:44`). «Elige una carpeta de trabajo, fuera de las copias y archivos internos de MITO.» (`:47` y `:55`). «La carpeta local debe coincidir con el nombre del paquete.» (`:51`). Los de `identifier` |
| `source_folder(engine, name)` | 59 | `engine`, `name: str` | `Path` | «Este paquete necesita una carpeta de trabajo local para editarlo.» (`:62`). «La carpeta local debe coincidir con el nombre del paquete.» (`:65`). Los de `checked_folder` e `info` |
| `is_repository(folder)` | 70 | `folder: Path` | `bool` (`.git` existe) | nunca |
| `commands(folder)` | 74 | `folder: Path` | `list[str]` (nombres, ordenados sin distinguir mayúsculas) | nunca (devuelve `[]` si no es directorio) |
| `script_path(folder, filename)` | 84 | `folder: Path`, `filename` | `Path` (no comprueba existencia) | «Nombre de comando no válido: {p1}» (`:86`). «La pocketool contiene enlaces no admitidos» (`:89`). Los de `inside` |
| `revision(path)` | 93 | `path: Path` | `str` (SHA-256 hex) o `None` | `OSError` sin capturar |
| `read_script(engine, name, filename)` | 97 | `engine`, `name`, `filename: str` | `tuple[str, str]` `(texto, revisión)` | «El editor admite scripts de hasta 1 MiB.» (`:100`; también si el archivo no existe). «El editor requiere UTF-8. Convierte el archivo o edítalo desde su carpeta.» (`:106`). Los de `source_folder` y `script_path` |
| `atomic_bytes(path, data)` | 110 | `path: Path`, `data: bytes` | `None` | `OSError` de `mkstemp`, `write`, `replace` sin capturar |
| `register(engine, name, folder, description, mode='existing', url='', replace_source=None)` | 122 | ver nota | `str` (nombre normalizado) | Lista completa en la sección 3.9 |
| `create_package(engine, name, description, git=False, url='')` | 186 | `engine`, `name`, `description`, `git: bool`, `url: str` | `str` (nombre) | «Pocketool repetida: {p1}» (`:190`). «La carpeta ya contiene archivos. Usa Comandos si el paquete está registrado o elige otro nombre.» (`:196`). Los de `inside`, `identifier` y `register` |
| `edit_local_copy(engine, name)` | 200 | `engine`, `name: str` | `Path` | «Este paquete necesita una carpeta de trabajo local para editarlo.» (vía `source_folder`, `:206`). «La configuración cambió fuera del diálogo. Ciérralo y vuelve a abrirlo.» (`:215`). «La URL no coincide con origin. Cambia el remoto desde Git.» (`:224`). Los de `clone`, `repository`, `validate_local_tree` y `register` |
| `save_script(engine, package, name, kind, text, original=None, expected=None, expected_folder=None)` | 229 | ver 3.10 | `dict` `{filename, revision, publish_error}` | Lista completa en la sección 3.10 |
| `open_source(engine, name)` | 267 | `engine`, `name: str` | `None` | Los de `source_folder`. `OSError` de `Popen` sin capturar |

Clase `Git` (`pocketool_git.py`) se consume aquí pero no se define en este módulo.

## 2. Formatos de disco

### 2.1 `config.properties`: claves `pocketool.<nombre>`

`register` escribe la clave con `Configuration.save` (`configuration.py:112-…`), que conserva comentarios, líneas en blanco y claves ajenas:

- Paquete creado o adoptado **dentro** de `pocketools/`: `pocketool.<nombre>=pocketools/<nombre>` (línea 179, `local_source`).
- Paquete fuera de `pocketools/`: `pocketool.<nombre>=<ruta absoluta resuelta>` (línea 179).

Ejemplo (adaptado de `test_pocketool_authoring.py:43` y `:136`):

```
pocketool.ceniza=pocketools/ceniza
pocketool.tools=C:\Users\ejemplo\Desktop\tools
```

### 2.2 `<carpeta>/pocketool.json`

Creado por `register` con `write_json` solo si no existe (línea 175): `{"info": "<descripción recortada>"}`, `indent=2`, UTF-8 sin BOM, LF, `\n` final (`storage.py:59-72`). Si ya existe, se conserva el archivo completo, incluidos campos extra (test línea 187-198).

### 2.3 Scripts `.cmd` y `.ps1`

`save_script` escribe el contenido normalizado (`pocketool_authoring.py:234-237`):

- Fin de línea CRLF (`\r\n`) para todo el contenido, incluido el de `.cmd`.
- UTF-8.
- `.ps1`: BOM `EF BB BF` al inicio (línea 237). Motivo del comentario: PowerShell 5.1 lee UTF-8 con BOM.
- Límite: 1 MiB = 1048576 bytes tras la codificación (línea 238).

`read_script` (líneas 101-107):

- Lee bytes. Límite de tamaño de 1 MiB (`st_size`, línea 99).
- Decodifica `utf-8-sig` (quita BOM). Si falla: «El editor requiere UTF-8…».
- Normaliza `\r\n` y `\r` a `\n` en el texto devuelto.
- Revisión = SHA-256 de los bytes **en disco**, incluido BOM.

### 2.4 Fichero temporal de escritura

`atomic_bytes` crea `.mito-XXXX.tmp` en la misma carpeta del script (`mkstemp(dir=path.parent, prefix='.mito-', suffix='.tmp')`, línea 111). Se renombra con `os.replace` y se borra en `finally` si quedó.

### 2.5 Locks

- `pocketool-author.lock` en `core/state/` (línea 146, 174, 208, 240). Lock de autoría. Ver la sección 3.
- `mutation.lock` en `core/state/` (dentro de `Configuration.save`, `configuration.py:114`, y en `edit_local_copy`, línea 213).

Orden global de locks: `pocketool-author.lock` → `mutation.lock`. Nunca al revés.

## 3. Comportamiento detallado

### 3.1 `script_template(engine, kind='cmd', profile=None)` (líneas 15-28)

1. Si `profile is None`: `values = {'MITO_PROFILE': '<profile>', 'MITO_ROOT': str(root), 'MITO_WORKSPACE': str(root/'workspaces'/'<workspace>'), 'HOME': str(root/'home')}`.
2. Si no: `values = engine.context_variables(profile)` (claves de `engine.py:523-536`: `MITO_PROFILE`, `MITO_ROOT`, `MITO_WORKSPACE`, `HOME`, `USERPROFILE`, `APPDATA`, `LOCALAPPDATA`, `TEMP`, `TMP`, `HOMEDRIVE`, `HOMEPATH`).
3. `prefix = '::' if kind == 'cmd' else '# '`. `header = '@echo off\nchcp 65001 >nul\n\n'` para CMD; `'# PowerShell\n\n'` para PS1.
4. `lines = [tr('Valores de referencia; las variables se calculan con el profile al ejecutar.')] + [f'{key}={value}' …] + [tr('Usa %MITO_WORKSPACE% en CMD o $env:MITO_WORKSPACE en PowerShell.')]`.
5. Devuelve `header + '\n'.join(prefix + line for line in lines) + '\n\n'`.

Ejemplo (CMD, sin profile, `root = C:\mito`):

```
@echo off
chcp 65001 >nul

::Valores de referencia; las variables se calculan con el profile al ejecutar.
::MITO_PROFILE=<profile>
::MITO_ROOT=C:\mito
::MITO_WORKSPACE=C:\mito\workspaces\<workspace>
::HOME=C:\mito\home
::Usa %MITO_WORKSPACE% en CMD o $env:MITO_WORKSPACE en PowerShell.

```

La plantilla **no** se escribe en disco: es solo texto de referencia para el editor. Las líneas no son variables: el comando no las lee.

### 3.2 `command_filename(name, kind)` (líneas 31-35)

1. Si `kind not in ('cmd', 'ps1')` o `name` no cumple `[A-Za-z0-9][A-Za-z0-9_-]{0,79}` (fullmatch): «Usa un nombre sin extensión: letras, números, guion o guion bajo.».
2. `identifier(name)`: rechaza nombres reservados de Windows (`CON`, `NUL`, `COM1`…). Su regex ya cubre el resto.
3. Devuelve `name + '.' + kind`. No altera mayúsculas.

Nombres admitidos: `hello`, `Tool-2`, `a_b`. Rechazados: `CON`, `nul`, `COM1`, `../bad`, `two words`, `a.cmd`, `a&b`, `-option`, `` (vacío). (Test línea 187-190.)

### 3.3 `checked_folder(engine, value)` (líneas 38-56)

Valida una carpeta elegida por el usuario antes de usarla como paquete:

1. `folder = Path(value)`. Si no es absoluta: «Selecciona una carpeta con ruta absoluta.» (`:41`).
2. Para cada `parent` en `(folder, *folder.parents)`: si `is_symlink()` o `is_junction()`: «La pocketool contiene enlaces no admitidos» (`:43-44`). Revisa toda la ascendencia, no solo la carpeta.
3. `folder = folder.resolve()`.
4. Si alguna parte de `folder.parts` es `.git` (casefold): «Elige una carpeta de trabajo, fuera de las copias y archivos internos de MITO.» (`:46-47`).
5. `root = engine.root.resolve()`.
6. Si `folder` está dentro de `root/pocketools`:
   - Si `folder.parent != root/'pocketools'`: «La carpeta local debe coincidir con el nombre del paquete.» (`:50-51`). Solo se admite un nivel.
   - `identifier(folder.name)` (`:52`).
7. Si `root` está dentro de `folder` (folder es `root` o un ancestro), o `folder` está dentro de `root/{core, profiles, logs, update, .git}` (`:53-54`): «Elige una carpeta de trabajo, fuera de las copias y archivos internos de MITO.» (`:55`).
8. Devuelve `folder`.

### 3.4 `source_folder(engine, name)` (líneas 59-67)

1. `source = sources(engine.root).get(identifier(name), '')`.
2. Si `source` está vacío o es URL: «Este paquete necesita una carpeta de trabajo local para editarlo.» (`:61-62`).
3. `folder = checked_folder(engine, source_path(engine.root, source))` (`:63`).
4. Si `folder` está dentro de `root/pocketools` y `folder.name.casefold() != identifier(name)`: «La carpeta local debe coincidir con el nombre del paquete.» (`:64-65`).
5. `info(folder)` (valida `pocketool.json`, `pocketools.md`).
6. Devuelve `folder`.

### 3.5 `is_repository(folder)` (líneas 70-71)

`(folder/'.git').exists()`. Comprueba solo la existencia, no que sea un repositorio válido.

### 3.6 `commands(folder)` (líneas 74-81)

1. Si `not folder.is_dir()`: `[]`.
2. Importa `generated_launcher` (`pocketool_execution.py:22`).
3. Entradas **de primer nivel** con sufijo `.cmd` o `.ps1` (sin distinguir mayúsculas), que sean fichero regular, no enlace ni junction, y no sean lanzador generado (`generated_launcher(p)` falso).
4. Devuelve `p.name` ordenados con `key=str.casefold`.

Los archivos de soporte (`support/`, `.py`, `.txt`) no aparecen: son opacos para la lista de comandos.

### 3.7 `script_path(folder, filename)` (líneas 84-90)

1. Si `filename` no es `str`, o está vacío, o `Path(filename).name != filename` (contiene separador), o `Path(filename).suffix.lower()` no es `.cmd`/`.ps1`: «Nombre de comando no válido: {p1}» (`filename` tal cual, `:86`).
2. `path = inside(folder, filename)`.
3. Si `path.is_symlink()` o `is_junction()`: «La pocketool contiene enlaces no admitidos» (`:88-89`).
4. Devuelve `path`. **No** comprueba que exista.

### 3.8 `revision(path)` (líneas 93-94)

`sha256(path.read_bytes()).hexdigest()` si existe; `None` si no.

### 3.9 `register(engine, name, folder, description, mode='existing', url='', replace_source=None)` (líneas 122-183)

Crea o adopta un paquete y lo deja configurado y publicado.

**Validación previa (sin lock):**

1. `name = identifier(name)`.
2. `folder = checked_folder(engine, folder)` (sección 3.3).
3. `live = folder.parent == engine.root/'pocketools'` (`:128`).
4. Si `live and folder.name.casefold() != name`: «La carpeta local debe coincidir con el nombre del paquete.» (`:129-130`).
5. Si `mode not in ('existing', 'new', 'git', 'clone', 'init')`: «Modo de creación no válido.» (`:131-132`).
6. `config = Configuration(engine)`; `configured = sources(engine.root)`.
7. Si `name in configured and configured[name] != replace_source`: «Pocketool repetida: {p1}» (`:136`).
8. Si `replace_source is not None and configured.get(name) != replace_source`: «La configuración cambió fuera del diálogo. Ciérralo y vuelve a abrirlo.» (`:138`).
9. Para cada `(key, value)` de `configured` con `key != name`, `value` no URL, y `source_path(engine.root, value).resolve() == folder`: «Esta carpeta ya pertenece al paquete {p1}.» (`:140-142`). Impide dos paquetes con la misma carpeta. La igualdad de `Path` en Windows no distingue mayúsculas (`PureWindowsPath`); ver D1.
10. `marker = folder/'pocketool.json'`. Si `not marker.exists()` y `not description.strip()` y `mode != 'clone'`: «Introduce una descripción para el paquete.» (`:143-145`).

**Sección crítica** bajo `mutation(engine.root, 'pocketool-author.lock')` (`:146`):

11. `mode == 'clone'`: `clone(engine, url, folder)` (`pocketool_git.py:69`).
12. `mode in ('new', 'git')`: si `folder.exists()`: «La carpeta ya existe. Elige usar una carpeta existente.» (`:150-151`). `folder.mkdir(parents=True)`. Si `mode == 'git'`: `initialize(engine, folder, url)`.
13. Si no (existing, init): si `not folder.is_dir()`: «Selecciona una carpeta existente» (`:155-156`).
14. `mode == 'init' and not is_repository(folder)`: `initialize(engine, folder, url)` (`:157-158`).
15. Si `is_repository(folder)` (`:159-169`):
    - `git = repository(engine, folder)`.
    - Si `url and mode != 'clone'`: `validate_url(url)`. `remotes = git.text(['remote']).splitlines()`. Si `'origin'` existe y su URL (`git remote get-url origin`) no es `url`: «La URL no coincide con origin. Cambia el remoto desde Git.»; si no existe `origin`: `git remote add origin <url>`.
16. Si `marker.exists()`: `info(folder)` (valida y conserva los campos existentes; `description` se ignora, test línea 197). Si no: si `not description.strip()`: «Introduce una descripción para el paquete.» (`:173-174`). Si no, `write_json(marker, {'info': description.strip()})` (`:175`).
17. `values = {k: v for k, v in config.values.items() if not (k.startswith('pocketool.') and identifier(k[10:]) == name)}`. Quita la clave previa del mismo paquete (`:177-178`).
18. `local_source = 'pocketools/' + name if live else str(folder)`. `values['pocketool.' + name] = local_source`. `config.save(values.items())` (`:181`). `Configuration.save` toma `mutation.lock` y falla si `config.properties` cambió desde que se leyó (`configuration.py:114-117`).

**Fuera del lock:**

19. `update(engine, name, log=lambda _: None, expected_source=local_source)` (`:182`). Publica la copia (si el origen no es vivo) y valida `pocketool.json`.
20. Devuelve `name`.

Notas: `register` puede dejar un `pocketool.json` y un `.git` recién creados aunque después falle la validación de `update` (ver D2).

### 3.10 `create_package(engine, name, description, git=False, url='')` (líneas 186-197)

1. `name = identifier(name)`. `folder = inside(engine.root/'pocketools', name)`.
2. Si `name in sources(engine.root)`: «Pocketool repetida: {p1}» (`:190`).
3. `mode = 'git' if git else 'new'`.
4. Si `folder.is_dir() and not any(folder.iterdir())`: `mode = 'init' if git else 'existing'` (reutiliza una carpeta vacía, test línea 60-69).
5. Si no, si `folder.exists()`: «La carpeta ya contiene archivos. Usa Comandos si el paquete está registrado o elige otro nombre.» (`:195-196`).
6. Devuelve `register(engine, name, folder, description, mode, url if git else '')`.

La carpeta resultante es siempre `pocketools/<nombre>` (ruta portable). Test línea 32-48: con `support/helper.py` y `.git/keep` preexistentes, `save_script` + `update` no copian nada (`local_snapshot` parcheado a fallar).

### 3.11 `edit_local_copy(engine, name)` (líneas 200-226)

Convierte un paquete de consumo por URL en copia local editable con historial.

1. `source = sources(engine.root).get(name, '')`. Si no es URL: `return source_folder(engine, name)` (`:205-206`).
2. `folder = checked_folder(engine, engine.root/'pocketools'/name)` (`:207`).
3. Bajo `mutation(engine.root, 'pocketool-author.lock')` (`:208`):
   a. Si `not is_repository(folder)` (`:209`):
      - `tmp = TemporaryDirectory(dir=core/staging, prefix='pocketool-edit-')`. `checkout = tmp/'repo'`.
      - `clone(engine, source, checkout)` (`pocketool_git.py:69-119`). `checkout` no existe, así que el destino es válido.
      - Bajo `mutation(engine.root)` (`:213`):
        - Si `sources(engine.root).get(name) != source`: «La configuración cambió fuera del diálogo. Ciérralo y vuelve a abrirlo.» (`:214-215`).
        - Si `folder.exists()`: `validate_local_tree(folder)` (`:217`). Luego `(checkout/'.git').rename(folder/'.git')` (`:218`). Solo se adjunta `.git`; los archivos locales se conservan y los del checkout se descartan.
        - Si no existe: `validate_local_tree(checkout)` (`:220`); `folder.parent.mkdir(parents=True, exist_ok=True)`; `checkout.rename(folder)` (`:221-222`).
   b. `repository(engine, folder).text(['remote', 'get-url', 'origin']) != source`: «La URL no coincide con origin. Cambia el remoto desde Git.» (`:223-224`).
4. Fuera del lock de autoría: `register(engine, name, folder, '', replace_source=source)` (`:225`). Con `replace_source=source`, la configuración `pocketool.<nombre>=<URL>` pasa a `pocketools/<nombre>`.
5. Devuelve `folder`.

Test línea 97-121: los archivos locales (`hello.cmd` = `echo local changes`, `support.txt` = `keep`) se conservan; `.git/HEAD` = `remote history`; el valor configurado pasa a `pocketools/tools`. Una configuración remota restaurada posteriormente hace fallar `update` con «El paquete contiene un repositorio local. Actualízalo desde Git.».

### 3.12 `read_script(engine, name, filename)` (líneas 97-107)

Ver sección 2.3. Errores: «El editor admite scripts de hasta 1 MiB.» si no es fichero regular o pasa de 1 MiB (ver F1); «El editor requiere UTF-8. Convierte el archivo o edítalo desde su carpeta.» si no es UTF-8.

### 3.13 `atomic_bytes(path, data)` (líneas 110-119)

1. `fd, temporary = mkstemp(dir=path.parent, prefix='.mito-', suffix='.tmp')`.
2. `write(data)`, `flush`, `os.fsync`.
3. `os.replace(temporary, path)`. Atómico en el mismo volumen.
4. `finally`: `Path(temporary).unlink(missing_ok=True)`.

### 3.14 `save_script(engine, package, name, kind, text, original=None, expected=None, expected_folder=None)` (líneas 229-264)

Guarda un script y publica la copia. **Nunca ejecuta** el script: no hay `subprocess` en el camino (test línea 123-136 lo prueba parcheando `subprocess.run`).

1. `filename = command_filename(name, kind)` (`:231`).
2. Si `not text.strip()` o `'\0' in text`: «Introduce el contenido del script, sin caracteres nulos.» (`:232-233`).
3. `normalized = text.replace('\r\n', '\n').replace('\r', '\n')`. `data = normalized.replace('\n', '\r\n').encode('utf-8')` (`:234-235`).
4. Si `kind == 'ps1'`: `data = b'\xef\xbb\xbf' + data` (`:236-237`).
5. Si `len(data) > 1048576`: «El editor admite scripts de hasta 1 MiB.» (`:238-239`).
6. Bajo `mutation(engine.root, 'pocketool-author.lock')` (`:240`):
   a. `configured_source = sources(engine.root).get(identifier(package))`.
   b. `folder = source_folder(engine, package)` (`:242`). Si el paquete es URL, falla aquí con «Este paquete necesita una carpeta de trabajo local para editarlo.».
   c. Si `(expected_folder is not None and folder != expected_folder)` **o** `source_path(engine.root, configured_source).resolve() != folder`: «La configuración cambió fuera del diálogo. Ciérralo y vuelve a abrirlo.» (`:243-244`).
   d. `target = script_path(folder, filename)`. `old = script_path(folder, original) if original else None`.
   e. Si `old` y `revision(old) != expected`: «El script cambió fuera del editor. Vuelve a abrirlo antes de guardar.» (`:246-248`). Control optimista.
   f. `replacing_wrapper = old is not None and old.suffix.lower() == '.ps1' and target == old.with_suffix('.cmd') and target.is_file() and generated_launcher(target)` (`:250`). Permite convertir un `.ps1` en `.cmd` homónimo si el destino es el lanzador generado.
   g. Si `target.exists() and (old is None or target != old) and not replacing_wrapper`: «Ya existe el comando {p1}.» con `filename` (`:251-252`).
   h. Para cada `existing` en `commands(folder)`: si `Path(existing).stem.casefold() == name.casefold()` y (`old is None` o `folder/existing != old`): «Ya existe el comando {p1}.» con `existing` (`:253-255`). Evita colisiones `hello.cmd`/`hello.ps1` y en mayúsculas.
   i. `atomic_bytes(target, data)` (`:256`).
   j. Si `old` y `old != target`: `old.unlink()` (`:257-258`). Renombrado o cambio de tipo.
   k. `result = {'filename': filename, 'revision': sha256(data).hexdigest(), 'publish_error': None}` (`:259`).
7. Fuera del lock:
   `try: update(engine, package, log=lambda _: None, expected_source=configured_source)`. Si `YitoError`, `OSError` o `ValueError`: `result['publish_error'] = str(exc)` (`:260-263`). El archivo guardado **no** se revierte.
8. Devuelve `result`.

Consecuencias:

- Para paquetes **vivos** (`pocketools/<nombre>`), `update` solo ejecuta `prepare_commands` (`pocketool_execution.md` 3.2): crea el `.cmd` generado para un `.ps1` nuevo.
- Para paquetes **externos** locales, `update` copia el árbol validado a `pocketools/<nombre>` (`pocketools.md` 3.11). Si falla (p. ej. bloqueo del antivirus, test línea 165-173), el original guardado y la copia previa se conservan.
- El renombrado de un `.ps1` a `.cmd` (o al revés) borra el archivo antiguo tras escribir el nuevo (`:257-258`). Test línea 71-88: un `.cmd` personalizado que pasa a llamarse `custom.cmd` y luego `moved.ps1` **no** se modifica.

### 3.15 `open_source(engine, name)` (líneas 267-269)

`subprocess.Popen(['explorer.exe', str(source_folder(engine, name))])`. No espera ni devuelve código.

## 4. Invariantes

1. `save_script` nunca ejecuta un comando (ningún `subprocess` en su camino; `update` solo copia y prepara lanzadores).
2. Un script existente nunca se sobrescribe sin que su revisión coincida con la del editor (`expected`). Un cambio externo produce «El script cambió fuera del editor…».
3. No hay colisiones de comandos: `hello.cmd` y `HELLO.ps1` no pueden coexistir (test línea 138-148).
4. Toda ruta de paquete pasa por `checked_folder`: rechaza enlaces, junctions, `.git`, la raíz de MITO y `core/profiles/logs/update`. Un paquete nunca puede apuntar a los archivos internos de MITO.
5. Un paquete local (no vivo) no puede tener dos entradas de configuración con la misma carpeta (`register`, línea 140-142; test línea 187-200).
6. `edit_local_copy` conserva todos los archivos locales y solo adjunta `.git` (test línea 97-121).
7. Los archivos de soporte de un paquete se conservan en cada guardado y publicación (test línea 32-46, 123-135).
8. Un `.cmd` personalizado con el mismo nombre que un lanzador generado nunca se borra ni se sobrescribe (test línea 150-163 y 71-88).
9. Los cambios de configuración externos a la sesión del diálogo se detectan y se rechazan (`expected_source`, `expected_folder`).
10. Un fallo de publicación no pierde el script guardado (test línea 165-173).

## 5. Casos límite y errores

- Carpeta vacía existente: se reutiliza (`create_package`, test línea 60-69).
- Carpeta con archivos, sin registrar: «La carpeta ya contiene archivos…» (`create_package`).
- Carpeta absoluta que es junction hacia otra: rechazada en `checked_folder` (test línea 202-212).
- Carpeta fuera de la instancia que queda **dentro** de `pocketools/` con otro nombre: rechazada (`checked_folder`, línea 50-51).
- Mover la instancia de MITO: los paquetes vivos siguen funcionando porque su configuración es relativa (`pocketools/<nombre>`). Test línea 50-58: rutas como `pocketools/other`, `pocketools/../core` o `relative-folder` fallan en `sources`.
- Paquete con `pocketool.json` pero sin descripción en el diálogo: se conserva el marcador tal cual (`register`, línea 170-171).
- Descripción vacía en un paquete nuevo: «Introduce una descripción para el paquete.» (`register`, línea 144-145 y 173-174).
- Remoto vacío o sin `pocketool.json` en `mode='clone'`: ver D2.
- Script de 1 MiB exacto: se acepta (`len(data) > 1048576` falla solo si es mayor).
- Texto con `\0`: rechazado antes de tocar disco.
- Nombre de comando `CON`: rechazado como reservado (`identifier`).

## 6. Casos de test del original

Clase `AuthoringTests` de `core/tests/test_pocketool_authoring.py` (líneas 21-27 de `setUp`: `Engine(base/'mito')`, `folder = base/'source'`; `create()` en línea 29-30 llama a `register(engine, 'tools', folder, 'My tools', 'new')`).

| Test | Línea | Qué comprueba | Datos de entrada | Salida esperada |
|---|---|---|---|---|
| `test_create_live_folder_preserves_git_and_support_files_without_copying` | 32 | Un paquete vivo no se copia y conserva `.git` y soporte; no se admite duplicado | `local_snapshot` parcheado a `AssertionError`. `create_package(engine,'ceniza','My commands')`; se crean `.git/keep` = `repository data` y `support/helper.py` = `print("test")`; `save_script('ceniza','hello','cmd','echo hello')`; `update(engine,'ceniza')` | `publish_error` es `None`. `sources['ceniza'] == 'pocketools/ceniza'`. `source_folder == folder`. `.git/keep` = `repository data`. `support/helper.py` existe. `create_package('ceniza','Duplicate')` lanza `YitoError` |
| `test_live_source_remains_portable_after_moving_mito` | 50 | La configuración `pocketools/<nombre>` sigue siendo válida tras mover MITO; valores inválidos se rechazan | `create_package('ceniza','Portable')`; `copytree(root, base/'moved-mito')`. Luego `pocketool.ceniza` = `pocketools/other`, `pocketools/../core`, `relative-folder` | `Engine(moved).source_folder('ceniza') == moved/pocketools/ceniza`. Para cada valor inválido `sources(moved)` lanza `YitoError` |
| `test_create_reuses_only_empty_unregistered_folders` | 60 | Una carpeta vacía se reutiliza; una con archivos no se adopta | `pocketools/ceniza` vacía → `create_package('ceniza','Empty folder')`. `pocketools/other/keep.txt` = `existing data` → `create_package('other','Not empty')` | Primera llamada sin error. Segunda lanza `YitoError`. `keep.txt` = `existing data` |
| `test_live_powershell_edit_rename_and_change_type_clean_only_generated_wrappers` | 71 | Renombrar, cambiar tipo y editar `.ps1` gestiona solo los lanzadores generados | `create_package('tools','Live scripts')`. `save_script('tools','hello','ps1','Write-Host first')`; `…'Write-Host second'` (`hello.ps1`); `…'Write-Host renamed'` a `renamed.ps1`; `…'echo cmd'` (`cmd`, `renamed.ps1`); `…'Write-Host custom'` (`custom.ps1`); se añade `rem User modification` a `custom.cmd`; `…'Write-Host moved'` (`moved.ps1` desde `custom.ps1`) | `commands == ['hello.ps1']` tras el primero. Tras renombrar: `hello.cmd` no existe; `generated_launcher(renamed.cmd)` verdadero. Tras cambiar a cmd: `renamed.ps1` no existe; `renamed.cmd` = `echo cmd`. `custom.cmd` tras moverse = bytes originales (con la modificación) |
| `test_edit_remote_copy_keeps_local_files_and_attaches_history` | 97 | Editar una copia de un remoto conserva archivos locales y adjunta el historial remoto; una configuración antigua no lo sobrescribe | Configuración `pocketool.tools=https://example.invalid/tools.git`; `pocketools/tools/` con `pocketool.json` (`My installed tools`), `hello.cmd` = `echo local changes`, `support.txt` = `keep`. `vcs.clone` parcheado: crea `.git/HEAD` = `remote history` y `hello.cmd` = `echo remote version`. `vcs.repository` parcheado: `remote` → `origin`, `get-url` → la URL | `edit_local_copy` sin error. `hello.cmd` = `echo local changes`. `support.txt` = `keep`. `.git/HEAD` = `remote history`. `sources['tools'] == 'pocketools/tools'`. Con config de nuevo a la URL, `update` lanza `YitoError` con regex `repositorio local`. `hello.cmd` sigue igual |
| `test_create_edit_and_publish_preserve_support_files_and_never_execute` | 123 | Guardar y publicar no ejecuta comandos; el soporte se copia; la configuración sigue siendo la ruta absoluta | `create()`; `source/support/task.py` = `raise RuntimeError("do not execute")`. `subprocess.run` parcheado para fallar. `save_script('tools','hello','cmd','@echo off\necho first\n')`; `read_script('tools','hello.cmd')`; `save_script(…,'@echo off\necho second\n','hello.cmd', revision)` | `read_script` devuelve `'@echo off\necho first\n'` y la revisión del primer guardado. Tras el segundo: `pocketools/tools/hello.cmd` contiene `second`; `pocketools/tools/support/task.py` bytes = origen; `sources['tools'] == str(folder)` |
| `test_external_edit_conflict_and_no_silent_overwrite` | 138 | Un cambio externo se detecta; nombres que colisionan se rechazan | `create()`; `save_script('hello','cmd','echo original')`; `source/hello.cmd` = `echo external` (externo); `save_script` con `original='hello.cmd'` y la revisión anterior; luego `save_script('HELLO','cmd',…)` y `save_script('hello','ps1',…)` | Primero: `YitoError` con regex `fuera del editor`. `hello.cmd` = `echo external`. `HELLO` con `cmd`: `YitoError` (ya existe). `hello` con `ps1`: `YitoError` (ya existe `hello.cmd`) |
| `test_rename_type_and_powershell_launcher_are_derived_only` | 150 | Renombrar y cambiar a PS1 deja el BOM y el lanzador derivado; un lanzador personalizado se conserva | `create()`; `save_script('hello','cmd','echo test')`; `save_script('renamed','ps1','Write-Host "áéí"\n','hello.cmd', revision)`; luego `source/renamed.cmd` = `echo custom wrapper` y `update` | Sin `hello.cmd` ni `renamed.cmd` en el origen. `renamed.ps1` empieza por `EF BB BF`. En `pocketools/tools`: no `hello.cmd`; `renamed.cmd` contiene `%~dp0renamed.ps1` y `%*`. Tras el update: `pocketools/tools/renamed.cmd` = `echo custom wrapper` |
| `test_failed_publication_keeps_saved_source_and_previous_install` | 165 | Un fallo de publicación conserva el origen guardado y la copia anterior | `create()`; `save_script('hello','cmd','echo old')`; `read_script` para la revisión; `author.update` parcheado a `YitoError('locked')`; `save_script(…,'echo new','hello.cmd', revision)` | `publish_error == 'locked'`. `source/hello.cmd` = `echo new`. `pocketools/tools/hello.cmd` = `echo old` |
| `test_reconfigured_source_does_not_receive_a_stale_editor_save` | 175 | Un guardado con una carpeta antigua o un origen cambiado se rechaza | `create()`; `alternative/pocketool.json` (`Alternative`); `pocketool.tools` = `alternative`. `save_script(…,'echo wrong source', expected_folder=folder)`; luego `update(engine,'tools', expected_source=str(folder))` | Ambos lanzan `YitoError` con regex `configuración cambió`. `alternative/hello.cmd` no existe |
| `test_names_reserved_paths_and_existing_metadata` | 187 | Nombres inválidos y reservados se rechazan; rutas raíz, internas o con `.git` se rechazan; `pocketool.json` existente se conserva; no se adopta dos veces la misma carpeta | Nombres: `CON`, `nul`, `COM1`, `../bad`, `two words`, `a.cmd`, `a&b`, `-option`, `` con `command_filename(name,'cmd')`. Carpetas: `engine.root`, `root/pocketools/unsafe`, `root/core/source`, `base/.git/source` con `register('invalid',…,'Bad','new')`. Luego `source/pocketool.json` = `{info: Preserved, extra: [keep]}` y `register('tools', source, 'Replacement', 'existing')`; `register('other', source, 'Duplicate', 'existing')` | Todos los nombres lanzan `YitoError`. Todas las carpetas lanzan `YitoError`. `pocketool.json` sin cambios. El segundo `register` lanza `YitoError` |
| `test_linked_sources_and_scripts_are_rejected` | 202 | Una junction como carpeta de paquete se rechaza | `create()`; `base/linked` como junction (`mklink /J`) a `source`. `register('linked', link, 'Bad', 'existing')` | `YitoError` con regex `enlaces`. La junction se elimina en `finally` |

## 7. Dependencias

- `pocketool_git.py`: `clone`, `initialize`, `repository`, `Git` (consumidos; `git_executable` importado a nivel de módulo, línea 11).
- `pocketool_execution.py`: `generated_launcher` (importación diferida en `commands` línea 78 y `save_script` línea 249), `prepare_commands` vía `update`.
- `pocketools.py`: `sources`, `update`, `info`, `source_path`, `validate_local_tree`, `git_executable` (importado a nivel de módulo, línea 11).
- `configuration.py`: `Configuration` (importación diferida en `register`, línea 124).
- `network.py`: `proxy_environment`, `validate_url`.
- `storage.py`: `YitoError`, `identifier`, `inside`, `mutation`, `portable_path`, `write_json`, `read_json`.
- `i18n.py`: `tr`.
- `engine.py`: `Engine.root`, `Engine.initialize`, `Engine.context_variables` (523).
- Stdlib: `hashlib`, `os`, `subprocess` (`open_source`), `tempfile`, `time` (no usado en este módulo), `pathlib`, `re`.

## Notas para Rust

- Crate: `mito-engine::pocketool_authoring`. Depende de `mito-engine::pocketools`, `mito-engine::pocketool_git`, `mito-engine::pocketool_execution` y `mito-core` (storage, identifier, mutation). Sin dependencias hacia arriba.
- `script_template` y `open_source` son funciones de UI o host (`pocketool_editor_ui.py`, `explorer.exe`): en Rust, `open_source` va a `mito-tui` o al crate del host (`mito-win` para abrir el explorador con `ShellExecute`, sin `unsafe` fuera de `mito-win`).
- Locks: `pocketool-author.lock` con fallo inmediato. Orden: `pocketool-author.lock` → `mutation.lock`. Documentar en el módulo.
- Ficheros: UTF-8 con CRLF, BOM solo en `.ps1`. Para el hash de revisión, usar los bytes en disco (incluido BOM), como el original.
- `atomic_bytes`: `tempfile::NamedTempFile::new_in(parent)` + `persist` (reemplazo atómico) con `sync_all`. Prefijo `.mito-` y sufijo `.tmp` para que la lista de archivos del paquete los ignore.
- `checked_folder`: canonicalizar con `dunce` o `std::fs::canonicalize` sin prefijo `\\?\` en las comparaciones. Detectar junctions con `mito-win` (`FILE_ATTRIBUTE_REPARSE_POINT`); no basta `is_symlink`.
- Errores: `thiserror` con las cadenas de la sección 1. El diálogo espera exactamente esos textos.
- `save_script`: `publish_error` es un campo de resultado, no un error, igual que en el original. Solo se captura lo esperado (`YitoError`, `io::Error`, `ValueError`→ ver F2).
- `register` y `Configuration.save` son llamadas separadas: en Rust, una transacción sobre `config.properties` con la misma revisión previa.

- Accesos directos y lanzamiento: no pertenecen a este módulo. Los accesos apuntan a `core\bin\mitow.exe` (ADR 0013, no `pythonw.exe`); persistencia de accesos e iconos en `mito-desktop::shortcuts` (F8) y Job Object en `mito-win::jobs` (F8). Ver `pocketool_execution.md`.

## Dudas

- D1. La igualdad de `Path` en Windows no distingue mayúsculas, así que `C:\Tools` y `c:\tools` se consideran la misma carpeta en `register` (`:140-142`). ¿El port debe usar la misma regla (comparación sin mayúsculas en Windows) y documentarla?
- D2. En `register` con `mode='clone'`, si el remoto no tiene `pocketool.json` (`:170-175`): si el diálogo pasa descripción, se escribe un `pocketool.json` local que no está en el remoto; si no la pasa, falla con «Introduce una descripción para el paquete.» después de clonar y la carpeta con `.git` queda sin configurar. ¿Qué comportamiento debe tener el port?
- D3. `commands(folder)` lista `.ps1` cuyo nombre no pasa `command_filename` (p. ej. `a&b.ps1`), aunque `prepare_commands` no les genera lanzador y `save_script` no los permite crear. ¿Deben aparecer en el editor?
- D4. `save_script` con `original` y `expected=None` produce «El script cambió fuera del editor…» (revisión `None` ≠ revisión real). ¿Es el mensaje esperado para ese caso o debe ser un error de uso?
- D5. `save_script` no comprueba que `text` no sea demasiado largo en caracteres antes de codificar; el límite es de bytes tras codificar (`:238`). ¿Confirmar que el límite es de bytes en el port?
- D6. `script_template` escribe rutas absolutas del host en comentarios. ¿Debe la plantilla de Rust usar `<root>` como marcador para no exponer rutas en copias compartidas?

## Posibles fallos del original

- F1. `read_script` devuelve «El editor admite scripts de hasta 1 MiB.» también cuando el archivo no existe (`pocketool_authoring.py:99-100`). El mensaje es engañoso: el usuario no sabe que el archivo falta.
- F2. `save_script` solo convierte `YitoError`, `OSError` y `ValueError` en `publish_error` (`:262`). Cualquier otra excepción de `update` (p. ej. `AttributeError`) se propaga **después** de haber escrito el archivo, sin devolver el `revision` nuevo: el editor no sabe si el guardado tuvo éxito.
- F3. `save_script` escribe el archivo nuevo (`:256`) y luego borra el antiguo (`:257-258`) sin transacción. Si `old.unlink()` falla (archivo abierto en el editor de Windows), quedan dos archivos con el mismo stem y `commands()` los lista ambos. No hay rollback.
- F4. `edit_local_copy` renombra `checkout` a `folder` (`:222`) después de validar `checkout` (`:220`). Si `folder` aparece entre medias (otro proceso), el `rename` falla con un `OSError` sin mensaje propio.
- F5. `open_source` no comprueba que `source_folder` apunte a una carpeta existente antes de lanzar `explorer.exe`: `checked_folder` no exige existencia, así que se abre una carpeta inexistente y Explorer muestra un error genérico.
