//! Exact, local-only OpenBible directed cross-reference snapshot adapter.
//! No URL fetch, inverse synthesis, vote interpretation, private imports or arbitrary paths.
use bibledesk_native_reader::{catalog::Catalog,Passage};
use std::{collections::HashMap,sync::OnceLock};

pub(crate) const PACK_SHA256:&str="1878BBCD1676659C57C718F9F46FA9B8440FD06F36BCA9B2391C8CCAF65D5928";
pub(crate) const MANIFEST_SHA256:&str="17F610FA78F4EB8DC8E571A661F85E882C599473F49ACB95AC3B8EA4906361F7";
pub(crate) const ROW_COUNT:usize=344799;
#[cfg(openbible_xref)]
const DATA:&str=include_str!("../xref-ordinal.tsv");
#[cfg(not(openbible_xref))]
const DATA:&str="";
const HEADER:&str="ordinal\tfrom_osis\tto_osis_or_range\tvotes";
pub(super) const BOOKS:[(&str,&str);66]=[
    ("Gen","Genesis"),("Exod","Exodus"),("Lev","Leviticus"),("Num","Numbers"),("Deut","Deuteronomy"),
    ("Josh","Joshua"),("Judg","Judges"),("Ruth","Ruth"),("1Sam","1 Samuel"),("2Sam","2 Samuel"),
    ("1Kgs","1 Kings"),("2Kgs","2 Kings"),("1Chr","1 Chronicles"),("2Chr","2 Chronicles"),
    ("Ezra","Ezra"),("Neh","Nehemiah"),("Esth","Esther"),("Job","Job"),("Ps","Psalms"),
    ("Prov","Proverbs"),("Eccl","Ecclesiastes"),("Song","Song of Solomon"),("Isa","Isaiah"),("Jer","Jeremiah"),
    ("Lam","Lamentations"),("Ezek","Ezekiel"),("Dan","Daniel"),("Hos","Hosea"),("Joel","Joel"),
    ("Amos","Amos"),("Obad","Obadiah"),("Jonah","Jonah"),("Mic","Micah"),("Nah","Nahum"),
    ("Hab","Habakkuk"),("Zeph","Zephaniah"),("Hag","Haggai"),("Zech","Zechariah"),("Mal","Malachi"),
    ("Matt","Matthew"),("Mark","Mark"),("Luke","Luke"),("John","John"),("Acts","Acts"),("Rom","Romans"),
    ("1Cor","1 Corinthians"),("2Cor","2 Corinthians"),("Gal","Galatians"),("Eph","Ephesians"),("Phil","Philippians"),
    ("Col","Colossians"),("1Thess","1 Thessalonians"),("2Thess","2 Thessalonians"),("1Tim","1 Timothy"),
    ("2Tim","2 Timothy"),("Titus","Titus"),("Phlm","Philemon"),("Heb","Hebrews"),("Jas","James"),("1Pet","1 Peter"),
    ("2Pet","2 Peter"),("1John","1 John"),("2John","2 John"),("3John","3 John"),("Jude","Jude"),("Rev","Revelation")
];

#[derive(Clone,Copy,Debug,PartialEq,Eq,PartialOrd,Ord)]
struct Coordinate { book:usize, chapter:u16, verse:u16 }
fn coordinate(label:&str)->Option<Coordinate>{
    let mut p=label.split('.');
    let code=p.next()?;
    let book=BOOKS.iter().position(|(candidate,_)|*candidate==code)?;
    let number=|s:&str,max:u16|->Option<u16>{
        if s.is_empty()||s.starts_with('0')||!s.bytes().all(|b|b.is_ascii_digit()){return None;}
        s.parse::<u16>().ok().filter(|v|*v>0&&*v<=max)
    };
    let chapter=number(p.next()?,150)?;
    let verse=number(p.next()?,176)?;
    if p.next().is_some(){return None;}
    Some(Coordinate{book,chapter,verse})
}
fn range(label:&str)->Option<(Coordinate,Coordinate)>{
    let (a,b)=label.split_once('-').unwrap_or((label,label));
    let a=coordinate(a)?;let b=coordinate(b)?;
    (a<=b).then_some((a,b))
}
fn origin_key(p:&Passage)->Option<String>{
    let (code,_)=BOOKS.iter().find(|(_,name)|*name==p.book)?;
    Some(format!("{code}.{}.{}",p.chapter,p.verse))
}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub(crate) struct Record{
    pub(crate) ordinal:u32,
    pub(crate) origin:&'static str,
    pub(crate) target:&'static str,
    pub(crate) votes:i32,
}
pub(crate) struct CrossIndex{
    by_origin:HashMap<&'static str,Vec<Record>>,
    pub(crate) source_rows:usize,
}
impl CrossIndex{
    fn parse(data:&'static str,expected:usize)->Option<Self>{
        if data.len()>16*1024*1024||!data.ends_with('\n')||!data.is_ascii()||data.contains('\r'){return None;}
        let mut lines=data.lines();
        if lines.next()?!=HEADER{return None;}
        let mut by_origin=HashMap::<&str,Vec<Record>>::new();let mut source_rows=0;
        for (n,line) in lines.enumerate(){
            if n>=500_000||line.len()>120{return None;}
            let mut fields=line.split('\t');
            let ordinal_text=fields.next()?;
            let ordinal=ordinal_text.parse::<u32>().ok()?;
            let origin=fields.next()?;let target=fields.next()?;
            let votes_text=fields.next()?;
            let votes=votes_text.parse::<i32>().ok()?;
            if ordinal.to_string()!=ordinal_text||votes.to_string()!=votes_text{return None;}
            if fields.next().is_some()||ordinal as usize!=n+1||coordinate(origin).is_none()||range(target).is_none(){return None;}
            let entries=by_origin.entry(origin).or_default();
            if entries.len()>=512{return None;}
            entries.push(Record{ordinal,origin,target,votes});
            source_rows+=1;
        }
        (source_rows==expected).then_some(Self{by_origin,source_rows})
    }
    pub(crate) fn lookup(&self,p:&Passage)->Option<&[Record]>{
        let key=origin_key(p)?;
        Some(self.by_origin.get(key.as_str()).map(Vec::as_slice).unwrap_or(&[]))
    }
}
/// Missing or corrupted snapshot never becomes a loaded index.
pub(crate) fn index()->Option<&'static CrossIndex>{
    static INSTANCE:OnceLock<Option<CrossIndex>>=OnceLock::new();
    INSTANCE.get_or_init(||{
        if DATA.is_empty(){return None;}
        CrossIndex::parse(DATA,ROW_COUNT)
    }).as_ref()
}
pub(crate) fn has_source()->bool{!DATA.is_empty()}
#[derive(Clone,Debug,PartialEq,Eq)]
pub(crate) enum TargetStatus{Available(Passage,Passage),MissingSelectedEditionVerse,UnsupportedRangeMapping}
fn passage(c:Coordinate,edition:&str)->Option<Passage>{
    Passage::new(BOOKS[c.book].1,c.chapter,c.verse,edition).ok()
}
/// Same-chapter ranges are enabled only when every required numerical verse is
/// present. Cross-chapter/book ranges retain both endpoints but remain disabled
/// until authoritative source versification maps every interior coordinate.
pub(crate) fn target_status(catalog:&Catalog,edition:&str,label:&str)->TargetStatus{
    let Some((a,b))=range(label)else{return TargetStatus::UnsupportedRangeMapping;};
    let Some(first)=passage(a,edition).filter(|p|catalog.lookup(p).is_some())else{return TargetStatus::MissingSelectedEditionVerse;};
    let Some(last)=passage(b,edition).filter(|p|catalog.lookup(p).is_some())else{return TargetStatus::MissingSelectedEditionVerse;};
    if a.book!=b.book||a.chapter!=b.chapter{return TargetStatus::UnsupportedRangeMapping;}
    for n in a.verse..=b.verse{
        if !passage(Coordinate{verse:n,..a},edition).is_some_and(|p|catalog.lookup(&p).is_some()){
            return TargetStatus::MissingSelectedEditionVerse;
        }
    }
    TargetStatus::Available(first,last)
}

#[cfg(test)]
mod tests{
    use super::*;
    #[test]
    fn openbible_strict_synthetic_rows_and_directions(){
        let data="ordinal\tfrom_osis\tto_osis_or_range\tvotes\n1\tGen.1.1\tJohn.1.1\t-2\n2\tGen.1.1\tJohn.1.1-John.1.3\t0\n";
        let index=CrossIndex::parse(data,2).unwrap();
        assert_eq!(index.source_rows,2);
        let from=Passage::new("Genesis",1,1,"ASV").unwrap();
        let reverse=Passage::new("John",1,1,"ASV").unwrap();
        let rows=index.lookup(&from).unwrap();
        assert_eq!(rows.iter().map(|r|r.votes).collect::<Vec<_>>(),[-2,0]);
        assert_eq!(rows[1].target,"John.1.1-John.1.3");
        assert!(index.lookup(&reverse).unwrap().is_empty());
        assert!(CrossIndex::parse("ordinal\tfrom_osis\tto_osis_or_range\tvotes\n2\tGen.1.1\tJohn.1.1\t0\n",1).is_none());
        assert!(range("John.1.3-John.1.1").is_none());
        let c=Catalog::parse("edition\tbook\tchapter\tverse\ttext\nASV\tJohn\t1\t1\tFixture\nASV\tJohn\t1\t3\tFixture\nASV\tJohn\t2\t1\tFixture\n").unwrap();
        assert!(matches!(target_status(&c,"ASV","John.1.1-John.1.3"),TargetStatus::MissingSelectedEditionVerse));
        assert!(matches!(target_status(&c,"ASV","John.1.3-John.2.1"),TargetStatus::UnsupportedRangeMapping));
    }
    #[test]
    fn openbible_exact_pack_preserves_snapshot_counts(){
        let ix=index().expect("exact OpenBible pack required for factual snapshot test");
        assert_eq!(ix.source_rows,344799);
        assert_eq!(ix.by_origin.len(),29364);
        assert_eq!(ix.by_origin.values().map(Vec::len).max(),Some(97));
        let all=ix.by_origin.values().flatten();
        assert_eq!(all.clone().filter(|r|r.target.contains('-')).count(),88150);
        assert_eq!(all.clone().filter(|r|r.votes<0).count(),1166);
        assert_eq!(all.filter(|r|r.votes==0).count(),2127);
        let p=Passage::new("Genesis",1,1,"ASV").unwrap();
        let rows=ix.lookup(&p).unwrap();
        assert_eq!(rows[0],Record{ordinal:1,origin:"Gen.1.1",target:"Jer.51.15",votes:92});
        assert_eq!(rows[1],Record{ordinal:2,origin:"Gen.1.1",target:"Prov.8.22-Prov.8.30",votes:79});
        let c=crate::bundled::edition("ASV").unwrap();
        assert!(matches!(target_status(&c,"ASV",rows[1].target),TargetStatus::Available(..)));
        assert!(matches!(target_status(&c,"ASV","Acts.8.36-Acts.8.38"),TargetStatus::MissingSelectedEditionVerse));
    }
}
