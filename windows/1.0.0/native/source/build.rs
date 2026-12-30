fn main() {
    let web_only = std::env::var_os("CARGO_FEATURE_PUBLIC_WEB_ONLY").is_some();
    for flag in ["translation_asv", "translation_web"] {
        println!("cargo:rustc-check-cfg=cfg({flag})");
    }
    // Explicit private external-pack profile: never embed old starter assets,
    // even if a stale build tree contains them. The host only admits runtime
    // reviewed external pack files and the private HTTP launcher is exclusive.
    if std::env::var_os("CARGO_FEATURE_CLEAN_DISTRIBUTION").is_some() {
        for path in ["baseline/src/data/bibles/asv.json","baseline/src/data/bibles/web.json"] {
            println!("cargo:rerun-if-changed={path}");
            assert!(std::fs::symlink_metadata(path).is_err_and(|e|e.kind()==std::io::ErrorKind::NotFound),"Historical source forbidden in clean desktop build");
        } return;
    }
    if std::env::var_os("CARGO_FEATURE_PRIVATE_EDITION_HTTP").is_some() {
        return;
    }
    if web_only {
        println!("cargo:rerun-if-changed=public-web-manifest.json");
        println!("cargo:rerun-if-changed=fixtures/public-web-blank-slots.json");
        println!("cargo:rerun-if-changed=baseline/src/data/bibles/asv.json");
        println!("cargo:rerun-if-changed=baseline/src/data/bibles/web.json");
        // ASV must never be present or embedded in a public WEB-only build tree.
        let asv_path = std::path::Path::new("baseline/src/data/bibles/asv.json");
        if asv_path.exists() || std::fs::symlink_metadata(asv_path).is_ok() {
            panic!("baseline/src/data/bibles/asv.json is forbidden in public-web-only builds");
        }
        if std::path::Path::new("baseline/src/data/bibles/web.json").is_file() {
            println!("cargo:rustc-cfg=translation_web");
        }
        return;
    }
    for flag in ["translation_asv", "translation_web"] {
        // The synthetic HTTP fixture requires neither private translation file.
        let id = flag.strip_prefix("translation_").unwrap();
        let path = format!("baseline/src/data/bibles/{id}.json");
        println!("cargo:rerun-if-changed={path}");
        if std::path::Path::new(&path).is_file() {
            println!("cargo:rustc-cfg={flag}");
        }
    }
}
