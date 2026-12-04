//! Fuentes: archivo local o `REV:ruta` leído con `git show`.
use crate::ports::{LockInput, PortError, Source};
use std::path::Path;
use std::process::Command;

const POETRY_MANIFEST: &str = "pyproject.toml";

fn manifest_path(file: &str) -> Option<String> {
    let base = file.rsplit('/').next().unwrap_or(file);
    (base == "poetry.lock").then(|| match file.rsplit_once('/') {
        Some((dir, _)) => format!("{dir}/{POETRY_MANIFEST}"),
        None => POETRY_MANIFEST.to_string(),
    })
}

/// Lee del disco; si `spec` contiene `:` y no existe como archivo, lo interpreta como `REV:ruta` de git.
pub struct FsOrGit {
    pub repo: std::path::PathBuf,
}

impl FsOrGit {
    fn git_show(&self, rev: &str, path: &str) -> Result<String, PortError> {
        let out = Command::new("git")
            .arg("-C")
            .arg(&self.repo)
            .arg("show")
            .arg(format!("{rev}:{path}"))
            .output()
            .map_err(|e| PortError(format!("no se pudo ejecutar git: {e}")))?;
        if !out.status.success() {
            return Err(PortError(format!(
                "git show {rev}:{path}: {}",
                String::from_utf8_lossy(&out.stderr).trim()
            )));
        }
        String::from_utf8(out.stdout).map_err(|e| PortError(e.to_string()))
    }
}

impl Source for FsOrGit {
    fn read(&self, spec: &str) -> Result<LockInput, PortError> {
        let local = self.repo.join(spec);
        if Path::new(&local).is_file() {
            let contents =
                std::fs::read_to_string(&local).map_err(|e| PortError(format!("{spec}: {e}")))?;
            let manifest =
                manifest_path(spec).and_then(|m| std::fs::read_to_string(self.repo.join(m)).ok());
            return Ok(LockInput {
                file_name: spec.to_string(),
                contents,
                manifest,
            });
        }
        let Some((rev, path)) = spec.split_once(':') else {
            return Err(PortError(format!("{spec}: no existe")));
        };
        let contents = self.git_show(rev, path)?;
        let manifest = manifest_path(path).and_then(|m| self.git_show(rev, &m).ok());
        Ok(LockInput {
            file_name: path.to_string(),
            contents,
            manifest,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manifest_only_for_poetry() {
        assert_eq!(
            manifest_path("svc/poetry.lock").as_deref(),
            Some("svc/pyproject.toml")
        );
        assert_eq!(
            manifest_path("poetry.lock").as_deref(),
            Some("pyproject.toml")
        );
        assert_eq!(manifest_path("Cargo.lock"), None);
    }
}
