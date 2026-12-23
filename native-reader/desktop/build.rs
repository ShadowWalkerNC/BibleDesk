use std::{path::Path, process::Command};
fn main() {
    println!("cargo:rustc-check-cfg=cfg(step_pack)");
    println!("cargo:rustc-check-cfg=cfg(step_lexicon)");
    println!("cargo:rerun-if-changed=lexicon.index");
    println!("cargo:rerun-if-changed=step.pack");
    println!("cargo:rerun-if-changed=../STEP-manifest.json");
    let verified=Path::new("step.pack").exists() && Command::new("python").args(["-I","-c","import hashlib,json,sys;sys.exit(hashlib.sha256(open('step.pack','rb').read()).hexdigest()!=json.load(open('../STEP-manifest.json'))['pack_sha256'])"]).status().is_ok_and(|s|s.success());
    if verified {
        println!("cargo:rustc-cfg=step_pack");
        let lexicon_verified = Path::new("lexicon.index").exists() && Command::new("python").args(["-I", "-c", "import hashlib,sys; sys.exit(hashlib.sha256(open('lexicon.index','rb').read()).hexdigest()!='5e947542b3b407b0b81618f109b1e7d48186cc6a88002181d677c94ead207aca')"]).status().is_ok_and(|s|s.success());
        if lexicon_verified { println!("cargo:rustc-cfg=step_lexicon"); }
        else { println!("cargo:warning=STEP lexicon unavailable or failed validation. Run python lexicon_index.py"); }
    } else {
        println!("cargo:warning=STEP pack unavailable or failed validation. Run python step_import.py --fetch");
    }
}
