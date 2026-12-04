//! Fixtures golden: cada par old/new produce exactamente `expected.txt` (revisado a mano).
use lockfile_diff::adapters::parsers::AutoParser;
use lockfile_diff::adapters::render::{Json, Markdown, Text};
use lockfile_diff::adapters::source::FsOrGit;
use lockfile_diff::app::compare;
use std::path::{Path, PathBuf};
use std::process::Command;

fn cases() -> Vec<(PathBuf, String)> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let mut v: Vec<(PathBuf, String)> = std::fs::read_dir(&root)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.is_dir())
        .map(|p| {
            let f = std::fs::read_dir(p.join("new"))
                .unwrap()
                .map(|e| e.unwrap().file_name().into_string().unwrap())
                .find(|n| n != "pyproject.toml")
                .unwrap();
            (p, f)
        })
        .collect();
    v.sort();
    v
}

#[test]
fn all_fixture_pairs_match_golden_and_are_attributed() {
    let cs = cases();
    assert_eq!(cs.len(), 9);
    for (dir, file) in cs {
        let src = FsOrGit { repo: dir.clone() };
        let out = compare(
            &src,
            &AutoParser,
            &Text,
            &format!("old/{file}"),
            &format!("new/{file}"),
            &[],
        )
        .unwrap();
        let golden = std::fs::read_to_string(dir.join("expected.txt")).unwrap();
        assert_eq!(out.output, golden, "golden distinto en {}", dir.display());
        if out.report.attribution {
            assert_eq!(out.report.summary.unattributed, 0, "{}", dir.display());
        }
    }
}

#[test]
fn markdown_golden_for_pr_comment() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/cargo-tokio-minor");
    let src = FsOrGit { repo: dir.clone() };
    let out = compare(
        &src,
        &AutoParser,
        &Markdown,
        "old/Cargo.lock",
        "new/Cargo.lock",
        &[],
    )
    .unwrap();
    assert_eq!(
        out.output,
        std::fs::read_to_string(dir.join("expected.md")).unwrap()
    );
}

#[test]
fn json_is_machine_readable() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/npm-install-script");
    let src = FsOrGit { repo: dir };
    let out = compare(
        &src,
        &AutoParser,
        &Json,
        "old/package-lock.json",
        "new/package-lock.json",
        &[],
    )
    .unwrap();
    let v: serde_json::Value = serde_json::from_str(&out.output).unwrap();
    assert_eq!(v["summary"]["added"], 6);
    assert_eq!(v["alerts"][0]["alert"], "install-script");
    assert_eq!(v["changes"][0]["kind"], "added");
}

fn git(dir: &Path, args: &[&str]) {
    let st = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args([
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@t",
            "-c",
            "commit.gpgsign=false",
        ])
        .args(args)
        .status()
        .unwrap();
    assert!(st.success(), "git {args:?}");
}

#[test]
fn git_revision_mode_and_exit_codes() {
    let fx = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/poetry-urllib3-major");
    let tmp = std::env::temp_dir().join(format!("lfd-git-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).unwrap();
    git(&tmp, &["init", "-q"]);
    for f in ["poetry.lock", "pyproject.toml"] {
        std::fs::copy(fx.join("old").join(f), tmp.join(f)).unwrap();
    }
    git(&tmp, &["add", "."]);
    git(&tmp, &["commit", "-qm", "base"]);
    std::fs::copy(fx.join("new/poetry.lock"), tmp.join("poetry.lock")).unwrap();

    let bin = env!("CARGO_BIN_EXE_lockfile-diff");
    let run = |extra: &[&str]| {
        Command::new(bin)
            .arg("--repo")
            .arg(&tmp)
            .args(["HEAD:poetry.lock", "poetry.lock"])
            .args(extra)
            .output()
            .unwrap()
    };
    let ok = run(&[]);
    assert_eq!(ok.status.code(), Some(0));
    assert_eq!(
        String::from_utf8(ok.stdout).unwrap(),
        std::fs::read_to_string(fx.join("expected.txt")).unwrap()
    );
    assert_eq!(run(&["--fail-on", "breaking"]).status.code(), Some(2));
    assert_eq!(
        run(&["--fail-on", "install-script,duplicate"])
            .status
            .code(),
        Some(0)
    );
    assert_eq!(run(&["--fail-on", "nope"]).status.code(), Some(1));
    let missing = Command::new(bin)
        .arg("--repo")
        .arg(&tmp)
        .args(["HEAD:nada.lock", "poetry.lock"])
        .output()
        .unwrap();
    assert_eq!(missing.status.code(), Some(1));
    let _ = std::fs::remove_dir_all(&tmp);
}
