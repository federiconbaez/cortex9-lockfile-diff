//! Parsers de Cargo.lock, package-lock.json, poetry.lock y go.mod hacia `LockGraph`.
use crate::domain::graph::{Ecosystem, LockGraph, Package, PkgId};
use crate::ports::{LockInput, LockParser, PortError};
use std::collections::{BTreeMap, BTreeSet};

fn err(e: impl std::fmt::Display) -> PortError {
    PortError(e.to_string())
}

/// Elige el parser por nombre de archivo.
pub struct AutoParser;

impl LockParser for AutoParser {
    fn parse(&self, input: &LockInput) -> Result<LockGraph, PortError> {
        let base = input
            .file_name
            .rsplit('/')
            .next()
            .unwrap_or(&input.file_name);
        match base {
            "Cargo.lock" => parse_cargo(&input.contents),
            "package-lock.json" | "npm-shrinkwrap.json" => parse_npm(&input.contents),
            "poetry.lock" => parse_poetry(&input.contents, input.manifest.as_deref()),
            "go.mod" => parse_gomod(&input.contents),
            other => Err(PortError(format!(
                "formato no soportado: {other} (Cargo.lock, package-lock.json, poetry.lock, go.mod)"
            ))),
        }
    }
}

// ---------- Cargo ----------

pub fn parse_cargo(src: &str) -> Result<LockGraph, PortError> {
    let v: toml::Value = toml::from_str(src).map_err(|e| PortError(format!("Cargo.lock: {e}")))?;
    let pkgs = v
        .get("package")
        .and_then(|p| p.as_array())
        .ok_or_else(|| err("Cargo.lock sin [[package]]"))?;
    struct Raw {
        id: PkgId,
        member: bool,
        deps: Vec<(String, Option<String>)>,
    }
    let mut raws = Vec::new();
    for p in pkgs {
        let name = p
            .get("name")
            .and_then(|x| x.as_str())
            .ok_or_else(|| err("paquete sin name"))?;
        let version = p
            .get("version")
            .and_then(|x| x.as_str())
            .ok_or_else(|| err("paquete sin version"))?;
        let member = p.get("source").is_none();
        let deps = p
            .get("dependencies")
            .and_then(|d| d.as_array())
            .map(|a| {
                a.iter()
                    .filter_map(|d| d.as_str())
                    .map(|d| {
                        let mut it = d.split_whitespace();
                        let n = it.next().unwrap_or_default().to_string();
                        (n, it.next().map(str::to_string))
                    })
                    .collect()
            })
            .unwrap_or_default();
        raws.push(Raw {
            id: PkgId::new(name, version),
            member,
            deps,
        });
    }
    let mut by_name: BTreeMap<&str, Vec<&PkgId>> = BTreeMap::new();
    for r in &raws {
        by_name.entry(r.id.name.as_str()).or_default().push(&r.id);
    }
    let resolve = |n: &str, v: &Option<String>| -> Result<PkgId, PortError> {
        let cands = by_name
            .get(n)
            .ok_or_else(|| PortError(format!("dependencia sin paquete: {n}")))?;
        match v {
            Some(v) => cands.iter().find(|c| &c.version == v).map(|c| (*c).clone()),
            None if cands.len() == 1 => Some(cands[0].clone()),
            None => None,
        }
        .ok_or_else(|| PortError(format!("dependencia ambigua o ausente: {n} {v:?}")))
    };
    let members: BTreeSet<PkgId> = raws
        .iter()
        .filter(|r| r.member)
        .map(|r| r.id.clone())
        .collect();
    let mut g = LockGraph::new(Ecosystem::Cargo);
    for r in &raws {
        let deps: BTreeSet<PkgId> = r
            .deps
            .iter()
            .map(|(n, v)| resolve(n, v))
            .collect::<Result<_, _>>()?;
        if r.member {
            g.roots
                .extend(deps.into_iter().filter(|d| !members.contains(d)));
        } else {
            g.packages.insert(
                r.id.clone(),
                Package {
                    deps,
                    install_script: false,
                },
            );
        }
    }
    // Los miembros del workspace no son dependencias: se quitan de las aristas.
    for p in g.packages.values_mut() {
        p.deps.retain(|d| !members.contains(d));
    }
    Ok(g)
}

// ---------- npm ----------

fn npm_name(path: &str) -> &str {
    path.rsplit_once("node_modules/")
        .map(|(_, n)| n)
        .unwrap_or(path)
}

fn npm_parent(path: &str) -> &str {
    path.rsplit_once("/node_modules/")
        .map(|(p, _)| p)
        .unwrap_or("")
}

pub fn parse_npm(src: &str) -> Result<LockGraph, PortError> {
    let v: serde_json::Value =
        serde_json::from_str(src).map_err(|e| PortError(format!("package-lock.json: {e}")))?;
    let pkgs = v
        .get("packages")
        .and_then(|p| p.as_object())
        .ok_or_else(|| {
            err("package-lock.json sin \"packages\" (se requiere lockfileVersion 2 o 3)")
        })?;
    let id_of = |path: &str| -> Option<PkgId> {
        let p = pkgs.get(path)?;
        let ver = p.get("version")?.as_str()?;
        Some(PkgId::new(npm_name(path), ver))
    };
    // Resolución de Node: buscar `node_modules/<dep>` desde el directorio actual hacia arriba.
    let resolve = |from: &str, dep: &str| -> Option<PkgId> {
        let mut base = from;
        loop {
            let cand = if base.is_empty() {
                format!("node_modules/{dep}")
            } else {
                format!("{base}/node_modules/{dep}")
            };
            if pkgs.contains_key(&cand) {
                return id_of(&cand);
            }
            if base.is_empty() {
                return None;
            }
            base = npm_parent(base);
        }
    };
    let dep_names = |p: &serde_json::Value, keys: &[&str]| -> Vec<String> {
        keys.iter()
            .filter_map(|k| p.get(*k).and_then(|d| d.as_object()))
            .flat_map(|o| o.keys().cloned())
            .collect()
    };
    let mut g = LockGraph::new(Ecosystem::Npm);
    for (path, p) in pkgs {
        if path.is_empty() || p.get("link").and_then(|l| l.as_bool()) == Some(true) {
            continue;
        }
        let Some(id) = id_of(path) else { continue };
        let deps = dep_names(
            p,
            &["dependencies", "optionalDependencies", "peerDependencies"],
        )
        .iter()
        .filter_map(|d| resolve(path, d))
        .collect();
        let install_script = p
            .get("hasInstallScript")
            .and_then(|x| x.as_bool())
            .unwrap_or(false);
        let e = g.packages.entry(id).or_default();
        e.deps.extend::<BTreeSet<PkgId>>(deps);
        e.install_script |= install_script;
    }
    if let Some(root) = pkgs.get("") {
        for d in dep_names(
            root,
            &["dependencies", "devDependencies", "optionalDependencies"],
        ) {
            if let Some(id) = resolve("", &d) {
                g.roots.insert(id);
            }
        }
    }
    Ok(g)
}

// ---------- Poetry ----------

fn pep503(n: &str) -> String {
    n.to_ascii_lowercase().replace(['_', '.'], "-")
}

fn manifest_roots(manifest: &str) -> Result<BTreeSet<String>, PortError> {
    let v: toml::Value =
        toml::from_str(manifest).map_err(|e| PortError(format!("pyproject.toml: {e}")))?;
    let mut out = BTreeSet::new();
    let poetry = v.get("tool").and_then(|t| t.get("poetry"));
    let mut tables = Vec::new();
    if let Some(p) = poetry {
        tables.extend(p.get("dependencies"));
        tables.extend(p.get("dev-dependencies"));
        if let Some(groups) = p.get("group").and_then(|g| g.as_table()) {
            tables.extend(groups.values().filter_map(|g| g.get("dependencies")));
        }
    }
    for t in tables.into_iter().filter_map(|t| t.as_table()) {
        out.extend(
            t.keys()
                .filter(|k| k.as_str() != "python")
                .map(|k| pep503(k)),
        );
    }
    if let Some(deps) = v
        .get("project")
        .and_then(|p| p.get("dependencies"))
        .and_then(|d| d.as_array())
    {
        for d in deps.iter().filter_map(|d| d.as_str()) {
            let name: String = d
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || "-_.".contains(*c))
                .collect();
            if !name.is_empty() {
                out.insert(pep503(&name));
            }
        }
    }
    Ok(out)
}

pub fn parse_poetry(src: &str, manifest: Option<&str>) -> Result<LockGraph, PortError> {
    let v: toml::Value = toml::from_str(src).map_err(|e| PortError(format!("poetry.lock: {e}")))?;
    let pkgs = v
        .get("package")
        .and_then(|p| p.as_array())
        .ok_or_else(|| err("poetry.lock sin [[package]]"))?;
    let mut ids: BTreeMap<String, PkgId> = BTreeMap::new();
    let mut raw: Vec<(PkgId, Vec<String>)> = Vec::new();
    for p in pkgs {
        let name = pep503(
            p.get("name")
                .and_then(|x| x.as_str())
                .ok_or_else(|| err("paquete sin name"))?,
        );
        let ver = p
            .get("version")
            .and_then(|x| x.as_str())
            .ok_or_else(|| err("paquete sin version"))?;
        let id = PkgId::new(name.clone(), ver);
        let deps = p
            .get("dependencies")
            .and_then(|d| d.as_table())
            .map(|t| t.keys().map(|k| pep503(k)).collect())
            .unwrap_or_default();
        ids.insert(name, id.clone());
        raw.push((id, deps));
    }
    let mut g = LockGraph::new(Ecosystem::Poetry);
    let mut depended: BTreeSet<PkgId> = BTreeSet::new();
    for (id, deps) in raw {
        // Dependencias con marcadores de plataforma pueden no estar en el lock: se ignoran.
        let deps: BTreeSet<PkgId> = deps.iter().filter_map(|d| ids.get(d).cloned()).collect();
        depended.extend(deps.iter().cloned());
        g.packages.insert(
            id,
            Package {
                deps,
                install_script: false,
            },
        );
    }
    g.roots = match manifest {
        Some(m) => manifest_roots(m)?
            .iter()
            .filter_map(|n| ids.get(n).cloned())
            .collect(),
        // Sin manifiesto: raíces = paquetes de los que nadie depende.
        None => g
            .packages
            .keys()
            .filter(|id| !depended.contains(*id))
            .cloned()
            .collect(),
    };
    Ok(g)
}

// ---------- go.mod ----------

pub fn parse_gomod(src: &str) -> Result<LockGraph, PortError> {
    let mut g = LockGraph::new(Ecosystem::Go);
    g.has_edges = false;
    let mut in_block = false;
    let mut saw_module = false;
    for raw in src.lines() {
        let (code, comment) = match raw.split_once("//") {
            Some((c, m)) => (c.trim(), m.trim()),
            None => (raw.trim(), ""),
        };
        let indirect = comment.split_whitespace().next() == Some("indirect");
        if code.starts_with("module ") {
            saw_module = true;
        }
        let entry = if in_block {
            if code == ")" {
                in_block = false;
                continue;
            }
            code
        } else if code == "require (" {
            in_block = true;
            continue;
        } else if let Some(rest) = code.strip_prefix("require ") {
            rest.trim()
        } else {
            continue;
        };
        let mut it = entry.split_whitespace();
        let (Some(path), Some(ver)) = (it.next(), it.next()) else {
            continue;
        };
        let id = PkgId::new(path, ver);
        g.packages.insert(id.clone(), Package::default());
        if !indirect {
            g.roots.insert(id);
        }
    }
    if !saw_module {
        return Err(err("go.mod sin directiva module"));
    }
    Ok(g)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn npm_nested_resolution_prefers_closest() {
        let lock = r#"{"lockfileVersion":3,"packages":{
            "":{"dependencies":{"a":"^1","b":"^1"}},
            "node_modules/a":{"version":"1.0.0","dependencies":{"c":"^2"}},
            "node_modules/a/node_modules/c":{"version":"2.0.0"},
            "node_modules/b":{"version":"1.0.0","dependencies":{"c":"^1"}},
            "node_modules/c":{"version":"1.5.0","hasInstallScript":true}}}"#;
        let g = parse_npm(lock).unwrap();
        let a = &g.packages[&PkgId::new("a", "1.0.0")];
        assert!(a.deps.contains(&PkgId::new("c", "2.0.0")));
        let b = &g.packages[&PkgId::new("b", "1.0.0")];
        assert!(b.deps.contains(&PkgId::new("c", "1.5.0")));
        assert!(g.packages[&PkgId::new("c", "1.5.0")].install_script);
        assert_eq!(g.roots.len(), 2);
    }

    #[test]
    fn npm_scoped_names() {
        assert_eq!(npm_name("node_modules/@scope/pkg"), "@scope/pkg");
        assert_eq!(npm_name("node_modules/x/node_modules/@s/y"), "@s/y");
        assert_eq!(
            npm_parent("node_modules/x/node_modules/@s/y"),
            "node_modules/x"
        );
    }

    #[test]
    fn cargo_members_become_roots_not_packages() {
        let lock = r#"
version = 4
[[package]]
name = "app"
version = "0.1.0"
dependencies = ["serde", "rand 0.8.5"]
[[package]]
name = "serde"
version = "1.0.200"
source = "registry+https://github.com/rust-lang/crates.io-index"
[[package]]
name = "rand"
version = "0.8.5"
source = "registry+https://github.com/rust-lang/crates.io-index"
dependencies = ["rand_core 0.6.4"]
[[package]]
name = "rand_core"
version = "0.6.4"
source = "registry+https://github.com/rust-lang/crates.io-index"
[[package]]
name = "rand"
version = "0.9.0"
source = "registry+https://github.com/rust-lang/crates.io-index"
"#;
        let g = parse_cargo(lock).unwrap();
        assert!(!g.packages.keys().any(|k| k.name == "app"));
        assert_eq!(
            g.roots,
            [PkgId::new("serde", "1.0.200"), PkgId::new("rand", "0.8.5")].into()
        );
    }

    #[test]
    fn cargo_ambiguous_dependency_is_error() {
        let lock = r#"
[[package]]
name = "app"
version = "0.1.0"
dependencies = ["rand"]
[[package]]
name = "rand"
version = "0.8.5"
source = "registry+x"
[[package]]
name = "rand"
version = "0.9.0"
source = "registry+x"
"#;
        assert!(parse_cargo(lock).is_err());
    }

    #[test]
    fn poetry_roots_from_manifest_or_heuristic() {
        let lock = r#"
[[package]]
name = "Requests"
version = "2.31.0"
[package.dependencies]
urllib3 = ">=1.21.1,<3"
[[package]]
name = "urllib3"
version = "2.2.1"
"#;
        let m = "[tool.poetry.dependencies]\npython = \"^3.11\"\nrequests = \"^2.31\"\n";
        let g = parse_poetry(lock, Some(m)).unwrap();
        assert_eq!(g.roots, [PkgId::new("requests", "2.31.0")].into());
        let g2 = parse_poetry(lock, None).unwrap();
        assert_eq!(g2.roots, g.roots);
        let pep = "[project]\ndependencies = [\"urllib3>=2\", \"Requests[socks]~=2.31\"]\n";
        assert_eq!(parse_poetry(lock, Some(pep)).unwrap().roots.len(), 2);
    }

    #[test]
    fn gomod_direct_and_indirect() {
        let m = "module x\n\ngo 1.22\n\nrequire github.com/a/b v1.2.0\nrequire (\n\tgolang.org/x/sys v0.20.0 // indirect\n\tgithub.com/c/d v0.3.1\n)\n";
        let g = parse_gomod(m).unwrap();
        assert_eq!(g.packages.len(), 3);
        assert_eq!(g.roots.len(), 2);
        assert!(!g.has_edges);
        assert!(parse_gomod("require a v1").is_err());
    }

    #[test]
    fn unknown_format() {
        let i = LockInput {
            file_name: "yarn.lock".into(),
            contents: String::new(),
            manifest: None,
        };
        assert!(AutoParser.parse(&i).unwrap_err().0.contains("no soportado"));
    }
}
