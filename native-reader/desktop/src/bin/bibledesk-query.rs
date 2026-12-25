//! Local read-only JSON query interface for public-source data, not public hosting. No networking or profile storage.
#[path = "../bundled.rs"]
mod bundled;
#[path = "../step_index.rs"]
mod step_index;
#[path = "../public_knowledge.rs"]
#[allow(dead_code)] // Internal graph contract is not a seventh v1 wire operation.
mod public_knowledge;
#[path = "../openbible_xref.rs"]
#[allow(dead_code)] // Internal graph only; v1 still has six tools.
mod openbible_xref;
#[path = "../named_sources.rs"]
#[allow(dead_code)]
mod named_sources;

#[path = "query/mcp_stdio.rs"]
mod mcp_stdio;
#[path = "query/local_daily_verse.rs"]
mod local_daily_verse;
#[path = "query/local_passage_context.rs"]
mod local_passage_context;

use bibledesk_native_reader::{catalog::Catalog, reference, Passage};
use serde_json::{json, Value};
use std::{env, process::ExitCode};

const SCHEMA: &str = "bibledesk.public-query.v1";
const LIMIT: usize = 50;
const ATTRIBUTION: &str = "STEPBible.org data based on work at Tyndale House, Cambridge (CC BY 4.0)";
const ALIGNMENT: &str = "Equal-number source references only; not English-word alignment or identical versification.";
type Result<T> = std::result::Result<T, (&'static str, &'static str)>;

fn bounded(value: &str, max: usize) -> Result<&str> {
    if value.trim().is_empty() || value.len() > max || value.chars().any(char::is_control) {
        return Err(("invalid_input", "Provide nonempty text of the allowed length, without control characters."));
    }
    Ok(value)
}
fn catalog(id: &str) -> Result<Catalog> {
    if !matches!(id, "ASV" | "WEB") {
        return Err(("unknown_edition", "Choose ASV or WEB."));
    }
    bundled::edition(id).map_err(|e| {
        if e.kind() == std::io::ErrorKind::NotFound {
            ("catalog_unavailable", "Reviewed local edition is not installed in this build.")
        } else {
            ("catalog_unavailable", "Bundled edition integrity verification failed.")
        }
    })
}
fn passage(p: &Passage) -> Value {
    json!({"edition":p.edition,"book":p.book,"chapter":p.chapter,"verse":p.verse})
}
fn resolved(c: &Catalog, text: &str) -> Result<Passage> {
    reference::resolve(c, bounded(text, 128)?)
        .map_err(|_| ("reference_unavailable", "Use an exact available verse reference."))
}
fn preview(c: &Catalog, p: &Passage) -> Result<Value> {
    c.lookup(p)
        .map(|r| json!({"reference":passage(p),"text":r.text}))
        .ok_or(("reference_unavailable", "Verse is unavailable in this edition."))
}
fn source_id(id: &str) -> Result<&str> {
    bounded(id, 24)?;
    if step_index::ids(id).as_slice() != [id] {
        return Err(("invalid_source_id", "Use an exact STEP source identifier, such as H0430 or G3056."));
    }
    Ok(id)
}
fn query(args: &[String]) -> Result<Value> {
    let a: Vec<&str> = args.iter().map(String::as_str).collect();
    match a.as_slice() {
        ["capabilities"] => Ok(json!({
            "schema":SCHEMA,"mode":"read_only_public","profile_access":false,"network_access":false,
            "operations":[
                {"name":"editions","arguments":[]},
                {"name":"verse","arguments":["edition","reference"]},
                {"name":"search","arguments":["edition","words"]},
                {"name":"word-source","arguments":["edition","reference"]},
                {"name":"lexicon","arguments":["source_id"]},
                {"name":"occurrences","arguments":["edition","source_id"]}],
            "limits":{"search":LIMIT,"occurrences":LIMIT,"source_rows":100}
        })),
        ["editions"] => {
            let mut result = Vec::new();
            for id in ["ASV", "WEB"] {
                let m = bundled::provenance(id).map_err(|_| ("manifest_unavailable", "Edition manifest unavailable."))?;
                let mut metadata = json!({"id":id,"title":m.title,"expected_verses":m.verses,"sha256":m.sha256,
                    "source_url":m.source_url,"source_revision":m.source_revision,
                    "license_context":m.license_context,"redistribution_status":m.redistribution_status});
                // Preserve exact existing packed v1 output. Missing editions are explicit.
                if !bundled::available(id) { metadata["available"] = json!(false); }
                result.push(metadata);
            }
            Ok(json!({"editions":result}))
        }
        ["verse", id, input] => {
            let c=catalog(id)?;
            let p=resolved(&c,input)?;
            preview(&c,&p)
        }
        ["search", id, words] => {
            let words=bounded(words,128)?;
            let c=catalog(id)?;
            let hits=c.search(words);
            let total=hits.len();
            let results:Vec<_>=hits.iter().take(LIMIT).filter_map(|p|preview(&c,p).ok()).collect();
            Ok(json!({"edition":id,"query":words,"mode":"substring","total":total,"truncated":total>LIMIT,"results":results}))
        }
        ["word-source", id, input] => {
            let c=catalog(id)?;
            let p=resolved(&c,input)?;
            let reading=preview(&c,&p)?;
            let ix=step_index::index().ok_or(("source_unavailable","Verified STEP data is unavailable."))?;
            let range=ix.range(&p);
            let total=range.len();
            let rows:Vec<_>=range.take(100).map(|i| {
                let row=public_knowledge::source_row(ix,i).expect("verified STEP row in range");
                json!({"source_row":row.legacy_raw,"source_ids":row.identifiers})
            }).collect();
            Ok(json!({"reading":reading,"attribution":ATTRIBUTION,"alignment":ALIGNMENT,
                "total_source_rows":total,"truncated":total>100,"rows":rows}))
        }
        ["lexicon", id] => {
            let id=source_id(id)?;
            let ix=step_index::index().ok_or(("source_unavailable","Verified STEP data is unavailable."))?;
            let entry=ix.dictionary(id).ok_or(("source_id_unavailable","No brief lexicon entry for this exact identifier."))?;
            let text:String=entry.chars().take(4000).collect();
            Ok(json!({"source_id":id,"text":text,"truncated":entry.chars().count()>4000,
                "attribution":ATTRIBUTION,"alignment":ALIGNMENT}))
        }
        ["occurrences", ed, id] => {
            let id=source_id(id)?;
            let c=catalog(ed)?;
            let ix=step_index::index().ok_or(("source_unavailable","Verified STEP data is unavailable."))?;
            let summary=public_knowledge::occurrences(ix,&c,ed,id,LIMIT)
                .ok_or(("source_id_unavailable","No indexed source rows for this identifier."))?;
            let results:Vec<_>=summary.previews.iter().filter_map(|(p,_)|preview(&c,p).ok()).collect();
            let available=summary.available_distinct_references;
            Ok(json!({"source_id":id,"edition":ed,"source_rows":summary.source_rows,"available_distinct_references":available,
                "truncated":available>LIMIT,"results":results,"attribution":ATTRIBUTION,"alignment":ALIGNMENT}))
        }
        _ => Err(("unsupported_operation","Use capabilities for the supported read-only operations.")),
    }
}
fn decode_args(raw:impl Iterator<Item=std::ffi::OsString>)->(bool,std::result::Result<Vec<String>,std::ffi::OsString>){
    let mut argv=raw.peekable();
    // Recognize only the exact local command before decoding later args. A malformed
    // Unicode operand still returns the local error envelope rather than public v1.
    let local=argv.peek().is_some_and(|op|op.as_os_str()==std::ffi::OsStr::new(local_daily_verse::COMMAND));
    (local,argv.map(|v|v.into_string()).collect())
}
fn main() -> ExitCode {
    // Accept Unicode only, and never interpret arguments as paths or commands.
    let raw:Vec<_>=env::args_os().skip(1).collect();
    let context=raw.first().is_some_and(|a|a.as_os_str()==std::ffi::OsStr::new(local_passage_context::COMMAND));
    let local_transport=raw.first().is_some_and(|a|a.as_os_str()==std::ffi::OsStr::new(local_passage_context::MCP_COMMAND));
    let (local,args)=decode_args(raw.into_iter());
    if args.as_ref().is_ok_and(|a| a.as_slice() == ["mcp-stdio"]) {
        return if mcp_stdio::serve().is_ok() { ExitCode::SUCCESS } else { ExitCode::from(2) };
    }
    if args.as_ref().is_ok_and(|a|a.as_slice()==[local_passage_context::MCP_COMMAND,local_passage_context::MCP_ACK]){
        return if mcp_stdio::serve_local().is_ok(){ExitCode::SUCCESS}else{ExitCode::from(2)};
    }
    // Local-only commands never enter the existing public v1 operation table.
    let schema=if context||local_transport{local_passage_context::SCHEMA}else if local{local_daily_verse::SCHEMA}else{SCHEMA};
    let result=args.map_err(|_| ("invalid_input","Use Unicode command text.")).and_then(|a|
        if context{local_passage_context::query(&a)}
        else if local_transport{Err(("host_acknowledgement_required","Use local-mcp-stdio --acknowledge-host-may-forward-results; use only an approved local/trusted host."))}
        else if local{local_daily_verse::query(&a)}else{query(&a)});
    match result {
        Ok(data)=>{println!("{}",json!({"schema":schema,"ok":true,"data":data}));ExitCode::SUCCESS}
        Err((code,message))=>{println!("{}",json!({"schema":schema,"ok":false,"error":{"code":code,"message":message}}));ExitCode::from(2)}
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn run(args:&[&str])->Result<Value>{query(&args.iter().map(|v|v.to_string()).collect::<Vec<_>>())}
    #[test]
    fn contract_rejects_private_operations_and_invalid_input(){
        assert_eq!(run(&["capabilities"]).unwrap()["profile_access"],false);
        assert_eq!(run(&["export-notes","C:\\private"]).unwrap_err().0,"unsupported_operation");
        assert_eq!(run(&["verse","OTHER","John 3:16"]).unwrap_err().0,"unknown_edition");
        assert!(bounded("a\n",128).is_err());
        assert!(source_id("H0430/H0001").is_err());
    }
    #[test]
    fn public_query_uses_exact_catalog_and_bounds_results(){
        let v=run(&["verse","ASV","John 3:16"]).unwrap();
        assert_eq!(v["reference"]["verse"],16);
        assert!(v["text"].as_str().unwrap().contains("only begotten"));
        assert!(run(&["verse","ASV","Acts 8:37"]).is_err());
        let s=run(&["search","WEB","the"]).unwrap();
        assert_eq!(s["results"].as_array().unwrap().len(),LIMIT);
        assert_eq!(s["truncated"],true);
    }
    #[test]
    #[cfg(step_pack)]
    fn verified_source_rows_remain_contextual_and_bounded(){
        let s=run(&["word-source","ASV","Genesis 1:1"]).unwrap();
        assert!(s["rows"].as_array().unwrap().iter().any(|v|v["source_row"].as_str().unwrap().contains("H0430")));
        assert!(s["alignment"].as_str().unwrap().contains("not English-word alignment"));
        let o=run(&["occurrences","ASV","G3056"]).unwrap();
        assert!(o["results"].as_array().unwrap().len()<=LIMIT);
        assert!(o["available_distinct_references"].as_u64().unwrap()>0);
    }
}
