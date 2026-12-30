use sha2::{Digest, Sha256};
use std::{fs::File, io::{self, Read}, path::Path};

// Check the same exact bytes as the prior Python verifier, without a
// subprocess or a Python installation. Missing or invalid input stays off.
fn exact_digest(path: &Path, expected: &str) -> io::Result<bool> {
    if expected.len() != 64 || !expected.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)) {
        return Ok(false);
    }
    let mut file = File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buffer = [0u8; 65536];
    loop {
        let n = file.read(&mut buffer)?;
        if n == 0 { break; }
        hasher.update(&buffer[..n]);
    }
    Ok(format!("{:x}", hasher.finalize()) == expected)
}
// Existing Windows SDK resource compiler, no additional crate or package.
fn windows_brand_resource() {
    let version = include_str!("product-version.txt").trim();
    assert_eq!(version, "1.0.1", "unapproved candidate version");
    println!("cargo:rerun-if-changed=product-version.txt");
    println!("cargo:rerun-if-changed=bibledesk.rc");
    println!("cargo:rustc-env=BIBLEDESK_PRODUCT_VERSION={version}");
    let rail = Path::new("../../assets/brand/rail-white.png");
    println!("cargo:rerun-if-changed={}", rail.display());
    assert!(exact_digest(rail,"14de74916d49bb8b5bd06671115b900bf0a3350b3156bf3a4d507be0b60361d7").unwrap_or(false),"Approved rail icon missing or changed");
    let mark=Path::new("../../assets/brand/mark-128.png");
    let ico=Path::new("../../assets/brand/icon.ico");
    println!("cargo:rerun-if-changed={}",mark.display());
    println!("cargo:rerun-if-changed={}",ico.display());
    assert!(exact_digest(mark,"3ae66fa995318005bd59719f6ac3affb1101a4531319b0c1b788fe3ccf735282").unwrap_or(false),"Approved BibleDesk mark missing or changed");
    assert!(exact_digest(ico,"d8fcb9290b8ebee1e1a75ac4e22f2d2ec0884a818e588fb47fc9c052ae191188").unwrap_or(false),"Approved BibleDesk icon missing or changed");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref()!=Ok("windows") ||
        std::env::var("CARGO_CFG_TARGET_ENV").as_deref()!=Ok("msvc") { return; }
    let out=std::path::PathBuf::from(std::env::var_os("OUT_DIR").expect("OUT_DIR"));
    let local_ico=out.join("bibledesk-icon.ico");
    std::fs::copy(ico,&local_ico).expect("copy verified BibleDesk icon");
    let script=out.join("bibledesk-icon.rc");
    let res=out.join("bibledesk-icon.res");
    let rc = include_str!("bibledesk.rc").replace("@PRODUCT_VERSION@", version);
    std::fs::write(&script, rc).expect("write BibleDesk resources");
    let status=std::process::Command::new("rc.exe").current_dir(&out).arg("/nologo").arg("/fo").arg("bibledesk-icon.res").arg("bibledesk-icon.rc").status()
        .expect("Windows SDK rc.exe must be in the developer build environment");
    assert!(status.success(),"BibleDesk Windows icon resource compilation failed");
    println!("cargo:rustc-link-arg-bin=bibledesk-desktop={}",res.display());
}
fn main() {
    windows_brand_resource();
    if std::env::var_os("CARGO_FEATURE_CLEAN_DISTRIBUTION").is_some() {
        for flag in ["mhc_locator_source","translation_asv","translation_web","tipnr_source","easton_source","openbible_xref","step_pack","step_lexicon"] {println!("cargo:rustc-check-cfg=cfg({flag})");}
        for path in ["../../src/data/bibles/asv.json","../../src/data/bibles/web.json","tipnr-person-place.tsv","easton-explicit-entries.jsonl.gz","../EASTON-1897-MANIFEST.json","xref-ordinal.tsv","lexicon.index","step.pack","mhc-verse-anchors.tsv"]{
            println!("cargo:rerun-if-changed={path}");assert!(std::fs::symlink_metadata(path).is_err_and(|e|e.kind()==io::ErrorKind::NotFound),"Held input forbidden in clean distribution: {path}");
        }
        let starter=Path::new("approved-web-classic.json");println!("cargo:rerun-if-changed={}",starter.display());
        assert!(exact_digest(starter,"fd0f5dc56569dfc32153ddfe140f31188b1db5581b35e2a350d6b9ce3314c731").unwrap_or(false),"Exact approved WEB Classic starter required; no substitute");return;
    }
    println!("cargo:rustc-check-cfg=cfg(mhc_locator_source)");
    println!("cargo:rerun-if-changed=mhc-verse-anchors.tsv");
    println!("cargo:rerun-if-changed=../MHC-LOCATOR-MANIFEST.json");
    // Only the independently audited metadata-only snapshot, never commentary archives.
    if exact_digest(Path::new("mhc-verse-anchors.tsv"),"801ac69db2c223ca6e2036ba38dd1221c0659c16667f44a8ee9f731e4a3ec76b").unwrap_or(false)
        && exact_digest(Path::new("../MHC-LOCATOR-MANIFEST.json"),"5c3ec517bdc3e176948e684e085a09e140143920a5a3cc185bc77d2e73e01d8e").unwrap_or(false) {
        println!("cargo:rustc-cfg=mhc_locator_source");
    }

    // Translation admission follows the same fail-closed rule as scholarly packs.
    // A source-only checkout must compile without the two rights-held local files.
    let translation_manifest = "../translation-manifest.json";
    println!("cargo:rerun-if-changed={translation_manifest}");
    let translation_ok = exact_digest(Path::new(translation_manifest),
        "81c6b9aabffcf299686e0e642f10a42192c97dd3616b2d45dae9fa5c764bc4d1").unwrap_or(false);
    for (cfg, path, hash) in [
        ("translation_asv", "../../src/data/bibles/asv.json", "203d5e9a4c31d20493b0facec055765267788904fd8b244024fbc525195b2e00"),
        ("translation_web", "../../src/data/bibles/web.json", "d186f1affd7779d7fb129e0f57f6b5fe3f83fb1eead98f5c27c619d13bfa520e"),
    ] {
        println!("cargo:rustc-check-cfg=cfg({cfg})");
        println!("cargo:rerun-if-changed={path}");
        if translation_ok && exact_digest(Path::new(path), hash).unwrap_or(false) {
            println!("cargo:rustc-cfg={cfg}");
        } else {
            println!("cargo:warning=Reviewed translation unavailable ({cfg}); source-only build continues without it.");
        }
    }
    for (cfg,pack,hash,manifest,manifest_hash) in [
      ("tipnr_source","tipnr-person-place.tsv","558d744b56274cdab5f6f003e9bbce2aca3bf3e763ac40a081b2e04711eaabfa","../TIPNR-2021-MANIFEST.json","ed3e42e596454aa74cd1c9c3e4b70dc633f83e50154505a130dcb8ed37013f44"),
      ("easton_source","easton-explicit-entries.jsonl.gz","82e3f39340df84e0c61ba90701bd4728c5c208ae51d7565baf7b15662e40d488","../EASTON-1897-MANIFEST.json","a2289e02ca72f5d18450954a0f775e17f4ffdf6ca9e27a7d7d927270e2cba3f9")
    ] {
      println!("cargo:rustc-check-cfg=cfg({cfg})");
      println!("cargo:rerun-if-changed={pack}");println!("cargo:rerun-if-changed={manifest}");
      if exact_digest(Path::new(pack),hash).unwrap_or(false)&&exact_digest(Path::new(manifest),manifest_hash).unwrap_or(false){println!("cargo:rustc-cfg={cfg}");}
    }
    println!("cargo:rustc-check-cfg=cfg(openbible_xref)");
    println!("cargo:rerun-if-changed=xref-ordinal.tsv");
    println!("cargo:rerun-if-changed=../OPENBIBLE-XREF-MANIFEST.json");
    // Exact reviewed source snapshot only. No fetching, accepting a replacement
    // manifest, or automatically promoting a local import.
    let xref_ok=exact_digest(Path::new("xref-ordinal.tsv"),"1878bbcd1676659c57c718f9f46fa9b8440fd06f36bca9b2391c8ccaf65d5928").unwrap_or(false)
        && exact_digest(Path::new("../OPENBIBLE-XREF-MANIFEST.json"),"17f610fa78f4eb8dc8e571a661f85e882c599473f49acb95ac3b8ea4906361f7").unwrap_or(false);
    if xref_ok {println!("cargo:rustc-cfg=openbible_xref");}
    println!("cargo:rustc-check-cfg=cfg(step_pack)");
    println!("cargo:rustc-check-cfg=cfg(step_lexicon)");
    println!("cargo:rerun-if-changed=lexicon.index");
    println!("cargo:rerun-if-changed=step.pack");
    println!("cargo:rerun-if-changed=../STEP-manifest.json");
    // A replacement manifest must not authorize its own replacement pack. All
    // native/legacy query/loopback consumers share this exact reviewed admission.
    let verified = exact_digest(Path::new("../STEP-manifest.json"),"5e04793ecac67ce9eafb5b8c6dbca2f0b55791dec684f5678c3792c966cc41ae").unwrap_or(false)
        && exact_digest(Path::new("step.pack"),"de02925076315504ea27c669f80a02c15fb9dae45237904f29578d4e3d9708fb").unwrap_or(false);
    if verified {
        println!("cargo:rustc-cfg=step_pack");
        let lexicon_verified = exact_digest(Path::new("lexicon.index"), "5e947542b3b407b0b81618f109b1e7d48186cc6a88002181d677c94ead207aca").unwrap_or(false);
        if lexicon_verified { println!("cargo:rustc-cfg=step_lexicon"); }
        else { println!("cargo:warning=STEP lexicon unavailable or failed validation. Exact authorized local source required"); }
    } else {
        println!("cargo:warning=STEP pack unavailable or failed validation. Exact authorized local source required");
    }
}
