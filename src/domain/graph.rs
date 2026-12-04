use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet, VecDeque};

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
pub struct PkgId {
    pub name: String,
    pub version: String,
}

impl PkgId {
    pub fn new(name: impl Into<String>, version: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            version: version.into(),
        }
    }
}

impl std::fmt::Display for PkgId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}@{}", self.name, self.version)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Ecosystem {
    Cargo,
    Npm,
    Poetry,
    Go,
}

#[derive(Clone, Debug, Default)]
pub struct Package {
    pub deps: BTreeSet<PkgId>,
    pub install_script: bool,
}

/// Grafo resuelto de un lockfile. `roots` son las dependencias directas del proyecto.
#[derive(Clone, Debug)]
pub struct LockGraph {
    pub ecosystem: Ecosystem,
    pub packages: BTreeMap<PkgId, Package>,
    pub roots: BTreeSet<PkgId>,
    /// `false` cuando el formato no registra aristas (go.mod): la atribución no es posible.
    pub has_edges: bool,
}

impl LockGraph {
    pub fn new(ecosystem: Ecosystem) -> Self {
        Self {
            ecosystem,
            packages: BTreeMap::new(),
            roots: BTreeSet::new(),
            has_edges: true,
        }
    }

    pub fn versions_by_name(&self) -> BTreeMap<&str, Vec<&str>> {
        let mut m: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
        for id in self.packages.keys() {
            m.entry(id.name.as_str())
                .or_default()
                .push(id.version.as_str());
        }
        m
    }

    /// Para cada paquete alcanzable: camino más corto desde alguna raíz y conjunto de raíces que lo alcanzan.
    pub fn reachability(&self) -> BTreeMap<PkgId, Reach> {
        let mut out: BTreeMap<PkgId, Reach> = BTreeMap::new();
        for root in &self.roots {
            let mut prev: BTreeMap<&PkgId, Option<&PkgId>> = BTreeMap::new();
            let mut q = VecDeque::new();
            prev.insert(root, None);
            q.push_back(root);
            while let Some(cur) = q.pop_front() {
                if let Some(p) = self.packages.get(cur) {
                    for d in &p.deps {
                        if !prev.contains_key(d) {
                            prev.insert(d, Some(cur));
                            q.push_back(d);
                        }
                    }
                }
            }
            for node in prev.keys() {
                let mut path = vec![(*node).clone()];
                let mut at = *node;
                while let Some(Some(p)) = prev.get(at) {
                    path.push((*p).clone());
                    at = p;
                }
                path.reverse();
                let e = out.entry((*node).clone()).or_insert_with(|| Reach {
                    roots: BTreeSet::new(),
                    path: path.clone(),
                });
                e.roots.insert(root.clone());
                if path.len() < e.path.len() || (path.len() == e.path.len() && path < e.path) {
                    e.path = path;
                }
            }
        }
        out
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reach {
    pub roots: BTreeSet<PkgId>,
    pub path: Vec<PkgId>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shortest_path_and_all_roots() {
        let mut g = LockGraph::new(Ecosystem::Cargo);
        let a = PkgId::new("a", "1");
        let b = PkgId::new("b", "1");
        let c = PkgId::new("c", "1");
        let d = PkgId::new("d", "1");
        g.packages.insert(
            a.clone(),
            Package {
                deps: [b.clone(), d.clone()].into(),
                install_script: false,
            },
        );
        g.packages.insert(
            b.clone(),
            Package {
                deps: [c.clone()].into(),
                install_script: false,
            },
        );
        g.packages.insert(
            d.clone(),
            Package {
                deps: [c.clone()].into(),
                install_script: false,
            },
        );
        g.packages.insert(c.clone(), Package::default());
        g.roots = [a.clone(), d.clone()].into();
        let r = g.reachability();
        assert_eq!(r[&c].roots, [a.clone(), d.clone()].into());
        assert_eq!(r[&c].path, vec![d.clone(), c.clone()]);
        assert_eq!(r[&b].path, vec![a, b]);
    }

    #[test]
    fn cycles_terminate() {
        let mut g = LockGraph::new(Ecosystem::Npm);
        let a = PkgId::new("a", "1");
        let b = PkgId::new("b", "1");
        g.packages.insert(
            a.clone(),
            Package {
                deps: [b.clone()].into(),
                install_script: false,
            },
        );
        g.packages.insert(
            b.clone(),
            Package {
                deps: [a.clone()].into(),
                install_script: false,
            },
        );
        g.roots = [a.clone()].into();
        assert_eq!(g.reachability().len(), 2);
    }
}
