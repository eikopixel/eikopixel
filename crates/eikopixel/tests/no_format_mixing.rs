//! Structural dependency guard for the raster family's crate roles: the
//! super-model imports nothing format-specific, and the command fronts only
//! the format models (never a binding). Enforced by reading the sibling
//! manifests at test time so a stray dependency fails loudly.
use std::fs;
use std::path::{Path, PathBuf};

/// The raster format models. They live in their own repositories
/// (eikopixel/eikopixel-png, eikopixel/eikopixel-dib) and are consumed from
/// crates.io; the guard still names them so an edge to either is seen.
const FORMAT_CRATES: &[&str] = &["eikopixel-png", "eikopixel-dib"];
/// This workspace's crates, relative to the repository root.
const WORKSPACE_CRATES: &[&str] = &["eikopixel", "eikopixel-cli"];

fn crate_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("crate under workspace crates/")
        .to_path_buf()
}

fn manifest(crate_name: &str) -> String {
    fs::read_to_string(
        crate_root()
            .join("crates")
            .join(crate_name)
            .join("Cargo.toml"),
    )
    .unwrap_or_else(|error| panic!("{crate_name} manifest readable: {error}"))
}

fn declared_deps(crate_name: &str) -> Vec<String> {
    let text = manifest(crate_name);
    let mut deps = Vec::new();
    for line in text.lines() {
        let Some(key) = line.split('=').next().map(str::trim) else {
            continue;
        };
        let key = key.trim_matches('"');
        if FORMAT_CRATES.contains(&key)
            || WORKSPACE_CRATES.contains(&key)
            || key == "eikogram-emf-ffi"
        {
            deps.push(key.to_string());
        }
    }
    deps
}

#[test]
fn super_model_imports_nothing_format_specific() {
    let deps = declared_deps("eikopixel");
    assert!(
        deps.is_empty(),
        "eikopixel must not depend on a format crate; found {deps:?}"
    );
    let text = manifest("eikopixel");
    assert!(
        !text.contains("[dependencies]") && !text.contains("[dev-dependencies]"),
        "eikopixel must stay dependency-free"
    );
}

#[test]
fn cli_depends_only_on_the_format_models_it_fronts() {
    let deps = declared_deps("eikopixel-cli");
    assert!(
        deps.iter().any(|dep| dep == "eikopixel-png"),
        "found {deps:?}"
    );
    assert!(
        deps.iter().any(|dep| dep == "eikopixel-dib"),
        "found {deps:?}"
    );
    assert!(
        deps.iter()
            .all(|dep| dep == "eikopixel" || FORMAT_CRATES.contains(&dep.as_str())),
        "eikopixel-cli may depend only on the format models it fronts; found {deps:?}"
    );
}

#[test]
fn cli_does_not_depend_on_a_binding() {
    let deps = declared_deps("eikopixel-cli");
    assert!(
        !deps.iter().any(|dep| dep.contains("ffi")),
        "eikopixel-cli must not depend on a binding; found {deps:?}"
    );
}
