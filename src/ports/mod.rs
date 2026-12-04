//! Puertos: entrada de lockfiles, parseo y presentación.
use crate::domain::diff::Report;
use crate::domain::graph::LockGraph;
use std::fmt;

#[derive(Debug, PartialEq, Eq)]
pub struct PortError(pub String);

impl fmt::Display for PortError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for PortError {}

/// Contenido de un lockfile y, si existe, el manifiesto vecino que declara las dependencias directas.
#[derive(Clone, Debug)]
pub struct LockInput {
    pub file_name: String,
    pub contents: String,
    pub manifest: Option<String>,
}

pub trait Source {
    /// `spec` es una ruta (`Cargo.lock`) o una revisión de git (`main:Cargo.lock`).
    fn read(&self, spec: &str) -> Result<LockInput, PortError>;
}

pub trait LockParser {
    fn parse(&self, input: &LockInput) -> Result<LockGraph, PortError>;
}

pub trait Renderer {
    fn render(&self, report: &Report) -> String;
}
