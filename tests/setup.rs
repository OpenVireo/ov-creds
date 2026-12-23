//! `ov-creds setup git`, on a git configuration of its own.

use std::path::Path;
use std::process::Command;

fn command(program: &str, config: &Path, args: &[&str]) -> String {
    let out = Command::new(program).args(args).env("GIT_CONFIG_GLOBAL", config).output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8(out.stdout).unwrap()
}

fn helpers(config: &Path) -> String {
    command("git", config, &["config", "--global", "--get-all", "credential.helper"])
}

#[test]
fn setup_adds_the_helper_once_and_keeps_the_old_ones() {
    let dir = tempfile::tempdir().unwrap();
    let config = dir.path().join("gitconfig");
    std::fs::write(&config, "[credential]\n\thelper = store\n").unwrap();
    let ov_creds = |args: &[&str]| command(env!("CARGO_BIN_EXE_ov-creds"), &config, args);

    assert_eq!(ov_creds(&["setup", "git"]), "Git now asks ov-creds for credentials.\n");
    assert_eq!(helpers(&config), "store\n\n!ov-creds git-credential\n");
    assert_eq!(ov_creds(&["setup", "git"]), "Git was already set up.\n");
    assert_eq!(helpers(&config), "store\n\n!ov-creds git-credential\n");

    ov_creds(&["setup", "git", "--vault", "Dev's vault"]);
    assert!(helpers(&config).ends_with("\n\n!ov-creds git-credential --vault 'Dev'\\''s vault'\n"));
}

#[test]
fn setup_points_out_helpers_set_for_one_site() {
    let dir = tempfile::tempdir().unwrap();
    let config = dir.path().join("gitconfig");
    std::fs::write(&config, "[credential \"https://github.com\"]\n\thelper =\n\thelper = !gh auth git-credential\n")
        .unwrap();
    let said = command(env!("CARGO_BIN_EXE_ov-creds"), &config, &["setup", "git"]);
    assert!(said.contains("Note: credential.https://github.com.helper is set too"), "{said}");
    assert_eq!(said.matches("Note").count(), 1);
}
