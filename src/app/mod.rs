//! Caso de uso: leer dos lockfiles, comparar, presentar y decidir el código de salida.
use crate::domain::diff::{diff, Report};
use crate::ports::{LockParser, PortError, Renderer, Source};

pub struct Outcome {
    pub report: Report,
    pub output: String,
    /// Alertas presentes que el usuario marcó como bloqueantes.
    pub blocking: Vec<String>,
}

pub fn compare(
    source: &dyn Source,
    parser: &dyn LockParser,
    renderer: &dyn Renderer,
    old_spec: &str,
    new_spec: &str,
    fail_on: &[String],
) -> Result<Outcome, PortError> {
    let old = parser.parse(&source.read(old_spec)?)?;
    let new = parser.parse(&source.read(new_spec)?)?;
    if old.ecosystem != new.ecosystem {
        return Err(PortError(format!(
            "ecosistemas distintos: {:?} vs {:?}",
            old.ecosystem, new.ecosystem
        )));
    }
    let report = diff(&old, &new);
    let output = renderer.render(&report);
    let mut blocking: Vec<String> = report
        .alerts
        .iter()
        .map(|a| a.code().to_string())
        .filter(|c| fail_on.contains(c))
        .collect();
    blocking.sort();
    blocking.dedup();
    Ok(Outcome {
        report,
        output,
        blocking,
    })
}
