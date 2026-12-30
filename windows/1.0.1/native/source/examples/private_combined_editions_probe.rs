//! Private QA probe, no corpus output or account enrollment.
use bibledesk_api::private_editions_client::{read_combined_pipe,EditionClient};
fn main(){
    let (account,boot)=read_combined_pipe(std::io::stdin().lock()).unwrap();
    assert_eq!(account.deployment(),"transport-fixture");
    let c=EditionClient::connect(boot).unwrap();
    assert_eq!(c.editions().len(),6);
    assert_eq!(c.chapter("WEB","Genesis",1).unwrap().verses.len(),31);
    assert_eq!(std::env::args().nth(3).as_deref(),Some("--private-combined-bootstrap"));
}
