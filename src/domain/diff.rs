use super::graph::{Ecosystem, LockGraph, PkgId, Reach};
use super::semver::{bump, compare, Bump};
use serde::Serialize;
use std::collections::BTreeSet;

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum ChangeKind {
    Added {
        version: String,
    },
    Removed {
        version: String,
    },
    Upgraded {
        from: String,
        to: String,
        bump: Bump,
    },
    Downgraded {
        from: String,
        to: String,
        bump: Bump,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Change {
    pub name: String,
    #[serde(flatten)]
    pub kind: ChangeKind,
    pub direct: bool,
    /// Dependencias directas que explican el cambio (vacío si es directo o si no hay grafo).
    pub caused_by: Vec<String>,
    /// Camino más corto raíz → paquete, como `a@1 > b@2 > c@3`.
    pub why: Option<String>,
    pub breaking: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "alert", rename_all = "kebab-case")]
pub enum Alert {
    Breaking {
        name: String,
        from: String,
        to: String,
    },
    InstallScript {
        package: String,
    },
    Duplicate {
        name: String,
        versions: Vec<String>,
    },
}

impl Alert {
    pub fn code(&self) -> &'static str {
        match self {
            Alert::Breaking { .. } => "breaking",
            Alert::InstallScript { .. } => "install-script",
            Alert::Duplicate { .. } => "duplicate",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Summary {
    pub added: usize,
    pub removed: usize,
    pub upgraded: usize,
    pub downgraded: usize,
    pub direct: usize,
    pub transitive: usize,
    pub unattributed: usize,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Report {
    pub ecosystem: Ecosystem,
    pub attribution: bool,
    pub summary: Summary,
    pub changes: Vec<Change>,
    pub alerts: Vec<Alert>,
}

fn path_str(r: Option<&Reach>) -> Option<String> {
    r.filter(|r| r.path.len() > 1).map(|r| {
        r.path
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join(" > ")
    })
}

pub fn diff(old: &LockGraph, new: &LockGraph) -> Report {
    let ov = old.versions_by_name();
    let nv = new.versions_by_name();
    let (oreach, nreach) = (old.reachability(), new.reachability());
    let old_roots: BTreeSet<&str> = old.roots.iter().map(|r| r.name.as_str()).collect();
    let new_roots: BTreeSet<&str> = new.roots.iter().map(|r| r.name.as_str()).collect();
    let attribution = old.has_edges && new.has_edges;

    let mut changes = Vec::new();
    let names: BTreeSet<&str> = ov.keys().chain(nv.keys()).copied().collect();
    for name in names {
        let a: BTreeSet<&str> = ov
            .get(name)
            .map(|v| v.iter().copied().collect())
            .unwrap_or_default();
        let b: BTreeSet<&str> = nv
            .get(name)
            .map(|v| v.iter().copied().collect())
            .unwrap_or_default();
        let mut gone: Vec<&str> = a.difference(&b).copied().collect();
        let mut came: Vec<&str> = b.difference(&a).copied().collect();
        gone.sort_by(|x, y| compare(x, y));
        came.sort_by(|x, y| compare(x, y));
        let mut kinds = Vec::new();
        // Emparejar como actualización sólo el caso 1→1; lo demás es alta/baja de versiones concretas.
        if gone.len() == 1 && came.len() == 1 {
            let (f, t) = (gone[0].to_string(), came[0].to_string());
            let (bmp, brk) = bump(&f, &t);
            let up = compare(&f, &t).is_lt();
            let id = PkgId::new(name, &t);
            let k = if up {
                ChangeKind::Upgraded {
                    from: f,
                    to: t,
                    bump: bmp,
                }
            } else {
                ChangeKind::Downgraded {
                    from: f,
                    to: t,
                    bump: bmp,
                }
            };
            kinds.push((k, id, true, brk));
        } else {
            for v in &gone {
                kinds.push((
                    ChangeKind::Removed {
                        version: v.to_string(),
                    },
                    PkgId::new(name, *v),
                    false,
                    false,
                ));
            }
            for v in &came {
                kinds.push((
                    ChangeKind::Added {
                        version: v.to_string(),
                    },
                    PkgId::new(name, *v),
                    true,
                    false,
                ));
            }
        }
        for (kind, id, in_new, breaking) in kinds {
            let (reach, roots_set) = if in_new {
                (nreach.get(&id), &new_roots)
            } else {
                (oreach.get(&id), &old_roots)
            };
            let direct = roots_set.contains(name);
            let caused_by = if direct || !attribution {
                Vec::new()
            } else {
                reach
                    .map(|r| r.roots.iter().map(ToString::to_string).collect())
                    .unwrap_or_default()
            };
            let why = if direct || !attribution {
                None
            } else {
                path_str(reach)
            };
            changes.push(Change {
                name: name.to_string(),
                kind,
                direct,
                caused_by,
                why,
                breaking,
            });
        }
    }

    let mut alerts = Vec::new();
    for c in &changes {
        if let (
            true,
            ChangeKind::Upgraded { from, to, .. } | ChangeKind::Downgraded { from, to, .. },
        ) = (c.breaking, &c.kind)
        {
            alerts.push(Alert::Breaking {
                name: c.name.clone(),
                from: from.clone(),
                to: to.clone(),
            });
        }
    }
    for (id, p) in &new.packages {
        let had = old
            .packages
            .get(id)
            .map(|o| o.install_script)
            .unwrap_or(false);
        if p.install_script && !had {
            alerts.push(Alert::InstallScript {
                package: id.to_string(),
            });
        }
    }
    for (name, vs) in &nv {
        let before = ov.get(name).map(Vec::len).unwrap_or(0);
        if vs.len() > 1 && vs.len() > before {
            let mut versions: Vec<String> = vs.iter().map(|s| s.to_string()).collect();
            versions.sort_by(|x, y| compare(x, y));
            alerts.push(Alert::Duplicate {
                name: name.to_string(),
                versions,
            });
        }
    }

    let count = |f: fn(&ChangeKind) -> bool| changes.iter().filter(|c| f(&c.kind)).count();
    let summary = Summary {
        added: count(|k| matches!(k, ChangeKind::Added { .. })),
        removed: count(|k| matches!(k, ChangeKind::Removed { .. })),
        upgraded: count(|k| matches!(k, ChangeKind::Upgraded { .. })),
        downgraded: count(|k| matches!(k, ChangeKind::Downgraded { .. })),
        direct: changes.iter().filter(|c| c.direct).count(),
        transitive: changes.iter().filter(|c| !c.direct).count(),
        unattributed: changes
            .iter()
            .filter(|c| !c.direct && c.caused_by.is_empty())
            .count(),
    };
    Report {
        ecosystem: new.ecosystem,
        attribution,
        summary,
        changes,
        alerts,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::graph::Package;

    type Node<'a> = (&'a str, &'a str, &'a [(&'a str, &'a str)]);

    fn graph(edges: &[Node], roots: &[(&str, &str)]) -> LockGraph {
        let mut g = LockGraph::new(Ecosystem::Cargo);
        for (n, v, deps) in edges {
            g.packages.insert(
                PkgId::new(*n, *v),
                Package {
                    deps: deps.iter().map(|(a, b)| PkgId::new(*a, *b)).collect(),
                    install_script: false,
                },
            );
        }
        g.roots = roots.iter().map(|(a, b)| PkgId::new(*a, *b)).collect();
        g
    }

    #[test]
    fn identity_is_empty() {
        let g = graph(
            &[("a", "1.0.0", &[("b", "1.0.0")]), ("b", "1.0.0", &[])],
            &[("a", "1.0.0")],
        );
        let r = diff(&g, &g);
        assert!(r.changes.is_empty() && r.alerts.is_empty());
    }

    #[test]
    fn transitive_upgrade_is_attributed() {
        let old = graph(
            &[("a", "1.0.0", &[("b", "0.3.0")]), ("b", "0.3.0", &[])],
            &[("a", "1.0.0")],
        );
        let new = graph(
            &[("a", "1.1.0", &[("b", "0.4.0")]), ("b", "0.4.0", &[])],
            &[("a", "1.1.0")],
        );
        let r = diff(&old, &new);
        let b = r.changes.iter().find(|c| c.name == "b").unwrap();
        assert!(!b.direct && b.breaking);
        assert_eq!(b.caused_by, ["a@1.1.0"]);
        assert_eq!(b.why.as_deref(), Some("a@1.1.0 > b@0.4.0"));
        assert_eq!(
            r.alerts,
            vec![Alert::Breaking {
                name: "b".into(),
                from: "0.3.0".into(),
                to: "0.4.0".into()
            }]
        );
        assert_eq!(r.summary.unattributed, 0);
    }

    #[test]
    fn new_duplicate_and_install_script() {
        let old = graph(
            &[("a", "1.0.0", &[("c", "1.0.0")]), ("c", "1.0.0", &[])],
            &[("a", "1.0.0")],
        );
        let mut new = graph(
            &[
                ("a", "1.0.0", &[("c", "1.0.0")]),
                ("x", "1.0.0", &[("c", "2.0.0")]),
                ("c", "1.0.0", &[]),
                ("c", "2.0.0", &[]),
            ],
            &[("a", "1.0.0"), ("x", "1.0.0")],
        );
        new.packages
            .get_mut(&PkgId::new("x", "1.0.0"))
            .unwrap()
            .install_script = true;
        let r = diff(&old, &new);
        assert!(r.alerts.contains(&Alert::Duplicate {
            name: "c".into(),
            versions: vec!["1.0.0".into(), "2.0.0".into()]
        }));
        assert!(r.alerts.contains(&Alert::InstallScript {
            package: "x@1.0.0".into()
        }));
        let c2 = r.changes.iter().find(|c| c.name == "c").unwrap();
        assert_eq!(
            c2.kind,
            ChangeKind::Added {
                version: "2.0.0".into()
            }
        );
        assert_eq!(c2.caused_by, ["x@1.0.0"]);
    }

    #[test]
    fn removal_attributed_in_old_graph_and_downgrade() {
        let old = graph(
            &[
                ("a", "2.0.0", &[("z", "1.0.0")]),
                ("z", "1.0.0", &[]),
                ("q", "1.2.0", &[]),
            ],
            &[("a", "2.0.0"), ("q", "1.2.0")],
        );
        let new = graph(
            &[("a", "2.0.0", &[]), ("q", "1.1.0", &[])],
            &[("a", "2.0.0"), ("q", "1.1.0")],
        );
        let r = diff(&old, &new);
        let z = r.changes.iter().find(|c| c.name == "z").unwrap();
        assert_eq!(z.caused_by, ["a@2.0.0"]);
        let q = r.changes.iter().find(|c| c.name == "q").unwrap();
        assert!(
            matches!(
                q.kind,
                ChangeKind::Downgraded {
                    bump: Bump::Minor,
                    ..
                }
            ) && q.direct
        );
    }

    #[test]
    fn without_edges_nothing_is_attributed() {
        let mut old = graph(
            &[("m", "v1.0.0", &[]), ("i", "v0.1.0", &[])],
            &[("m", "v1.0.0")],
        );
        let mut new = graph(
            &[("m", "v1.1.0", &[]), ("i", "v0.2.0", &[])],
            &[("m", "v1.1.0")],
        );
        old.has_edges = false;
        new.has_edges = false;
        let r = diff(&old, &new);
        assert!(!r.attribution);
        assert_eq!(r.summary.unattributed, 1);
    }
}
