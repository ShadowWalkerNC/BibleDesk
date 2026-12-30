//! Private synthetic client verification; never emits source text.
use bibledesk_api::private_editions_client::{EditionBoot,EditionClient,Cell,Problem};
fn main(){
    let client=EditionClient::connect(EditionBoot::read_private_pipe(std::io::stdin().lock()).unwrap()).unwrap();
    let editions=client.editions();let ids=editions.iter().map(|e|e.id.clone()).collect::<Vec<_>>();
    assert_eq!(ids,["ASV","WEB","KJV","DBY","YLT","BSB"]);
    for id in &ids{let c=client.chapter(id,"Genesis",1).unwrap();assert_eq!(c.verses.len(),31);assert_eq!(c.verses[0].verse,1);}
    let r=client.compare(&ids,"Acts",8).unwrap();
    let v=r.rows.iter().find(|v|v.verse==37).unwrap();
    assert!(matches!(v.cells[0],Cell::ExplicitBlank{..}));assert!(matches!(v.cells[1],Cell::ExplicitBlank{..}));
    assert!(matches!(v.cells[2],Cell::Text{..}));assert!(matches!(v.cells[3],Cell::Absent{..}));
    assert!(matches!(v.cells[4],Cell::Text{..}));assert!(matches!(v.cells[5],Cell::ExplicitBlank{..}));
    let c=client.chapter("WEB","1 Samuel",1).unwrap();assert!(!c.verses.is_empty());
    assert!(matches!(client.chapter("ESV","Genesis",1),Err(Problem::Invalid)));
    assert!(matches!(client.chapter("WEB","Genesis",0),Err(Problem::Invalid)));
    assert!(matches!(client.compare(&["WEB".into(),"WEB".into()],"Acts",8),Err(Problem::Invalid)));
    println!("Six exact private chapters, chapter coordinate encoding, six-way union blank/absent, invalid edition/reference and duplicate comparison refusal passed.");
}
