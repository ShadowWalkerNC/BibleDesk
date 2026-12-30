//! QA-only synthetic boot parser child. Never part of the desktop application.
fn main(){
    use bibledesk_api::sync::SupervisorBoot;
    let boot=SupervisorBoot::read_private_pipe(std::io::stdin().lock()).expect("private fixture bootstrap");
    assert_eq!(boot.deployment(),"transport-fixture");
    let args=std::env::args().collect::<Vec<_>>();
    assert_eq!(args.len(),4);assert_eq!(args[2],"--resume-profile");assert_eq!(args[3],"--private-host-bootstrap");
}
