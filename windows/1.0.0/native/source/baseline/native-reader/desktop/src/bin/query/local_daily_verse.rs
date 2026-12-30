//! Explicit offline daily reading selection, not a public redistribution endpoint.
//! No system clock, profile, network, private import, editorial or AI interpretation.
use super::{bundled, catalog, passage, Result};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

pub(super) const COMMAND: &str = "local-verse-of-day";
pub(super) const SCHEMA: &str = "bibledesk.local-daily-verse.v1";
const SELECTION: &str = "bibledesk.daily-verse.sha256-index.v1";
const DATE_ERROR: (&str,&str) = ("invalid_date", "Provide an exact Gregorian calendar date YYYY-MM-DD (year 0001 through 9999).");

fn validate_date(date:&str)->Result<()> {
    let b=date.as_bytes();
    if b.len()!=10 || b[4]!=b'-' || b[7]!=b'-' || !b.iter().enumerate().all(|(i,c)|matches!(i,4|7)||c.is_ascii_digit()) {return Err(DATE_ERROR);}
    let year=date[..4].parse::<u16>().map_err(|_|DATE_ERROR)?;
    let month=date[5..7].parse::<u8>().map_err(|_|DATE_ERROR)?;
    let day=date[8..].parse::<u8>().map_err(|_|DATE_ERROR)?;
    let leap=year%4==0&&(year%100!=0||year%400==0);
    let limit=match month{1|3|5|7|8|10|12=>31,4|6|9|11=>30,2 if leap=>29,2=>28,_=>0};
    if year==0 || day==0 || day>limit {return Err(DATE_ERROR);}
    Ok(())
}

// Stable edition-pack-specific selection: first eight SHA-256 bytes interpreted as
// unsigned big-endian, modulo exact available reading count in pinned catalog order.
// A source edition change is a new identity, not an implicit aligned passage swap.
fn selected_index(date:&str,edition:&str,pack_sha256:&str,count:usize)->Result<usize>{
    if count==0{return Err(("catalog_unavailable","No verified available passages in this edition."));}
    let seed=format!("{SELECTION}\n{date}\n{edition}\n{pack_sha256}\n");
    let digest=Sha256::digest(seed.as_bytes());
    let number=u64::from_be_bytes(digest[..8].try_into().expect("SHA-256 has 32 bytes"));
    Ok((number%(count as u64)) as usize)
}

pub(super) fn query(args:&[String])->Result<Value>{
    let a:Vec<&str>=args.iter().map(String::as_str).collect();
    let [COMMAND,edition,date]=a.as_slice() else{return Err(("invalid_input","Use local-verse-of-day EDITION YYYY-MM-DD; local reading only."));};
    validate_date(date)?;
    // catalog() admits ASV or WEB pinned embedded editions only; no path or external files.
    let c=catalog(edition)?;
    let p=bundled::provenance(edition).map_err(|_|("manifest_unavailable","Edition manifest unavailable."))?;
    let index=selected_index(date,edition,&p.sha256,c.readings().len())?;
    let row=c.readings().get(index).ok_or(("catalog_unavailable","No verified available passage."))?;
    Ok(json!({"mode":"local_read_only","network_access":false,"profile_access":false,"public_export_allowed":false,
        "date":date,"selection":SELECTION,"selection_notice":"Deterministic source reading selection, not a curated devotional or interpretation.",
        "reading":{"reference":passage(&row.address),"text":row.text},
        "source":{"edition":p.id,"title":p.title,"pack_sha256":p.sha256,"expected_verses":p.verses,
            "source_url":p.source_url,"source_revision":p.source_revision,"license_context":p.license_context,
            "redistribution_status":p.redistribution_status},
        "rights_notice":"Local study only. Public redistribution has not been approved; do not publish this output."}))
}

#[cfg(test)]
mod tests{
    use super::*;
    fn run(a:&[&str])->Result<Value>{query(&a.iter().map(|x|x.to_string()).collect::<Vec<_>>())}
    #[test]
    fn local_daily_strict_calendar_and_input_policy(){
        for date in ["0001-01-01","1900-02-28","2000-02-29","2028-02-29","9999-12-31"]{assert!(validate_date(date).is_ok(),"{date}");}
        for date in ["0000-01-01","1900-02-29","2100-02-29","2026-02-29","2026-04-31","2026-00-01","2026-13-01","2026-01-00","2026-1-01","2026-01-1","2026/01/01","2026-01-01T00:00"," 2026-01-01","2026-01-01\n","today","２０２６-01-01"]{assert!(validate_date(date).is_err(),"{date}");}
        assert!(run(&[COMMAND,"ASV"]).is_err());
        assert!(run(&[COMMAND,"C:\\private","2026-12-25"]).is_err());
        assert!(run(&[COMMAND,"ASV","2026-12-25","--public"]).is_err());
        assert!(selected_index("2026-12-25","ASV","fixture",0).is_err());
    }
    #[test]
    fn local_daily_exact_pinned_catalog_and_provenance_goldens(){
        for (edition,date,book,chapter,verse,hash) in [
            ("ASV","2026-12-25","Proverbs",16,31,"3DC85A2A1201B8251FDAA798677BB62CAB39F316697824B1AC37D3BAEC6964D9"),
            ("ASV","2028-02-29","1 Kings",17,14,"4C4DAEE536207171E8F6AEECA7B44917FC4C6892DB47EE033233440E81E30CA8"),
            ("WEB","2026-12-25","1 Timothy",6,4,"DE0C0A19AD664E3AF58BC6C5534076D306CBF34F8603369BB6526F0AED1EB682"),
            ("WEB","2028-02-29","Ezekiel",20,7,"2376D3F795C4D44A81939755E03E8509FC8C17BD2E4CF1928FC732BAA1E281EA")]{
            let v=run(&[COMMAND,edition,date]).unwrap();
            assert_eq!(v["reading"]["reference"],json!({"edition":edition,"book":book,"chapter":chapter,"verse":verse}));
            assert_eq!(format!("{:X}",Sha256::digest(v["reading"]["text"].as_str().unwrap().as_bytes())),hash);
            let p=bundled::provenance(edition).unwrap();assert_eq!(v["source"]["pack_sha256"],p.sha256);assert_eq!(v["source"]["source_url"],p.source_url);assert_eq!(v["source"]["redistribution_status"],p.redistribution_status);
            assert_eq!(v["public_export_allowed"],false);assert_eq!(v["profile_access"],false);assert_eq!(v["network_access"],false);
            if edition=="ASV"&&date=="2026-12-25"{assert_eq!(v,run(&[COMMAND,edition,date]).unwrap());}
        }
    }
    #[test]
    fn local_daily_not_in_six_v1_query_operations(){
        let caps=super::super::query(&["capabilities".to_owned()]).unwrap();
        let names:Vec<_>=caps["operations"].as_array().unwrap().iter().map(|v|v["name"].as_str().unwrap()).collect();
        assert_eq!(names,["editions","verse","search","word-source","lexicon","occurrences"]);
        assert_eq!(super::super::query(&[COMMAND.to_owned(),"ASV".to_owned(),"2026-12-25".to_owned()]).unwrap_err().0,"unsupported_operation");
        #[cfg(windows)]{
            use std::os::windows::ffi::OsStringExt;
            let malformed=std::ffi::OsString::from_wide(&[0xd800]);
            let (local,args)=super::super::decode_args([std::ffi::OsString::from(COMMAND),malformed].into_iter());
            assert!(local&&args.is_err());
        }
    }
}