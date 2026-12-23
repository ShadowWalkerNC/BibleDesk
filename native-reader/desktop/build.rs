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
fn main() {
    println!("cargo:rustc-check-cfg=cfg(step_pack)");
    println!("cargo:rustc-check-cfg=cfg(step_lexicon)");
    println!("cargo:rerun-if-changed=lexicon.index");
    println!("cargo:rerun-if-changed=step.pack");
    println!("cargo:rerun-if-changed=../STEP-manifest.json");
    let manifest = File::open("../STEP-manifest.json").ok().and_then(|f| serde_json::from_reader::<_, serde_json::Value>(f).ok());
    let verified = manifest.as_ref().and_then(|v| v.get("pack_sha256")).and_then(|v| v.as_str())
        .is_some_and(|hash| exact_digest(Path::new("step.pack"), hash).unwrap_or(false));
    if verified {
        println!("cargo:rustc-cfg=step_pack");
        let lexicon_verified = exact_digest(Path::new("lexicon.index"), "5e947542b3b407b0b81618f109b1e7d48186cc6a88002181d677c94ead207aca").unwrap_or(false);
        if lexicon_verified { println!("cargo:rustc-cfg=step_lexicon"); }
        else { println!("cargo:warning=STEP lexicon unavailable or failed validation. Run python lexicon_index.py"); }
    } else {
        println!("cargo:warning=STEP pack unavailable or failed validation. Run python step_import.py --fetch");
    }
}
