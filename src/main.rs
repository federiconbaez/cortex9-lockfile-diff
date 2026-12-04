use clap::{Parser, ValueEnum};
use lockfile_diff::adapters::parsers::AutoParser;
use lockfile_diff::adapters::render::{Json, Markdown, Text};
use lockfile_diff::adapters::source::FsOrGit;
use lockfile_diff::app::compare;
use lockfile_diff::ports::Renderer;
use std::process::ExitCode;

#[derive(Clone, Copy, ValueEnum)]
enum Format {
    Text,
    Md,
    Json,
}

/// Diff semántico de lockfiles: qué dependencia directa trajo cada cambio transitivo.
///
/// Ejemplos:
///   lockfile-diff old/Cargo.lock Cargo.lock
///   lockfile-diff origin/main:package-lock.json package-lock.json --format md
///   lockfile-diff main:poetry.lock poetry.lock --fail-on breaking,install-script
#[derive(Parser)]
#[command(version, verbatim_doc_comment)]
struct Cli {
    /// Lockfile anterior: ruta o REV:ruta (git)
    old: String,
    /// Lockfile nuevo: ruta o REV:ruta (git)
    new: String,
    #[arg(long, value_enum, default_value = "text")]
    format: Format,
    /// Alertas que hacen salir con código 2: breaking, install-script, duplicate
    #[arg(long, value_delimiter = ',')]
    fail_on: Vec<String>,
    /// Directorio del repositorio (para rutas relativas y git)
    #[arg(long, default_value = ".")]
    repo: std::path::PathBuf,
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    for f in &cli.fail_on {
        if !["breaking", "install-script", "duplicate"].contains(&f.as_str()) {
            eprintln!("error: --fail-on desconocido: {f}");
            return ExitCode::from(1);
        }
    }
    let renderer: &dyn Renderer = match cli.format {
        Format::Text => &Text,
        Format::Md => &Markdown,
        Format::Json => &Json,
    };
    let source = FsOrGit { repo: cli.repo };
    match compare(
        &source,
        &AutoParser,
        renderer,
        &cli.old,
        &cli.new,
        &cli.fail_on,
    ) {
        Ok(out) => {
            print!("{}", out.output);
            if out.blocking.is_empty() {
                ExitCode::SUCCESS
            } else {
                eprintln!("bloqueado por: {}", out.blocking.join(", "));
                ExitCode::from(2)
            }
        }
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::from(1)
        }
    }
}
