# pocketools.py → mito-engine::pocketools

Origen: `core/app/mito/pocketools.py` (194 líneas), `core/tests/test_pocketools.py` (4 tests).
Módulos hermanos (contratos aparte): `pocketool_execution.md`, `pocketool_git.md`, `pocketool_authoring.md`. La UI (`pocketool_editor_ui.py`, `pocketools_ui.py`) no está aquí.

Convención: `pocketools.py:NN` es la línea del original. Las citas a tests usan `test_pocketools.py:NN`. Los mensajes entre comillas son literales en español que pasan por `tr()` (`i18n.py`); `{p1}` es el único parámetro.

## Responsabilidad

Gestionar las fuentes compartidas de paquetes de scripts («pocketools»): leer `pocketool.<nombre>` de `config.properties`, validar cada origen (URL Git HTTP/HTTPS, carpeta local absoluta o la ruta portable `pocketools/<nombre>`), obtener una copia validada en `pocketools/<nombre>` bajo lock, y devolver las raíces de esos paquetes para el `PATH` de todos los profiles. No ejecuta ningún script ni hook.

## 1. API pública del original

| Función | Línea | Entradas | Salida | Errores (mensaje exacto) |
|---|---|---|---|---|
| `validate_source(source)` | 15 | `source: str` | `source` sin cambios | `validate_url`: «Configura una URL HTTP/HTTPS sin credenciales» (`network.py:50`). `identifier`: «Nombre no válido: {p1}» o «Nombre reservado: {p1}» (`storage.py:16-22`). Ninguno de los anteriores: «Pocketool: usa una URL Git HTTP/HTTPS o una carpeta local absoluta» (`pocketools.py:21`) |
| `source_path(root, source)` | 25 | `root: Path`, `source: str` | `Path` | Los de `validate_source`. Si es URL: «Este paquete necesita una carpeta de trabajo local para editarlo.» (`pocketools.py:29`). `inside`: «Ruta fuera de su raíz: {p1}» (`storage.py:43`) |
| `is_live_source(root, name, source)` | 33 | `root`, `name`, `source` | `bool` | Los de `source_path` (solo si el origen no es URL) |
| `sources(root)` | 38 | `root: Path` | `dict[str, str]` nombre → origen | «Pocketool repetida: {p1}» (`pocketools.py:44`, `{p1}` = nombre en minúsculas). «La carpeta local debe coincidir con el nombre del paquete.» (`pocketools.py:48`). Los de `validate_source` y `identifier` sobre la clave. Errores de `properties` (`UnicodeDecodeError`, `OSError`) sin capturar |
| `info(folder)` | 52 | `folder: Path` | `str` (`info` recortado) | «Falta un pocketool.json válido en la raíz del paquete» (`pocketools.py:55`). «pocketool.json no contiene JSON válido» (`pocketools.py:59`). «pocketool.json requiere un campo info de texto no vacío» (`pocketools.py:61`) |
| `paths(root)` | 65 | `root: Path` | `list[str]` (carpetas instaladas válidas) | Propaga los de `sources` (no captura nada más). Paquetes con `info` inválido u omitidos se descartan en silencio |
| `git_executable(engine)` | 79 | `engine: Engine` | `str` (ruta a `git.exe`) | «Se necesita Git para sincronizar repositorios remotos. Instálalo en MITO o en el host.» (`pocketools.py:93`). Los de `inside` (sin capturar, ver Posibles fallos F2) |
| `git_snapshot(engine, source, stage, payload)` | 96 | `engine`, `source: str` (URL), `stage: Path`, `payload: Path` (no debe existir) | `None` | «Git agotó el tiempo de sincronización» (`pocketools.py:114`). «Git: {stderr}» con los últimos 3000 caracteres (`pocketools.py:116`). Los de `extract_zip` (`transfer.py:380`) |
| `validate_local_tree(source)` | 125 | `source: str \| Path` | `None` | `info`. «La pocketool contiene enlaces no admitidos» (`pocketools.py:134`). Los de `inside` (`Ruta no portable`, `Ruta reservada`) |
| `local_snapshot(source, payload)` | 138 | `source`, `payload: Path` (no debe existir) | `None` | «La carpeta de origen no puede contener el staging de MITO» (`pocketools.py:141`). Los de `validate_local_tree`. `OSError` de `copytree` sin capturar |
| `update(engine, name, log=print, *, expected_source=None)` | 146 | `engine`, `name: str`, `log: callable`, `expected_source: str \| None` | `str` (descripción de `pocketool.json`) | «Pocketool no configurada: {p1}» (`pocketools.py:152`). «La configuración cambió fuera del diálogo. Ciérralo y vuelve a abrirlo.» (`pocketools.py:154`). «La carpeta de destino no puede ser un enlace» (`pocketools.py:157`). «El paquete contiene un repositorio local. Actualízalo desde Git.» (`pocketools.py:165`). «Aviso: quedan archivos antiguos bloqueados en {p1}» solo es log (`pocketools.py:192`). «Otra instancia está modificando MITO. Espera a que termine.» (`storage.py:100`, lock ocupado) |

Constantes: ninguna propia. Usa `tr`, `identifier`, `inside`, `mutation`, `read_json` de `storage.py`.

## 2. Formatos de disco

### 2.1 `config.properties` (fuente de verdad)

Claves `pocketool.<nombre>` validadas en `configuration.py:93-103`. Ejemplo tomado de `spec/USAGE.md:409-410` y `MANUAL.md:458-459`:

```
pocketool.ciges=https://servidor.example/ciges.git
pocketool.example=C:/pocketool-example
pocketool.local=pocketools/local
```

El valor `pocketools/<nombre>` solo es válido si `<nombre>` coincide exactamente con la clave en minúsculas (`pocketools.py:46-48`).

### 2.2 `pocketools/<nombre>/pocketool.json`

Marcador de formato, único requisito del paquete (`pocketools.py:52-62`). Límite de tamaño: 65536 bytes según `st_size` (`pocketools.py:54`). No se permite que sea enlace. Lectura con `utf-8-sig` (`storage.py:55-56`). Ejemplo (test `test_pocketools.py:23`):

```json
{
  "info": "Corporate tools"
}
```

Escritura (solo en `pocketool_authoring.py`, no aquí) con `write_json`: `indent=2`, `ensure_ascii=False`, LF, un `\n` final, UTF-8 sin BOM (`storage.py:59-72`).

### 2.3 `pocketools/<nombre>/` (copia instalada)

Árbol sincronizado desde el origen. No contiene `.git` (`pocketools.py:143`, `test_pocketools.py:30-36`). Conserva subcarpetas (`support/data.txt`, test línea 37). Es lo que entra en `PATH` (`engine.py:559-560`, `pocketools.py:65-76`).

### 2.4 Ficheros temporales y de lock

- Staging: `core/staging/pocketool-XXXX/` con `payload/` (nueva copia) y `previous/` (copia retirada), creado por `tempfile.TemporaryDirectory(dir=core/staging, prefix='pocketool-', ignore_cleanup_errors=True)` (`pocketools.py:166`). Dentro: `repository/`, `snapshot.zip`, `empty-template/` (subcarpetas del flujo Git, ver 3.7).
- Lock: `core/state/mutation.lock` (`mutation(engine.root)` por defecto, `storage.py:74`). `update()` lo toma para todo su cuerpo (`pocketools.py:148`). Es un lock de SO no reentrante: en Windows, `msvcrt.locking(LK_NBLCK)` sobre el byte 0 (`storage.py:96`).

## 3. Comportamiento detallado

### 3.1 `validate_source(source)` (líneas 15-22)

1. Si empieza por `http://` o `https://` (minúsculas exactas): `validate_url(source)`. Rechaza credenciales, esquema distinto o host vacío (`network.py:46-50`).
2. Si no, si cumple `pocketools/[A-Za-z0-9][A-Za-z0-9_.-]{0,79}` (`pocketools.py:18`): `identifier(<parte tras la barra>)` (valida el nombre; devuelve el valor sin modificar, no lo pasa a minúsculas).
3. Si no, si `Path(source).is_absolute()` es falso: error «Pocketool: usa una URL Git HTTP/HTTPS o una carpeta local absoluta».
4. Devuelve `source` sin cambios.

Notas: la comprobación de esquema es sensible a mayúsculas. `HTTPS://…` no se reconoce como URL y cae en el paso 3.

### 3.2 `source_path(root, source)` (líneas 25-30)

1. `validate_source(source)`.
2. Si es URL: error «Este paquete necesita una carpeta de trabajo local para editarlo.».
3. Si no es absoluta: `inside(root, source)` (p. ej. `root/pocketools/local`). Si es absoluta: `Path(source)` sin resolver.

### 3.3 `is_live_source(root, name, source)` (líneas 33-35)

Devuelve `False` si el origen es URL (cortocircuito). Si no, compara `source_path(root, source).resolve()` con `inside(root/'pocketools', identifier(name)).resolve()`. Es verdadero cuando el origen apunta ya a la carpeta instalada del propio paquete (`pocketools/<nombre>`): en ese caso no hay copia.

### 3.4 `sources(root)` (líneas 38-49)

1. Para cada `(key, value)` de `properties(root)` (`network.py:18-27`, orden de inserción) con `key.startswith('pocketool.')` (minúsculas exactas):
2. `name = identifier(key[len('pocketool.'):])` (lo pasa a minúsculas; rechaza nombres inválidos y reservados).
3. Si `name` ya está en el resultado: «Pocketool repetida: {p1}» con `name` en minúsculas. Ejemplo: `pocketool.X=…` seguido de `pocketool.x=…` (`test_pocketools.py:67`).
4. `result[name] = validate_source(value)`.
5. Si `value` no es URL y no es absoluta y `value != 'pocketools/' + name`: «La carpeta local debe coincidir con el nombre del paquete.».
6. Devuelve `result`.

Las claves cuyo nombre no empieza por `pocketool.` (`pocketool..`, `pocketools.`) se ignoran sin error. Una clave `pocketool.` vacía lanza «Nombre no válido: ''».

### 3.5 `info(folder)` (líneas 52-62)

1. `marker = folder/'pocketool.json'`. Si no es fichero regular, es enlace o `st_size > 65536`: «Falta un pocketool.json válido en la raíz del paquete» (línea 55).
2. `read_json(marker)` (`utf-8-sig`, `json.loads`). `OSError` o `ValueError` (incluye JSON mal formado y UTF-8 inválido): «pocketool.json no contiene JSON válido».
3. Si `data` no es `dict`, o `data.get('info')` no es `str`, o `info.strip()` está vacío: «pocketool.json requiere un campo info de texto no vacío». Ejemplos que fallan: `{}`, `{"info": 42}`, `{"info": " "}`, `[]` (`test_pocketools.py:54`).
4. Devuelve `data['info'].strip()`. Campos extra se ignoran aquí (`extra` se conserva al guardar, ver `pocketool_authoring.md`).

### 3.6 `paths(root)` (líneas 65-76)

Para cada `name` en `sources(root)` (orden de inserción):

1. `folder = inside(root/'pocketools', name)`.
2. Si `folder` es enlace o junction: se omite (línea 70-71).
3. Si `info(folder)` falla con `YitoError` u `OSError`: se omite (línea 72-74).
4. Añade `str(folder)`.

Un origen configurado con copia ausente (p. ej. recién añadido sin actualizar) no aparece en el resultado. El resultado incluye orígenes URL, locales absolutos y `pocketools/<nombre>` por igual, porque todos apuntan a la copia instalada.

Errores de `sources` (p. ej. clave repetida) se propagan y rompen `Engine._environment` (`engine.py:559-560`). Ver Posibles fallos F1.

### 3.7 `git_executable(engine)` (líneas 79-93)

1. `shutil.which('git.exe')`. Si existe, devuelve esa ruta.
2. Si no: para cada `record` de `engine.installed().values()` (`engine.py:139`): `manifest = effective(record['manifest'])`, `payload = inside(engine.root, record['path'])`.
3. Candidatos, en este orden: (a) `inside(payload, path)` para cada `(path, alias, _)` de `engine.bins(manifest)` (`engine.py:443`) con `alias.lower() == 'git'`; (b) `inside(payload, path)/'git.exe'` para cada `path` de `array(manifest.get('env_add_path'))` (`catalog.py`, ver `catalog.md`).
4. Devuelve el primer candidato con `is_file()` y sufijo `.exe` (sin distinguir mayúsculas).
5. Si ninguno: el error de Git (línea 93).

El resolutor se llama también desde `pocketool_git.Git.__init__` (`pocketool_git.py:25`) y para cada operación de autoría.

### 3.8 `git_snapshot(engine, source, stage, payload)` (líneas 96-122)

Entorno del subproceso (líneas 98-101):

- Base: `proxy_environment(engine.root, dict(os.environ))` (`network.py:30-43`): las claves de proxy de `config.properties` (`http_proxy`, `https_proxy`, `no_proxy`) sustituyen a las del entorno; valores vacíos suprimen el proxy heredado.
- Añade `GIT_TERMINAL_PROMPT=0` y `GCM_INTERACTIVE=Never` (línea 99). Sin prompts de credenciales.
- Quita `GIT_DIR`, `GIT_WORK_TREE`, `GIT_INDEX_FILE` (líneas 100-101). No quita otras variables `GIT_*` (ver F3).

Carpetas: `empty = stage/'empty-template'` (creada con `mkdir()` sin `parents`, línea 103; falla si existe), `repository = stage/'repository'`, `archive = stage/'snapshot.zip'`.

Función interna `run(arguments)` (líneas 107-116). Ejecuta:

```
[executable, '-c', 'core.hooksPath=<stage>/empty-template', *arguments]
```

con `env=environment`, `cwd=stage`, `capture_output=True`, `text=True`, `encoding='utf-8'`, `errors='replace'`, `timeout=180` (segundos, por llamada), `creationflags=CREATE_NO_WINDOW`.

- `TimeoutExpired`: «Git agotó el tiempo de sincronización».
- `returncode != 0`: «Git: » + `stderr.strip()[-3000:]`.

Llamadas, en orden:

1. Clone superficial sin checkout (línea 119-120):
   `clone --depth=1 --single-branch --no-checkout --no-recurse-submodules --template=<stage>/empty-template -- <source> <stage>/repository`
   `--template=` vacío evita plantillas con hooks. `--` separa la URL de las opciones.
2. Exportación (línea 121):
   `-C <stage>/repository archive --format=zip --output=<stage>/snapshot.zip HEAD`
3. `extract_zip(archive, payload)` (línea 122, `transfer.py:380-…`). `payload` lo crea `extract_zip`.

Consecuencias: el árbol no tiene checkout, por lo que los atributos del repositorio no disparan filtros smudge (comentario línea 118). No se ejecuta ningún hook (`core.hooksPath` apunta a una carpeta vacía). No hay submódulos.

Límites: el número de entradas del zip (150000) y el tamaño expandido (`MAX_EXPANDED`) los impone `extract_zip`. Git no tiene límite propio de historial, ya que el clone es `--depth=1`. Los tests (`test_pocketools.py:94-101`) parchean `subprocess.run` y devuelven éxito sin ejecutar Git real.

### 3.9 `validate_local_tree(source)` (líneas 125-135)

1. `source = Path(source).resolve()`; `info(source)`.
2. `os.walk(source, followlinks=False)` (línea 129). En cada directorio se quita de `directories` cualquier entrada llamada `.git` (línea 130), así que no se desciende en ningún `.git` a ninguna profundidad.
3. Para cada nombre de `directories + files`: `path = Path(current)/name`. Si `path.is_symlink() or path.is_junction()`: «La pocketool contiene enlaces no admitidos» (línea 134).
4. `inside(source, path.relative_to(source).as_posix())`: valida la ruta como portable (`storage.py:24-32`).

### 3.10 `local_snapshot(source, payload)` (líneas 138-143)

1. `source = Path(source).resolve()`.
2. Si `payload.resolve()` está dentro de `source`: «La carpeta de origen no puede contener el staging de MITO» (línea 140). Evita copiarse a sí misma.
3. `validate_local_tree(source)`.
4. `shutil.copytree(source, payload, ignore=shutil.ignore_patterns('.git'))`. `ignore_patterns` aplica a todos los niveles, igual que la validación.

### 3.11 `update(engine, name, log=print, *, expected_source=None)` (líneas 146-194)

Todo el cuerpo bajo `mutation(engine.root)` (línea 148).

1. `name = identifier(name)`. `engine.initialize()` (línea 149).
2. `configured = sources(engine.root)`. Si `name` no está: «Pocketool no configurada: {p1}» (línea 152).
3. Si `expected_source` no es `None` y `configured[name] != expected_source`: «La configuración cambió fuera del diálogo. Ciérralo y vuelve a abrirlo.» (línea 154). Es el control optimista del diálogo.
4. `destination = inside(engine.root/'pocketools', name)`. Si es enlace o junction: «La carpeta de destino no puede ser un enlace» (línea 157).
5. Rama **local viva** (`is_live_source`, línea 159): `validate_local_tree(destination)`, `prepare_commands(destination)` (`pocketool_execution.md`), y `return info(destination)`. No hay copia ni `.git` check: la carpeta de trabajo es la propia fuente.
6. Rama **snapshot**:
   a. Si `destination/'.git'` existe: «El paquete contiene un repositorio local. Actualízalo desde Git.» (línea 165). Protege un repositorio de autoría de ser reemplazado.
   b. Crea staging (`core/staging`, prefijo `pocketool-`).
   c. `log('Sincronizando pocketool {p1}…')`.
   d. Si el origen es URL: `git_snapshot(engine, source, stage, payload)`. Si no: `local_snapshot(source_path(engine.root, source), payload)`.
   e. `description = info(payload)` (valida el nuevo payload antes de tocar nada). `prepare_commands(payload)`.
   f. `destination.parent.mkdir(parents=True, exist_ok=True)`.
   g. `backup = stage/'previous'`. Si `destination` existe: `destination.rename(backup)`.
   h. `payload.rename(destination)`. Si `OSError`: si `backup` existe, `backup.rename(destination)` (restaura); luego se relanza.
   i. Si `backup` existe: `shutil.rmtree(backup)`. Si `OSError`: `log('Aviso: quedan archivos antiguos bloqueados en {p1}')` (línea 192; `{p1}` = ruta de backup). No es error.
   j. `log('Pocketool {p1} actualizada. Disponible al abrir un nuevo entorno.')`. `return description`.

Efecto: la copia anterior sigue intacta hasta que el nuevo payload está validado (`info`, `prepare_commands`). Un fallo de Git o de validación no toca el destino (test `test_pocketools.py:52-62`).

Actualizar sustituye cualquier edición local de una copia de snapshot (comentario de `ARCHITECTURE.md:171-176`) y borra archivos retirados del origen (`test_pocketools.py:43-47`).

## 4. Invariantes

1. Ningún paso ejecuta scripts ni hooks. El único subproceso es `git` con `core.hooksPath` apuntando a una carpeta vacía, y solo para clonar y exportar.
2. El destino anterior no se toca hasta que `payload` pasó `info` y `prepare_commands`.
3. No se siguen enlaces ni junctions, en validación ni en copia (`followlinks=False`, `is_symlink`, `is_junction`).
4. `.git` nunca se copia: `ignore_patterns('.git')` en copia local y `git archive` en snapshots remotos.
5. Una copia de snapshot que contiene `.git` no se reemplaza (línea 164). Protege repositorios de autoría.
6. Solo las raíces de paquetes con `info` válido entran en `PATH`, y sin subcarpetas (`test_pocketools.py:41-42`).
7. Quitar `pocketool.<nombre>` retira la entrada del `PATH` nuevo, pero no borra archivos (`test_pocketools.py:48-50`).
8. Toda mutación va bajo `mutation(engine.root)` (línea 148).
9. El nombre del paquete es `identifier(...)`: ASCII, máximo 80 caracteres, sin nombres reservados, en minúsculas.

## 5. Casos límite y errores

- Origen URL sin `pocketool.json` en el repositorio remoto: `info(payload)` falla tras clonar. El destino anterior se conserva.
- Origen local con `pocketool.json` pero también con un enlace en un subdirectorio: falla en `validate_local_tree` antes de copiar (`test_pocketools.py:64-81`).
- Origen local que contiene el staging de MITO (`payload` dentro de `source`): error de `local_snapshot` (línea 140).
- Clave `pocketool.` con nombre vacío o con `..`: error de `identifier` en `sources`.
- Dos claves que solo difieren en mayúsculas (`pocketool.X` y `pocketool.x`): «Pocketool repetida: x».
- Editar `pocketool.json` a `{}`: el paquete se mantiene instalado con la versión anterior (`test_pocketools.py:52-58`).
- `pocketool.json` borrado del origen: `local_snapshot` falla por `validate_local_tree` (línea 127) y la copia previa permanece (`test_pocketools.py:59-62`).
- `expected_source` distinto de la configuración actual: error antes de sincronizar (línea 154).
- Bloqueo del antivirus al renombrar `destination` (Windows): `update` no reintenta, a diferencia de `clone` (`pocketool_git.py:110-119`). Ver F5 y F7.

## 6. Casos de test del original

Todos en `core/tests/test_pocketools.py`. Clase `PocketoolTests`. `setUp` (líneas 15-25): raíz temporal `mito/`, `Engine` inicializado, origen `source/` con `pocketool.json` (`info`: `Corporate tools`) y `hello.cmd` (`@echo off\necho hello\n`), y `config.properties` con `pocketool.tools=<source>`.

| Test | Línea | Qué comprueba | Datos de entrada | Salida esperada |
|---|---|---|---|---|
| `test_shared_path_update_removes_stale_files_and_keeps_subfolders` | 27 | Copia local sin `.git`, PATH con la raíz y no con subcarpetas, retirada de archivos obsoletos, desconfiguración sin borrar | `support/data.txt` = `data`; `.git/config` = `private repository metadata`; dos profiles `one`, `two`; después se borra `hello.cmd`, se crea `new.cmd`; por último `config.properties` vacío | Tras `update`: `info(dest)` = `Corporate tools`; `dest/.git` no existe; `dest/support/data.txt` = `data`. PATH de `one` y `two` contiene `dest` y no `dest/support`. Tras la segunda `update`: `dest/hello.cmd` no existe, `dest/new.cmd` sí. Con config vacía: `paths(root) == []` y `dest` sigue existiendo. Antes del primer `update`: `paths(root) == []` |
| `test_invalid_metadata_preserves_previous_package` | 52 | Metadatos inválidos no sustituyen la copia previa; `pocketool.json` ausente tampoco | Tras `update` inicial, se escriben en el origen `{}`, `{"info": 42}`, `{"info": " "}`, `[]`; luego se borra `pocketool.json` | Cada caso: `update` lanza `YitoError`; `info(dest)` = `Corporate tools`. Sin `pocketool.json`: `YitoError`, y `dest/hello.cmd` existe |
| `test_source_names_and_junctions_are_rejected` | 64 | Validación de claves y valores de `sources`; rechazo de junctions en el origen | (a) `pocketool../escape=https://example.org/repo.git`; (b) `pocketool.x=relative/path`; (c) `pocketool.X=https://example.org/a` + `pocketool.x=https://example.org/b`; luego una junction `source/linked` → `external/` | (a), (b), (c): `sources` lanza `YitoError`. Con junction: `update` lanza `YitoError` con regex `enlaces`; `pocketools/tools` no existe |
| `test_git_snapshot_exports_without_checkout_and_uses_validated_zip` | 83 | `git_snapshot` clona sin checkout y exporta con `archive` a un zip validado, sin ejecutar `tool.ps1` | `git_executable` parcheado a `git.exe`; `subprocess.run` simulado que escribe `snapshot.zip` con `pocketool.json` (`Git snapshot`) y `tool.ps1`; URL `http://example.org/tools.git` | `info(payload)` = `Git snapshot`. Primera llamada con `--no-checkout` y `--no-recurse-submodules`; su `env['GIT_TERMINAL_PROMPT']` = `'0'`; exactamente 2 llamadas |

## 7. Dependencias

- `network.py`: `properties` (18), `proxy_environment` (30), `validate_url` (46). Ya portado en `mito-engine::network`.
- `storage.py`: `YitoError`, `identifier` (16), `inside` (35), `mutation` (74), `read_json` (55), `write_json` (59).
- `transfer.py`: `extract_zip` (380). Consume `snapshot.zip`.
- `i18n.py`: `tr`.
- `engine.py`: `Engine.root`, `Engine.initialize` (79), `Engine.installed` (139), `Engine.bins` (443), `Engine.environment` / `_environment` (519, 559-560, consumidor de `paths`).
- `catalog.py`: `effective`, `array` (solo en `git_executable`).
- `pocketool_execution.py`: `prepare_commands` (30), usado por `update`.
- Stdlib: `os`, `shutil`, `subprocess`, `tempfile`, `pathlib`, `re`.

## Notas para Rust

- Crate: `mito-engine::pocketools`. Puede depender de `mito-core` (storage/identifier/mutation) y `mito-transfer` (extract_zip), respetando ADR 0002.
- Git: resolver `git.exe` igual que `git_executable`. Lanzar con `CREATE_NO_WINDOW` a través de `mito-win` (único crate con `unsafe`, `// SAFETY:` por bloque; ADR 0006). El `Command` de `std` se usa desde el crate de engine sin `unsafe`.
- Entorno de Git: reutilizar `mito-engine::network::proxy_environment` (ya portada). Mantener las tres variables quitadas y las dos añadidas.
- Staging: `core/staging/pocketool-*`, con `tempfile` o un equivalente que limpie al salir, ignorando errores de limpieza como el original.
- `mutation`: reproducir el mismo lock de archivo (`core/state/mutation.lock`) con fallo inmediato y el mismo mensaje.
- Mensajes de error: idénticos a los de la tabla de la sección 1, con `thiserror`. `anyhow` solo en el binario.
- `identifier`: regex `[a-zA-Z0-9][a-zA-Z0-9_.-]{0,79}` y lista de nombres reservados de Windows (`CON`, `PRN`, `AUX`, `NUL`, `COM0-9`, `LPT0-9`), comparada por la parte antes del primer punto, en mayúsculas (`storage.py:16-22`). Proptest de invariantes de nombres y rutas (AGENTS.md).
- Los tests de `test_pocketools.py` se portan a `tests/` de integración. Los que usan junction (`mklink /J`) necesitan un helper de `mito-win`; se marcan como `#[cfg(windows)]`.
- El cambio de `paths` a Rust no debe cambiar el orden de inserción del `PATH` (orden de `sources`).

- Accesos directos y lanzamiento: no pertenecen a este módulo. Los accesos de Pocketools apuntan a `core\bin\mitow.exe` (ADR 0013, no `pythonw.exe`), con persistencia e iconos en `mito-desktop::shortcuts` (F8) y el proceso con Job Object en `mito-win::jobs` (F8). Ver `pocketool_execution.md`.

## Dudas

- D1. ¿`pocketools/<nombre>` debe aceptar mayúsculas (`pocketools/Ceniza`) siendo que `sources` lo rechaza al comparar con `'pocketools/' + name` en minúsculas (`pocketools.py:47`)? El original lo rechaza; el port debe hacer lo mismo salvo decisión contraria.
- D2. ¿`HTTPS://…` en mayúsculas debe rechazarse con el mensaje de carpeta local? El original lo rechaza, pero el mensaje sugiere que es URL no soportada.
- D3. ¿Un `.git` a cualquier profundidad debe omitirse en silencio en la copia local (`ignore_patterns`) o rechazarse? El original lo omite.
- D4. `update` para orígenes locales no vivos devuelve la descripción y para los vivos `info(destination)`. ¿Se conserva esta diferencia o basta con devolver siempre `info` de la copia validada?
- D5. ¿`core/staging` lo crea siempre `engine.initialize()`? `TemporaryDirectory(dir=...)` falla si no existe (`pocketools.py:166`). No verificado en `engine.py`.
- D6. Un `pocketool.json` de más de 65536 bytes da el mismo mensaje que uno ausente (`pocketools.py:55`). ¿Es intencionado?

## Posibles fallos del original

- F1. `paths()` llama a `sources()` sin capturar. Una clave `pocketool.` mal escrita a mano en `config.properties` hace fallar `Engine._environment` para **todos** los profiles (`engine.py:559-560`), no solo para ese paquete.
- F2. `git_executable` llama a `inside(payload, path)` dentro de un bucle sin capturar `YitoError` (`pocketools.py:88-89`). Un componente con una ruta de `bins` no portable interrumpe la búsqueda de Git en vez de saltarlo.
- F3. `git_snapshot` quita solo `GIT_DIR`, `GIT_WORK_TREE` y `GIT_INDEX_FILE` (`pocketools.py:100`). `pocketool_git.Git` quita **todas** las `GIT_*` y añade `GIT_ATTR_NOSYSTEM` (`pocketool_git.py:19-22`). Dos criterios distintos para el mismo tipo de subproceso.
- F4. `validate_local_tree` usa `os.walk` sin `onerror`: directorios no legibles se omiten en silencio y luego `copytree` falla con un `OSError` que no es `YitoError`.
- F5. `update` no reintenta `destination.rename(backup)` ni `payload.rename(destination)`. Un antivirus que retiene archivos produce un error en lugar del reintento que sí hace `clone` (`pocketool_git.py:110-119`).
- F6. `paths()` descarta en silencio los paquetes sin `info` válido. Un fallo de configuración no aparece en la UI desde este módulo.
- F7. `update` renombra `destination` a `backup` antes de validar que `payload.rename(destination)` tendrá éxito. Si el segundo paso falla y el `backup.rename` de restauración también falla, el paquete queda sin carpeta (`pocketools.py:183-187`).
