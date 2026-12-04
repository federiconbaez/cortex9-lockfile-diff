# CONTRATO — cortex9-lockfile-diff

## Dolor
Un PR que toca `Cargo.lock`, `package-lock.json`, `poetry.lock` o `go.mod` muestra cientos de líneas cambiadas.
Nadie sabe qué dependencia directa trajo qué transitiva, si apareció un *install script*, si hubo un salto que rompe
compatibilidad o si quedaron versiones duplicadas.

## Dominio (puro)
- `LockGraph { ecosystem, packages, roots }`: paquetes `name@version` con aristas ya resueltas y raíces = dependencias directas.
- `diff(old, new) -> Report`:
  - por nombre: `Added`, `Removed`, `Upgraded`, `Downgraded` (con `Bump`: major/minor/patch/pre/otro) o cambio múltiple;
  - **atribución**: para cada cambio, el conjunto de dependencias directas desde las que es alcanzable
    (en el grafo nuevo para altas y cambios, en el viejo para bajas) y el camino más corto como explicación;
  - **alertas**: `Breaking` (major, o minor en 0.x, semántica Cargo/npm caret), `InstallScript` nuevo, `Duplicate` nuevo.
- `semver`: parse tolerante `MAJOR[.MINOR[.PATCH]][-pre][+build]`, con prefijo `v` (Go).

## Invariantes
1. `diff(g, g)` no tiene cambios ni alertas.
2. Todo cambio transitivo del grafo nuevo alcanzable desde una raíz queda atribuido a ≥ 1 raíz.
3. La salida es determinista (orden alfabético por nombre y versión).
4. El dominio no hace I/O: los parsers y la lectura de git son adaptadores.

## Puertos
- `LockParser`: `parse(file_name, contents) -> LockGraph`.
- `Source`: `read(spec) -> (file_name, contents)` donde `spec` es una ruta o `REV:ruta`.
- `Renderer`: `render(&Report) -> String`.

## Adaptadores
- Parsers: Cargo.lock (v3/v4), package-lock.json (v2/v3, resolución de `node_modules` anidados), poetry.lock (raíces desde `pyproject.toml` vecino si existe), go.mod (sin grafo: lo indirecto se informa como tal).
- Fuentes: sistema de archivos y `git show REV:ruta`.
- Render: texto, Markdown (para comentario de PR) y JSON.

## CLI
`lockfile-diff OLD NEW [--format text|md|json] [--fail-on breaking,install-script,duplicate]`
Código de salida: 0 sin alertas bloqueantes, 2 si alguna alerta de `--fail-on` aparece, 1 error de uso/parseo.

## Aceptación
- 9 pares de fixtures (3 Cargo, 3 npm, 2 Poetry, 1 Go) con salida golden revisada a mano; 100 % de cambios transitivos atribuidos.
- Modo git probado sobre un repositorio temporal real.
- `make demo` imprime el informe Markdown de un par Cargo y verifica `--fail-on` (código 2).
