# pocketool_git.py → mito-engine::pocketool_git

Origen: `core/app/mito/pocketool_git.py` (199 líneas). Tests: 7 de los 25 de `core/tests/test_pocketool_authoring.py` (`GitAuthoringTests` líneas 333-377, que se omite si no hay `git.exe`, y `CloneTests` líneas 388 y 412, que siempre corre con Git simulado). Los demás tests de ese archivo están en `pocketool_authoring.md` y `pocketool_execution.md`.

Convención: `pocketool_git.py:NN` es la línea del original. Los mensajes entre comillas son literales en español que pasan por `tr()`.

## Responsabilidad

Operaciones Git explícitas sobre la carpeta de trabajo de un paquete elegida por el usuario: crear o adoptar un repositorio, clonar un remoto materializando solo blobs regulares, revisar el estado y crear un commit solo con los archivos seleccionados, y subirlo con un push explícito. No ejecuta hooks, filtros ni fsmonitor. No gestiona snapshots de consumo (eso es `pocketools.md`).

## 1. API pública del original

| Función / clase | Línea | Entradas | Salida | Errores (mensaje exacto) |
|---|---|---|---|---|
| `Git.__init__(engine, folder)` | 16 | `engine`, `folder` | objeto con `folder`, `environment`, `argv` | `git_executable`: «Se necesita Git para sincronizar repositorios remotos. Instálalo en MITO o en el host.». `mkdir` de `core/state/pocketool-git-empty` sin capturar. En la detección de filtros se usa `optional=True`: solo fallan el timeout y códigos de salida distintos de 1 |
| `Git.run(arguments, optional=False)` | 36 | `arguments: list[str]`, `optional: bool` | `bytes` (stdout) | «Git agotó el tiempo de sincronización» (`:42`). «Git: {detalle}» con los últimos 3000 caracteres de stderr o stdout (`:45`). Un código de salida 1 con `optional=True` no es error |
| `Git.text(arguments)` | 48 | igual | `str` (UTF-8 estricto, sin espacios finales) | Los de `run`. `UnicodeDecodeError` sin capturar |
| `repository(engine, folder)` | 52 | `engine`, `folder` | `Git` | Los de `Git.run`. «Selecciona la raíz del repositorio Git.» (`:56`) si `rev-parse --show-toplevel` no coincide con `folder` |
| `initialize(engine, folder, url='')` | 60 | igual, `url: str` | `None` | Los de `validate_url` («Configura una URL HTTP/HTTPS sin credenciales») si `url` no está vacía. Los de `run` |
| `clone(engine, url, destination)` | 69 | `engine`, `url: str`, `destination: Path` | `None` | «Configura una URL HTTP/HTTPS sin credenciales». «Para clonar, elige una carpeta que todavía no exista.» (`:74`). «El repositorio excede los límites de un paquete de scripts.» (`:88`, `:104`). «La pocketool contiene enlaces o submódulos no admitidos.» (`:98`). «El repositorio contiene rutas repetidas en Windows.» (`:100`). Los de `portable_path` (`Ruta no portable: {p1}`, `Ruta reservada: {p1}`, `storage.py:24-32`). Los de `run` y `PermissionError` tras 10 segundos de reintento |
| `file_stamp(folder, relative)` | 122 | `folder: Path`, `relative: str` | `str` (SHA-256 hex) o `None` si no existe | «No se puede incluir metadata de Git.» (`:125`). «La pocketool contiene enlaces no admitidos» (`:131`). «Selecciona archivos normales del paquete.» (`:135`). Los de `portable_path` |
| `review(engine, folder)` | 143 | `engine`, `folder` | `dict` (ver 2.1) | «Termina la operación pendiente de Git antes de guardar un commit.» (`:151`). «Resuelve los conflictos de Git antes de crear el commit.» (`:159`). Los de `repository`, `file_stamp` y `Git.run` |
| `commit(engine, folder, reviewed, selected, message, url='', push=False)` | 167 | `reviewed: dict` (salida de `review`), `selected: list[str]`, `message: str`, `url: str`, `push: bool` | `dict` `{committed, pushed, push_error}` | «Introduce el mensaje del commit.» (`:170`). «El repositorio cambió desde la revisión. Vuelve a abrir Git.» (`:177`). «Selecciona los archivos que quieres incluir en el commit.» (`:180`). «La URL no coincide con origin. Cambia el remoto desde Git.» (`:185`). «Otra instancia está modificando MITO. Espera a que termine.» (lock, `storage.py:100`). Errores de `validate_url`. El fallo del push **no** se propaga: se guarda en `push_error` (`:198`) |

Constantes: ninguna.

## 2. Formatos de disco

Este módulo no escribe formatos propios. Modifica `.git/` del paquete con las operaciones de Git (nunca escribe `.git` a mano) y crea la carpeta vacía `core/state/pocketool-git-empty/`, que se pasa como `core.hooksPath` (`pocketool_git.py:23-24`).

### 2.1 `review()` → `dict`

Forma exacta devuelta (líneas 161-164):

```python
{
    'branch': 'main',                      # symbolic-ref --short HEAD
    'head': '<sha40>' | '',                # rev-parse --verify HEAD, '' sin commits
    'url': 'https://…' | '',               # remote get-url origin, '' si no hay origin
    'changes': [
        {'path': 'hello.cmd', 'status': ' M', 'stamp': '<sha256>' | None},
    ],
}
```

`status` es la pareja de dos caracteres de `git status --porcelain=v1` (`XY`, p. ej. `??`, ` M`, `A `, ` D`). `stamp` es `None` si el archivo ya no existe (borrado).

### 2.2 Lock

- `commit()` toma `mutation(engine.root, 'pocketool-author.lock')` (línea 174). Sin espera: si está ocupado, falla de inmediato.
- `clone()` no toma lock. `clone` solo escribe en un directorio temporal que se renombra al final.
- Orden de locks: `pocketool-author.lock` → `mutation.lock` (`pocketool_authoring.py:213`). Nunca al revés.

## 3. Comportamiento detallado

### 3.1 `Git.__init__` (líneas 16-34)

1. `self.folder = Path(folder)`.
2. `self.environment = proxy_environment(engine.root, dict(os.environ))` (`network.py:30-43`). Las claves de proxy de `config.properties` sustituyen a las del entorno.
3. Elimina de `environment` **todas** las claves cuyo `key.upper()` empieza por `GIT_` (líneas 19-21). Más amplio que `pocketools.git_snapshot` (ver Posibles fallos F3).
4. `environment.update(GIT_TERMINAL_PROMPT='0', GCM_INTERACTIVE='Never', GIT_ATTR_NOSYSTEM='1')` (línea 22). `GIT_ATTR_NOSYSTEM=1` impide leer `/etc/gitattributes` del sistema.
5. `empty = engine.root/'core/state/pocketool-git-empty'`; `empty.mkdir(parents=True, exist_ok=True)` (líneas 23-24).
6. `self.argv` (líneas 25-29), en este orden exacto:

```
[git_executable(engine),
 '--literal-pathspecs',
 '-c', 'core.hooksPath=<empty>',
 '-c', 'core.fsmonitor=false',
 '-c', 'submodule.recurse=false',
 '-c', 'commit.gpgSign=false',
 '-c', 'protocol.allow=never',
 '-c', 'protocol.http.allow=always',
 '-c', 'protocol.https.allow=always']
```

`protocol.allow=never` deshabilita todos los protocolos y solo se reactivan http y https. Un remoto `file://`, `ssh://` o una ruta local como remoto **falla**.

`--literal-pathspecs` evita que `*`, `?` o `:(…)` en una ruta se interpreten como comodines.

7. Detección de filtros (líneas 31-34): `filters = self.run(['config', '--name-only', '--get-regexp', r'^filter\..*\.(clean|smudge|process|required)$'], optional=True)`. Se ejecuta con `self.argv` **todavía sin** las claves de filtro. Para cada línea de la salida (una clave por línea, p. ej. `filter.bad.clean`), añade a `self.argv`:
   - `-c <clave>=` si la clave no termina en `.required` (anula el comando por vacío).
   - `-c <clave>=false` si termina en `.required` (un filtro `required` sin comando fallaría).

   Resultado: ningún filtro configurado en el repositorio o en el global llega a ejecutarse durante la autoría (test línea 367).

### 3.2 `Git.run(arguments, optional=False)` (líneas 36-46)

`subprocess.run([*self.argv, *arguments], cwd=self.folder, env=self.environment, capture_output=True, timeout=180, creationflags=CREATE_NO_WINDOW)`. Salida en bytes (sin `text=True`).

- `TimeoutExpired` (a los 180 s): «Git agotó el tiempo de sincronización» (línea 42).
- `returncode != 0` y **no** (`optional` y `returncode == 1`): `detail = (stderr or stdout).decode('utf-8', 'replace').strip()[-3000:]` y «Git: » + `detail` (líneas 43-45).
- Devuelve `stdout` (bytes).

`stderr` se usa si no está vacío; si está vacío, `stdout`. Sin salida en ninguno: `detail == ''` y el mensaje es exactamente `Git: ` (ver Posibles fallos F1).

### 3.3 `Git.text(arguments)` (líneas 48-49)

`run(arguments).decode('utf-8', 'strict').strip()`.

### 3.4 `repository(engine, folder)` (líneas 52-57)

1. `git = Git(engine, folder)`.
2. `top = Path(git.text(['rev-parse', '--show-toplevel'])).resolve()`. Si no es repositorio, Git falla y `run` lanza «Git: …».
3. Si `top != Path(folder).resolve()`: «Selecciona la raíz del repositorio Git.». Evita operar sobre un repositorio que contiene la carpeta (p. ej. el de MITO).

### 3.5 `initialize(engine, folder, url='')` (líneas 60-66)

1. Si `url`: `validate_url(url)`.
2. `Git(engine, folder).run(['init', '--initial-branch=main', '--template=', '.'])`. `--template=` vacío evita plantillas con hooks; la rama inicial es `main`.
3. Si `url`: `git remote add origin <url>`.

### 3.6 `clone(engine, url, destination)` (líneas 69-119)

Clona un remoto sin checkout y materializa solo blobs regulares, sin hooks, filtros ni submódulos.

1. `validate_url(url)` (línea 71).
2. `destination = Path(destination)`. Si ya existe: «Para clonar, elige una carpeta que todavía no exista.» (línea 74).
3. `destination.parent.mkdir(parents=True, exist_ok=True)`.
4. `with tempfile.TemporaryDirectory(dir=destination.parent, prefix='.mito-clone-') as tmp` (línea 76). `stage = Path(tmp)`.
5. Clon sin checkout (línea 78-79), con `cwd = stage`:

   ```
   git [-c …] clone --no-checkout --no-recurse-submodules --single-branch --template= -- <url> <stage>/repo
   ```

   No se pasa `--depth`: el historial completo se descarga (ver Dudas D2 y Notas).

6. `folder = stage/'repo'`; `git = Git(engine, folder)`.
7. `head = git.run(['rev-parse', '--verify', '--quiet', 'HEAD'], optional=True)` (línea 83). Si el remoto está vacío, `head` es `b''` y se omite la materialización: el repositorio es válido y vacío (comentario línea 82).
8. Si hay `head` (línea 84):
   a. `entries = git.run(['ls-tree', '-r', '-l', '-z', 'HEAD']).split(b'\0')` (línea 85).
   b. Si `len(entries) > 10001`: «El repositorio excede los límites de un paquete de scripts.» (líneas 87-88). Como la última entrada tras el último `\0` es vacía, el límite real son 10000 archivos.
   c. Para cada `entry` no vacío (líneas 89-107):
      - `metadata, encoded = entry.split(b'\t', 1)`. `mode, kind, oid, size = metadata.split()`. Formato de `ls-tree -l`: `<modo> SP <tipo> SP <oid> SP <tamaño>\t<ruta>`.
      - `relative = encoded.decode('utf-8', 'strict')`.
      - `portable_path(relative)` (línea 95): ruta Windows portable, sin nombres reservados ni caracteres inválidos.
      - Si `mode not in (b'100644', b'100755')`, o `kind != b'blob'`, o alguna parte de la ruta `casefold() == '.git'`: «La pocketool contiene enlaces o submódulos no admitidos.» (líneas 96-98). Rechaza symlinks (`120000`), gitlinks/submódulos (`160000 commit`) y ficheros en `.git`.
      - Si `relative.casefold()` ya está en `seen`: «El repositorio contiene rutas repetidas en Windows.» (líneas 99-100). Git distingue mayúsculas; Windows no.
      - `seen.add(relative.casefold())`.
      - `total += int(size)`. Si `int(size) > 16 * 1024 * 1024` (16 MiB por blob) **o** `total > 64 * 1024 * 1024` (64 MiB acumulados): «El repositorio excede los límites de un paquete de scripts.» (líneas 103-104).
      - `target = inside(folder, relative)`; `target.parent.mkdir(parents=True, exist_ok=True)`.
      - `target.write_bytes(git.run(['cat-file', 'blob', oid.decode('ascii')]))` (línea 107). Una llamada a Git por archivo.
   d. `git.run(['read-tree', 'HEAD'])` (línea 108). Rellena el índice sin tocar el árbol de trabajo, que ya está materializado.
9. Renombrado con reintento (líneas 111-119): `deadline = time.monotonic() + 10`. Bucle: `folder.rename(destination)`; si `PermissionError` (antivirus o EDR retiene `.git`, comentario líneas 109-110), `sleep(.25)` hasta agotar 10 segundos y entonces se relanza.
10. Al salir de `with`, `TemporaryDirectory` borra `stage` (que ya no contiene `repo`).

Resultado: `destination/.git` con historial completo e índice listo, y árbol con blobs regulares. Sin `checkout` ni filtros (test línea 388-410).

### 3.7 `file_stamp(folder, relative)` (líneas 122-140)

1. `portable_path(relative)`.
2. Si alguna parte de `Path(relative).parts` es `.git` (casefold): «No se puede incluir metadata de Git.» (línea 125).
3. `path = inside(folder, relative)`.
4. Para cada `item` en `(path, *path.parents)` hasta llegar a `folder` (exclusivo): si `item.is_symlink() or item.is_junction()`: «La pocketool contiene enlaces no admitidos» (líneas 127-131). Protege contra un enlace en un directorio intermedio.
5. Si `not path.exists()`: devuelve `None` (archivo borrado).
6. Si `not path.is_file()` (directorio, p. ej.): «Selecciona archivos normales del paquete.» (línea 135).
7. SHA-256 leyendo en bloques de 1 MiB (líneas 136-140). Devuelve el hex.

### 3.8 `review(engine, folder)` (líneas 143-164)

1. `git = repository(engine, folder)`.
2. `branch = git.text(['symbolic-ref', '--quiet', '--short', 'HEAD'])`. Sin rama (HEAD separado) falla (ver F1).
3. Para cada `state` en `('MERGE_HEAD', 'CHERRY_PICK_HEAD', 'REVERT_HEAD', 'rebase-merge', 'rebase-apply')` (línea 146):
   - `path = Path(git.text(['rev-parse', '--git-path', state]))`. Si no es absoluta: `folder/path`.
   - Si `path.exists()`: «Termina la operación pendiente de Git antes de guardar un commit.» (línea 151).
4. `status = git.run(['status', '--porcelain=v1', '-z', '--untracked-files=all', '--no-renames'])`. Con `-z` cada entrada termina en `\0`. `--untracked-files=all` lista cada archivo no versionado por separado (no directorios). `--no-renames` evita el formato de dos rutas.
5. Para cada entrada no vacía (líneas 154-160): `state = entry[:2].decode('ascii')`, `relative = entry[3:].decode('utf-8')`. Si `'U' in state` o `state in ('AA', 'DD')`: «Resuelve los conflictos de Git antes de crear el commit.». Añade `{'path', 'status', 'stamp': file_stamp(folder, relative)}`.
6. `remotes = git.text(['remote']).splitlines()`. `url = git.text(['remote', 'get-url', 'origin']) if 'origin' in remotes else ''`.
7. `head = git.run(['rev-parse', '--verify', '--quiet', 'HEAD'], optional=True).decode().strip()`. Vacío sin commits.
8. Devuelve `{'branch', 'head', 'url', 'changes'}`.

### 3.9 `commit(engine, folder, reviewed, selected, message, url='', push=False)` (líneas 167-199)

1. Si `not message.strip()` o `'\0' in message`: «Introduce el mensaje del commit.» (línea 170).
2. Si `push`: `validate_url(url)` (línea 172). Con `url` vacía falla aquí.
3. `chosen = sorted(set(selected))`.
4. `with mutation(engine.root, 'pocketool-author.lock')` (línea 174):
   a. `current = review(engine, folder)`. Si `current != reviewed` (comparación de todo el dict, incluidos los `stamp`): «El repositorio cambió desde la revisión. Vuelve a abrir Git.» (líneas 175-177).
   b. `available = {item['path'] for item in current['changes']}`. Si `not set(chosen).issubset(available)` o `(not chosen and not push)`: «Selecciona los archivos que quieres incluir en el commit.» (líneas 178-180).
   c. `git = repository(engine, folder)`.
   d. Si `url`:
      - `validate_url(url)`.
      - Si `current['url'] and current['url'] != url`: «La URL no coincide con origin. Cambia el remoto desde Git.» (líneas 184-185). No cambia `origin` existente.
      - Si `not current['url']`: `git remote add origin <url>` (línea 187).
   e. Si `chosen` (líneas 188-190):
      - `git add -- <chosen…>` (línea 189). Para archivos borrados, `add` registra la eliminación.
      - `git commit --only -m <message.strip()> -- <chosen…>` (línea 190). `--only` confirma **solo** esas rutas, aunque haya otros cambios en el índice.
   f. `result = {'committed': bool(chosen), 'pushed': False, 'push_error': None}` (línea 191).
   g. Si `push` (líneas 192-198):
      - `git push -- <url> HEAD:refs/heads/<current['branch']>` (línea 195). Usa la URL revisada, no `origin`. Sin `--force`, sin `pull`.
      - `YitoError` u `OSError`: `result['push_error'] = str(exc)`. No se relanza.
   h. Devuelve `result`.

Notas:

- `current` se compara con `reviewed` completo. Cualquier cambio en el árbol entre revisión y commit lo invalida (test línea 345-351).
- Un commit sin `chosen` pero con `push=True` solo sube commits ya existentes (test línea 353-365).
- Los cambios del índice que no están en `chosen` se quedan preparados (test línea 333-343).

## 4. Invariantes

1. Ninguna operación ejecuta hooks: `core.hooksPath` apunta a una carpeta vacía en **toda** llamada (`Git.argv`).
2. Ningún filtro clean, smudge o process se ejecuta: se anulan los configurados en el repositorio (`pocketool_git.py:31-34`, test línea 367-375).
3. `fsmonitor` desactivado; `submodule.recurse=false`; `commit.gpgSign=false`.
4. Los protocolos son solo http y https (`protocol.allow=never`).
5. Ningún archivo entra en el commit salvo que esté en `selected` y en la revisión.
6. `commit` nunca hace `--force`, `pull` ni cambio de rama, y nunca cambia un `origin` existente (solo crea `origin` si no existe).
7. Un fallo de push no pierde el commit (test línea 353-365).
8. `clone` no crea `destination` hasta que el contenido está completo (renombrado final).
9. `clone` rechaza symlinks, gitlinks, rutas no portables, duplicados por mayúsculas y límites de tamaño **antes** de escribir en el destino (test línea 412-428).
10. `clone` no ejecuta `checkout`, `submodule` ni `filter` (test línea 409-410).

## 5. Casos límite y errores

- Carpeta sin repositorio: `repository` falla con «Git: fatal: not a git repository…» (mensaje de Git).
- Carpeta dentro de un repositorio que no es el paquete: «Selecciona la raíz del repositorio Git.».
- HEAD separado (detached): `review` falla con mensaje `Git: ` vacío (F1).
- Operación de merge, cherry-pick, revert o rebase pendiente: «Termina la operación pendiente de Git antes de guardar un commit.».
- Conflicto de fusión (`UU`, `AA`, `DD`): «Resuelve los conflictos de Git antes de crear el commit.».
- Remoto vacío (sin commits): `clone` crea el repositorio sin materializar nada; `review` devuelve `head: ''`.
- Archivo borrado y seleccionado: `add` lo registra como eliminación (test línea 377-384).
- Nombre de archivo con mayúsculas distintas a otro en el repositorio: rechazado en `clone` («rutas repetidas en Windows»).
- Un blob de más de 16 MiB en el repositorio remoto: `clone` lo rechaza sin descargarlo al destino (aunque sí lo ha descargado Git al clonar, ver D2).
- Antivirus que retiene `.git` durante el renombrado: reintentos de 10 segundos (`clone`, línea 111-119).
- URL con credenciales: `validate_url` la rechaza en `clone`, en `initialize` y en `commit` (cuando se pasa `url` o `push`).

## 6. Casos de test del original

Clase `GitAuthoringTests` (líneas 311-384) y `CloneTests` (líneas 387-428) de `core/tests/test_pocketool_authoring.py`.

`GitAuthoringTests.setUp` (líneas 313-324): `Engine(base/'mito')` inicializado; `folder = base/'repo'`; `vcs.initialize(engine, folder)`; `git = vcs.repository(engine, folder)`; `git.run(['config','user.name','Pocketool test'])`; `git.run(['config','user.email','pocketool@example.invalid'])`. Helpers: `snapshot()` = `vcs.review(...)`; `commit(selected, push=False)` = `vcs.commit(engine, folder, snapshot(), selected, 'Test change', url, push)` con `url = 'https://example.invalid/tools.git'` si `push`.

| Test | Línea | Qué comprueba | Datos de entrada | Salida esperada |
|---|---|---|---|---|
| `test_only_selected_files_committed_other_staged_content_preserved` | 333 | `commit` confirma solo las rutas seleccionadas y deja intacto lo ya preparado | `selected.cmd` = `echo selected`; `unrelated.txt` = `staged unrelated` preparado con `git add`; `commit(['selected.cmd'])`; luego `selected.cmd` = `echo edited` y `commit(['selected.cmd'])` | Tras el primer commit: `ls-tree --name-only HEAD` = `selected.cmd`; `diff --cached --name-only` contiene `unrelated.txt`. Tras el segundo: `show HEAD:selected.cmd` = `echo edited`; `unrelated.txt` sigue en el índice |
| `test_external_changes_invalidate_review` | 345 | Una revisión obsoleta se rechaza sin crear commit | `hello.cmd` = `echo first`; `reviewed = snapshot()`; luego `hello.cmd` = `echo changed`; `vcs.commit(..., reviewed, ['hello.cmd'], 'Stale')` | Lanza `YitoError` que coincide con `cambió`. `rev-parse --verify --quiet HEAD` no devuelve nada (sin commits) |
| `test_push_failure_preserves_commit_and_retry_does_not_commit_again` | 353 | Un push fallido conserva el commit y reintentar con `selected` vacío no crea otro | `hello.cmd` = `echo first`. `Git.run` parcheado: si `arguments[0] == 'push'` lanza `YitoError('offline')`. `commit(['hello.cmd'], push=True)`; luego `vcs.commit(..., snapshot(), [], 'Retry', url, True)` | Primer resultado: `push_error == 'offline'`. `HEAD` guardado. Tras el reintento, `HEAD` sigue igual |
| `test_hooks_and_filters_are_not_executed` | 367 | Ni hook ni filtro configurado se ejecuta; el contenido se guarda tal cual | En el repositorio: `filter.bad.clean = command-that-must-not-run`, `filter.bad.required = true`; `.gitattributes` = `*.cmd filter=bad`; `.git/hooks/pre-commit` = `#!/bin/sh\nexit 91\n`; `hello.cmd` = `echo hello`; `commit(['hello.cmd', '.gitattributes'])` | `show HEAD:hello.cmd` = `echo hello`. El commit no falla (el hook con `exit 91` no corre) |
| `test_deletion_and_support_files_are_explicit` | 377 | Una eliminación se confirma solo si está seleccionada; los archivos de soporte se añaden explícitamente | `old.cmd` = `echo old` confirmado; luego `old.cmd` borrado; `support/data.txt` = `support`; `commit(['old.cmd', 'support/data.txt'])` | `ls-tree -r --name-only HEAD` = `support/data.txt` |
| `test_clone_materializes_blobs_without_checkout_and_retains_git` | 388 | `clone` materializa blobs sin checkout y conserva `.git`; no llama a `checkout` ni `submodule` | `Git.run` parcheado: `clone` crea `<dest>/.git`; `rev-parse` → `b'a'*40`; `ls-tree` → `b'100644 blob '+b'a'*40+b' 11\thello.cmd\0'`; `cat-file` → `b'echo hello\n'`; `git_executable` → `git.exe`. URL `https://example.invalid/repo.git`, destino `root/work` | `work/.git` es directorio. `work/hello.cmd` bytes = `b'echo hello\n'`. Alguna llamada tiene `--no-checkout`. Ninguna llamada tiene `args[0]` igual a `checkout` ni `submodule` |
| `test_clone_rejects_symlinks_without_publishing_destination` | 412 | Un symlink en el árbol aborta la clonación y no publica el destino | `Git.run` parcheado: `clone` crea `.git`; `ls-tree` → `b'120000 blob '+b'a'*40+b' 3\tlink\0'`. Mismo URL y destino | Lanza `YitoError`. `root/work` no existe |

## 7. Dependencias

- `pocketools.py`: `git_executable` (79). Lo usa `Git.__init__` (`pocketool_git.py:25`).
- `network.py`: `proxy_environment` (30), `validate_url` (46).
- `storage.py`: `YitoError`, `inside` (35), `mutation` (74), `portable_path` (24).
- `pocketool_authoring.py`: consumidor de `repository`, `initialize`, `clone`, `review`, `commit` (no al revés).
- `i18n.py`: `tr`.
- Stdlib: `hashlib`, `os`, `subprocess` (`CREATE_NO_WINDOW`), `tempfile`, `time`, `pathlib`.

## Notas para Rust

- Crate: `mito-engine::pocketool_git`. Depende de `mito-core` (storage), `mito-engine::network` (`proxy_environment`, ya portada), `mito-engine::pocketools` (`git_executable`).
- Procesos: `std::process::Command` con `CREATE_NO_WINDOW` a través de `mito-win`. `timeout` de 180 segundos por llamada: `wait_timeout` o un hilo de vigilancia; al expirar, matar el proceso y devolver el mensaje exacto.
- Mantener los argumentos de la sección 3.1 **en el mismo orden** y las variables de entorno quitadas y añadidas (`GIT_*`, `GIT_ATTR_NOSYSTEM`, `GIT_TERMINAL_PROMPT`, `GCM_INTERACTIVE`).
- `clone`: usar `read-tree` y `cat-file --batch` si es posible para evitar 10000 procesos (ver F3). Si no, mantener la semántica exacta.
- `clone` reintenta `rename` solo con `PermissionError` durante 10 segundos, con paso de 250 ms.
- `file_stamp`: SHA-256 en bloques de 1 MiB. El crate `sha2` cubre el hash.
- `review` y `commit`: comparar el `dict` de revisión completo (`PartialEq`). Un `stamp` distinto invalida la revisión.
- Lock `pocketool-author.lock` con fallo inmediato y el mismo mensaje que `storage::mutation`.
- Errores: `thiserror` en la librería con las cadenas de la sección 1. `anyhow` solo en el binario.
- `unsafe` no se usa aquí. Si hace falta un `CreateProcess` con flags, va en `mito-win`.

- Accesos directos y lanzamiento: no pertenecen a este módulo. Los accesos apuntan a `core\bin\mitow.exe` (ADR 0013, no `pythonw.exe`); persistencia de accesos e iconos en `mito-desktop::shortcuts` (F8) y Job Object en `mito-win::jobs` (F8). Ver `pocketool_execution.md`.

## Dudas

- D1. `Git.__init__` crea `core/state/pocketool-git-empty/`. ¿Debe estar en `core/state` (que sí se respalda en el original) o en `core/staging` (que se limpia)?
- D2. `clone` no pasa `--depth` ni `--filter` y descarga el historial completo, aunque el límite de 16 MiB y 64 MiB aplica solo al árbol. ¿Es intencionado que un historial enorme se descargue antes de validar? `ARCHITECTURE.md:197-204` lo acepta explícitamente («No limita el tamaño del historial descargado por Git»). Confirmar si el port lo mantiene.
- D3. `clone` sin `--branch`: con `--single-branch`, se clona la rama por defecto del remoto. `push` usa la rama local `current['branch']`. ¿Qué pasa si la rama local no coincide con la rama por defecto del remoto? El original sube a `refs/heads/<rama local>`.
- D4. `repository()` exige que la carpeta sea la raíz del repositorio. ¿Se admite un submódulo o subrepositorio dentro de un paquete (un `.git` en una subcarpeta)? `file_stamp` rechaza `.git` en cualquier parte de la ruta, pero no un `.git` que aparece como archivo dentro del repositorio.
- D5. `file_stamp` calcula el SHA-256 completo sin límite de tamaño, aunque `commit` ya rechaza archivos fuera de `MAX_SCRIPT` solo en `save_script` (no aquí). ¿Debe haber límite en la revisión?

## Posibles fallos del original

- F1. Sin rama (HEAD separado), `symbolic-ref --quiet` sale con código 1 y sin salida. `Git.run` construye `'Git: ' + ''` y el mensaje visible es solo `Git: ` (`pocketool_git.py:44-45`, `:145-146`). Un mensaje vacío no ayuda al usuario.
- F2. `Git.run` no pasa `stdin=subprocess.DEVNULL` (líneas 38-40). Con `GIT_TERMINAL_PROMPT=0` no debería pedir nada, pero el proceso hereda el stdin de MITO. Riesgo: un helper de credenciales que lea stdin podría bloquear hasta el timeout de 180 segundos. No reproducido.
- F3. `clone` lanza un proceso `git cat-file blob` por cada archivo (`pocketool_git.py:107`), hasta 10000 procesos, cada uno con su propio `timeout=180`. El tiempo total no está acotado, aunque cada llamada sí lo esté.
- F4. `clone` usa `TemporaryDirectory` sin `ignore_cleanup_errors` (línea 76). Si el antivirus retiene algún archivo de `.git` tras un error, la limpieza lanza `PermissionError` al salir del `with` y **sustituye** el `YitoError` original (por ejemplo, el de enlaces no admitidos).
- F5. `review()` decodifica `entry[3:]` como UTF-8 estricto (`:157`) y `Git.text` también (`:49`). Un nombre de archivo no UTF-8 (posible en repositorios creados en Linux) lanza `UnicodeDecodeError`, que no es `YitoError`, y la UI lo muestra como error genérico.
- F6. `commit()` adquiere el lock de autoría pero no `mutation.lock` antes de `add` y `commit`, mientras `Configuration` y `update` sí usan `mutation.lock`. Un `update` simultáneo sobre el mismo paquete no se bloquea con `commit`.
- F7. `commit()` deja el repositorio con archivos preparados si `add` tiene éxito y `commit --only` falla (por ejemplo, por identidad no configurada). El original lo documenta como esperado en `ARCHITECTURE.md`, pero el mensaje de error es el de Git, sin orientar al usuario.
