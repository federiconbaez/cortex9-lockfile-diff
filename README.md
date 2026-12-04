# cortex9-lockfile-diff

Un **diff semántico de lockfiles**. Explica qué dependencia directa trajo cada cambio transitivo y avisa de lo que importa revisar: saltos incompatibles, *install scripts* nuevos y versiones duplicadas.

Soporta `Cargo.lock`, `package-lock.json` (v2/v3), `poetry.lock` y `go.mod`.

```bash
cargo install --git https://github.com/federiconbaez/cortex9-lockfile-diff
lockfile-diff origin/main:Cargo.lock Cargo.lock
```

## El problema

Si un PR sube `tokio`, el diff de `Cargo.lock` muestra cientos de líneas y no responde las preguntas de revisión: ¿qué cambió de verdad?, ¿por qué apareció `wasi`?, ¿alguna transitiva saltó de versión major?

```
2 altas · 0 bajas · 3 subidas · 0 bajadas — 1 directas, 4 transitivas

directas:
  ↑ tokio 1.36.0 → 1.40.0 (minor)

por tokio@1.40.0:
  ↑ libc 0.2.153 → 0.2.158 (patch)
  ↑ mio 0.8.11 → 1.0.2 (major)
  + socket2 0.5.7
  + wasi 0.11.0+wasi-snapshot-preview1

alertas:
  ! salto incompatible: mio 0.8.11 → 1.0.2
```

## Cómo funciona

1. Cada formato se convierte en un **grafo resuelto** `nombre@versión → dependencias`. Las raíces son las dependencias directas del proyecto. Según el formato:
   - **Cargo:** los miembros del workspace son los paquetes sin `source`; sus dependencias son las raíces. Las referencias ambiguas (`rand` cuando hay dos versiones) se reportan como error en lugar de adivinar.
   - **npm:** las dependencias se resuelven igual que en Node. `node_modules/a/node_modules/c` le gana a `node_modules/c` cuando lo pide `a`. También se leen `hasInstallScript` y los paquetes con scope.
   - **Poetry:** las raíces salen de `pyproject.toml` (Poetry o PEP 621). Si no está, se usan los paquetes de los que nadie depende. Los nombres se normalizan según PEP 503.
   - **go.mod:** no registra el grafo. Lo `// indirect` se informa como transitivo **sin atribuir**, sin inventar una causa.
2. **Diff por nombre.** Una sola versión que pasa a otra se informa como subida o bajada, con el tipo de salto. Cualquier otro caso se informa como altas y bajas de versiones concretas.
3. **Atribución.** Se hace un BFS desde cada raíz. Cada cambio queda atribuido a *todas* las raíces que lo alcanzan, junto con el camino más corto (`tokio@1.40.0 > mio@1.0.2 > wasi@…`). Las altas y los cambios se buscan en el grafo nuevo; las bajas, en el viejo.
4. **Alertas.**
   - `breaking`: salto major, o minor en 0.x, o patch en 0.0.x. Es la semántica caret de Cargo y npm.
   - `install-script`: un paquete nuevo o actualizado que trae un script de instalación.
   - `duplicate`: un nombre que pasó a tener más versiones que antes.

## Uso

```bash
lockfile-diff OLD NEW [--format text|md|json] [--fail-on breaking,install-script,duplicate] [--repo DIR]
```

- `OLD` y `NEW` pueden ser una ruta o `REV:ruta`, por ejemplo `origin/main:package-lock.json`, que se lee con `git show`.
- `--format md` genera un comentario listo para el PR, con las transitivas plegadas en `<details>`.
- Códigos de salida: `0` si todo está bien, `2` si apareció alguna alerta de `--fail-on` y `1` ante un error de uso o de parseo.

Ejemplo en GitHub Actions:

```yaml
- run: cargo install --git https://github.com/federiconbaez/cortex9-lockfile-diff
- run: lockfile-diff "origin/${{ github.base_ref }}:Cargo.lock" Cargo.lock --format md --fail-on install-script >> "$GITHUB_STEP_SUMMARY"
```

## Arquitectura (hexagonal)

```
 main.rs (clap) ──► app::compare ──► domain::diff (puro: grafo, semver, atribución, alertas)
                       │   ▲
          puertos:  Source  LockParser  Renderer
                       │       │           │
      adaptadores: FsOrGit  AutoParser   Text · Markdown · Json
                  (disco,  (Cargo, npm,
                  git show) Poetry, go.mod)
```

`scripts/check-hexagonal.sh` corre en CI y falla si `src/domain` importa I/O o capas externas.

## Verificación

- **22 tests** en total:
  - dominio: semver, alcanzabilidad, diff y alertas;
  - parsers: resolución anidada de npm, scopes, ambigüedad en Cargo, raíces de Poetry y go.mod;
  - integración.
- **9 pares golden** en `tests/fixtures`: 3 de Cargo, 3 de npm, 2 de Poetry y 1 de Go, con la salida revisada a mano. En todos los formatos que tienen grafo, el 100 % de los cambios transitivos queda atribuido.
- **Modo git**, probado sobre un repositorio temporal real (`HEAD:poetry.lock` contra el árbol de trabajo), junto con los códigos de salida 0, 1 y 2.
- **`make demo`** imprime el comentario Markdown, el caso de npm con *install script* y comprueba que el gate de CI devuelva 2.

## Límites

- Las versiones calendario (`certifi 2024.2.2`, `packaging 23 → 24`) se interpretan como semver, así que el salto de año aparece como major.
- Los paquetes locales sin `source` en Cargo se tratan como miembros del workspace.
- Ni `yarn.lock` ni `pnpm-lock.yaml` están soportados todavía.
- En go.mod no hay atribución porque el formato no guarda el grafo. Para obtenerla habría que integrar `go mod graph`.
