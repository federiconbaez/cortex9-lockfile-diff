//! cortex9-lockfile-diff: diff semántico de lockfiles con atribución de cambios transitivos.
//!
//! Capas: `domain` (puro) ← `ports` (traits) ← `adapters` (parsers, git, render) ← `app`.
pub mod adapters;
pub mod app;
pub mod domain;
pub mod ports;
