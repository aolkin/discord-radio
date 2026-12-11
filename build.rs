use std::env;
use std::path::PathBuf;

fn main() {
    let run_number = env::var("GITHUB_RUN_NUMBER").unwrap_or_else(|_| "dev".to_string());
    let commit_hash = env::var("GITHUB_SHA").unwrap_or_else(|_| "unknown".to_string());
    println!("cargo:rustc-env=BUILD_RUN_NUMBER={run_number}");
    println!("cargo:rustc-env=BUILD_COMMIT_HASH={commit_hash}");
    println!("cargo:rerun-if-env-changed=GITHUB_RUN_NUMBER");
    println!("cargo:rerun-if-env-changed=GITHUB_SHA");
    println!("cargo:rerun-if-env-changed=PROFILE");
    println!("cargo:rerun-if-changed=portal/dist");

    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let index = manifest_dir.join("portal/dist/index.html");
    let release = env::var("PROFILE").is_ok_and(|profile| profile == "release");
    assert!(
        !release || index.exists(),
        "{} is missing; run `bun install && bunx --bun vite build` in portal/ before a release build",
        index.display()
    );
}
