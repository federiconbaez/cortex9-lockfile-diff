//! Presentación del informe: texto para terminal, Markdown para comentarios de PR, JSON para máquinas.
use crate::domain::diff::{Alert, Change, ChangeKind, Report};
use crate::domain::semver::Bump;
use crate::ports::Renderer;
use std::collections::BTreeMap;
use std::fmt::Write;

fn bump_label(b: Bump) -> &'static str {
    match b {
        Bump::Major => "major",
        Bump::Minor => "minor",
        Bump::Patch => "patch",
        Bump::Pre => "pre",
        Bump::Other => "otro",
    }
}

fn change_label(c: &Change) -> String {
    match &c.kind {
        ChangeKind::Added { version } => format!("+ {} {}", c.name, version),
        ChangeKind::Removed { version } => format!("- {} {}", c.name, version),
        ChangeKind::Upgraded { from, to, bump } => {
            format!("↑ {} {} → {} ({})", c.name, from, to, bump_label(*bump))
        }
        ChangeKind::Downgraded { from, to, bump } => {
            format!("↓ {} {} → {} ({})", c.name, from, to, bump_label(*bump))
        }
    }
}

fn alert_label(a: &Alert) -> String {
    match a {
        Alert::Breaking { name, from, to } => format!("salto incompatible: {name} {from} → {to}"),
        Alert::InstallScript { package } => format!("install script nuevo: {package}"),
        Alert::Duplicate { name, versions } => {
            format!("versiones duplicadas: {name} ({})", versions.join(", "))
        }
    }
}

/// Agrupa los cambios transitivos por la dependencia directa que los causa.
fn by_cause(r: &Report) -> BTreeMap<String, Vec<&Change>> {
    let mut m: BTreeMap<String, Vec<&Change>> = BTreeMap::new();
    for c in r.changes.iter().filter(|c| !c.direct) {
        if c.caused_by.is_empty() {
            m.entry(String::new()).or_default().push(c);
        }
        for cause in &c.caused_by {
            m.entry(cause.clone()).or_default().push(c);
        }
    }
    m
}

fn summary_line(r: &Report) -> String {
    let s = &r.summary;
    format!(
        "{} altas · {} bajas · {} subidas · {} bajadas — {} directas, {} transitivas",
        s.added, s.removed, s.upgraded, s.downgraded, s.direct, s.transitive
    )
}

pub struct Text;

impl Renderer for Text {
    fn render(&self, r: &Report) -> String {
        let mut o = String::new();
        let _ = writeln!(o, "{}", summary_line(r));
        if r.changes.is_empty() {
            let _ = writeln!(o, "sin cambios de dependencias");
            return o;
        }
        let _ = writeln!(o, "\ndirectas:");
        for c in r.changes.iter().filter(|c| c.direct) {
            let _ = writeln!(o, "  {}", change_label(c));
        }
        for (cause, cs) in by_cause(r) {
            let title = if cause.is_empty() {
                "sin atribución".to_string()
            } else {
                format!("por {cause}")
            };
            let _ = writeln!(o, "\n{title}:");
            for c in cs {
                let _ = writeln!(o, "  {}", change_label(c));
            }
        }
        if !r.alerts.is_empty() {
            let _ = writeln!(o, "\nalertas:");
            for a in &r.alerts {
                let _ = writeln!(o, "  ! {}", alert_label(a));
            }
        }
        o
    }
}

pub struct Markdown;

impl Renderer for Markdown {
    fn render(&self, r: &Report) -> String {
        let mut o = String::new();
        let _ = writeln!(o, "### Cambios de dependencias ({:?})\n", r.ecosystem);
        let _ = writeln!(o, "{}\n", summary_line(r));
        if !r.alerts.is_empty() {
            let _ = writeln!(o, "> [!WARNING]");
            for a in &r.alerts {
                let _ = writeln!(o, "> - {}", alert_label(a));
            }
            let _ = writeln!(o);
        }
        let direct: Vec<&Change> = r.changes.iter().filter(|c| c.direct).collect();
        if !direct.is_empty() {
            let _ = writeln!(o, "| directa | cambio |\n|---|---|");
            for c in direct {
                let _ = writeln!(o, "| `{}` | {} |", c.name, change_label(c));
            }
            let _ = writeln!(o);
        }
        for (cause, cs) in by_cause(r) {
            let title = if cause.is_empty() {
                "Sin atribución (el formato no registra el grafo)".to_string()
            } else {
                format!("Traídas por `{cause}` ({})", cs.len())
            };
            let _ = writeln!(o, "<details><summary>{title}</summary>\n");
            for c in cs {
                match &c.why {
                    Some(w) => {
                        let _ = writeln!(o, "- {} — `{}`", change_label(c), w);
                    }
                    None => {
                        let _ = writeln!(o, "- {}", change_label(c));
                    }
                }
            }
            let _ = writeln!(o, "\n</details>\n");
        }
        o
    }
}

pub struct Json;

impl Renderer for Json {
    fn render(&self, r: &Report) -> String {
        serde_json::to_string_pretty(r).expect("el informe siempre es serializable") + "\n"
    }
}
