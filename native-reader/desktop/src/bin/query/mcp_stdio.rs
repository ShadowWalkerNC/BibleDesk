//! Public v1 and explicitly acknowledged local-context MCP stdio modes. No HTTP, credentials, profiles or writes.
//! Keep the verified query function as the sole executable operation boundary.
use serde_json::{json, Map, Value};
use std::io::{self, BufRead, Write};

const LEGACY: &str = "2025-11-25";
const MODERN: &str = "2026-07-28";
const VERSION_KEY: &str = "io.modelcontextprotocol/protocolVersion";
const CAP_KEY: &str = "io.modelcontextprotocol/clientCapabilities";
const INFO_KEY: &str = "io.modelcontextprotocol/serverInfo";
const CLIENT_INFO_KEY: &str = "io.modelcontextprotocol/clientInfo";
const MAX_FRAME: usize = 16*1024;

struct Tool { name: &'static str, op: &'static str, arguments: &'static [&'static str], desc: &'static str }
const TOOLS: &[Tool] = &[
    Tool{name:"bibledesk_editions",op:"editions",arguments:&[],desc:"List bundled Bible editions and source provenance."},
    Tool{name:"bibledesk_verse",op:"verse",arguments:&["edition","reference"],desc:"Read an exact available verse from ASV or WEB."},
    Tool{name:"bibledesk_search",op:"search",arguments:&["edition","words"],desc:"Find text in an edition; up to 50 previews."},
    Tool{name:"bibledesk_word_source",op:"word-source",arguments:&["edition","reference"],desc:"Inspect equal-number original-language source rows; not English word alignment."},
    Tool{name:"bibledesk_lexicon",op:"lexicon",arguments:&["source_id"],desc:"Read an exact STEP brief lexicon entry."},
    Tool{name:"bibledesk_occurrences",op:"occurrences",arguments:&["edition","source_id"],desc:"Find distinct equal-number references for an exact STEP identifier; up to 50 previews."},
];
const LOCAL_TOOLS:&[Tool]=&[
    Tool{name:"bibledesk_local_passage_context",op:super::local_passage_context::COMMAND,arguments:&["edition","reference"],
        desc:"Explicit local citation context for one exact reference; no source excerpts or translation text. The stdio host may log/forward results; use only an approved local/trusted host. No public redistribution grant."},
];
fn server_info(local:bool)->Value {json!({"name":if local{"bibledesk-local-passage-context"}else{"bibledesk-public-query"},"version":"0.1.0"})}
fn toolset(local:bool)->&'static [Tool]{if local{LOCAL_TOOLS}else{TOOLS}}
fn instructions(local:bool)->&'static str{if local{super::local_passage_context::DISCLOSURE}else{"Public Bible queries only; no private data or writes."}}
fn tools(local:bool)->Value {
    Value::Array(toolset(local).iter().map(|t|{
        let mut properties=Map::new();
        for &name in t.arguments {
            properties.insert(name.into(),match name{
                "edition"=>json!({"type":"string","enum":["ASV","WEB"]}),
                "source_id"=>json!({"type":"string","minLength":5,"maxLength":24}),
                _=>json!({"type":"string","minLength":1,"maxLength":128}),
            });
        }
        json!({"name":t.name,"description":t.desc,
            "inputSchema":{"type":"object","properties":properties,"required":t.arguments,"additionalProperties":false},
            "annotations":{"readOnlyHint":true,"destructiveHint":false,"idempotentHint":true,"openWorldHint":false}})
    }).collect())
}
fn valid_id(id:&Value)->bool {id.is_string() || id.is_i64() || id.is_u64()}
fn err(id:Value,code:i32,message:&str)->Value {
    let mut response=json!({"jsonrpc":"2.0","error":{"code":code,"message":message}});
    // MCP error IDs are optional for malformed requests without a valid ID.
    if valid_id(&id) {response["id"]=id;}
    response
}
fn implementation(v:&Value)->bool {
    ["name","version"].iter().all(|key|v.get(*key).and_then(Value::as_str).is_some_and(|s|!s.is_empty()))
}
fn only_params(params:&Value,allowed:&[&str])->bool {
    params.as_object().is_some_and(|obj|obj.keys().all(|key|allowed.contains(&key.as_str())))
}
fn reply(id:Value,mut r:Value,modern:bool,local:bool)->Value {
    if modern {
        r["resultType"]=json!("complete");
        r["_meta"]=json!({(INFO_KEY):server_info(local)});
    }
    json!({"jsonrpc":"2.0","id":id,"result":r})
}
fn tool_call(id:Value,params:&Value,modern:bool,local:bool)->Value {
    if !only_params(params,&["name","arguments","_meta"]){return err(id,-32602,"Unknown public tool parameter");}
    let Some(name)=params.get("name").and_then(Value::as_str) else {
        return err(id,-32602,"A known tool name is required");
    };
    let Some(t)=toolset(local).iter().find(|t| t.name==name) else {
        return err(id,-32602,if local{"Unknown local context tool"}else{"Unknown public query tool"});
    };
    let empty=Map::new();
    let args=match params.get("arguments"){
        None=>&empty,
        Some(v)=> match v.as_object(){Some(m)=>m,None=>return err(id,-32602,"Arguments must be an object")},
    };
    if args.len()!=t.arguments.len() || !args.keys().all(|k|t.arguments.contains(&k.as_str())){
        return err(id,-32602,"Missing or unknown tool arguments");
    }
    let mut argv=vec![t.op.to_owned()];
    for &key in t.arguments{
        let Some(v)=args.get(key).and_then(Value::as_str) else{return err(id,-32602,"Tool arguments must be strings");};
        argv.push(v.to_owned());
    }
    // Serial bounded execution; even cheap operations cannot start more
    // than 20 times per second in this process.
    std::thread::sleep(std::time::Duration::from_millis(50));
    let schema=if local{super::local_passage_context::SCHEMA}else{super::SCHEMA};
    let result=if local{super::local_passage_context::query(&argv)}else{super::query(&argv)};
    let (data,is_error)=match result{
        Ok(d)=>(json!({"schema":schema,"ok":true,"data":d}),false),
        Err((code,message))=>(json!({"schema":schema,"ok":false,"error":{"code":code,"message":message}}),true),
    };
    reply(id,json!({"content":[{"type":"text","text":data.to_string()}],"structuredContent":data,"isError":is_error}),modern,local)
}
#[derive(Default)]
struct State { legacy_initialized:bool, legacy_ready:bool, local:bool }
impl State {
    fn handle(&mut self,r:Value)->Option<Value>{
        let Some(obj)=r.as_object() else{return Some(err(Value::Null,-32600,"Invalid request"));};
        let id=obj.get("id").cloned();
        if id.as_ref().is_some_and(|id|!valid_id(id)) {return Some(err(Value::Null,-32600,"Invalid request ID"));}
        let Some(method)=obj.get("method").and_then(Value::as_str).filter(|m|!m.is_empty()) else{
            return Some(err(id.unwrap_or(Value::Null),-32600,"Invalid request"));
        };
        if obj.get("jsonrpc").and_then(Value::as_str)!=Some("2.0"){return Some(err(id.unwrap_or(Value::Null),-32600,"Invalid request"));}
        let params=obj.get("params").cloned().unwrap_or_else(||json!({}));
        if !params.is_object(){return id.map(|id|err(id,-32602,"Params must be an object"));}
        let meta=params.get("_meta");
        if meta.is_some_and(|m|!m.is_object()){return id.map(|id|err(id,-32602,"Metadata must be an object"));}
        // A partially supplied modern metadata envelope is modern too; do
        // not silently treat it as a legacy request after initialization.
        let modern=method=="server/discover" || meta.is_some_and(|m|[VERSION_KEY,CAP_KEY,CLIENT_INFO_KEY].iter().any(|key|m.get(*key).is_some()));
        if id.is_none(){
            if method=="notifications/initialized" && self.legacy_initialized && !modern && only_params(&params,&["_meta"]){self.legacy_ready=true;}
            return None;
        }
        let id=id.unwrap();
        if modern {
            let Some(version)=meta.and_then(|m|m.get(VERSION_KEY)).and_then(Value::as_str) else {
                return Some(err(id,-32602,"Protocol version is required for modern MCP requests"));
            };
            if !meta.and_then(|m|m.get(CAP_KEY)).is_some_and(Value::is_object){
                return Some(err(id,-32602,"Client capabilities are required for modern MCP requests"));
            }
            if meta.and_then(|m|m.get(CLIENT_INFO_KEY)).is_some_and(|v|!implementation(v)){
                return Some(err(id,-32602,"Invalid client implementation metadata"));
            }
            if version!=MODERN{
                return Some(json!({"jsonrpc":"2.0","id":id,"error":{"code":-32022,"message":"Unsupported protocol version",
                    "data":{"supported":[MODERN,LEGACY],"requested":version}}}));
            }
        }else{
            if method=="initialize"{
                if !params.get("protocolVersion").is_some_and(Value::is_string) ||
                    !params.get("capabilities").is_some_and(Value::is_object) ||
                    !params.get("clientInfo").is_some_and(implementation){
                    return Some(err(id,-32602,"Invalid initialization parameters"));
                }
                self.legacy_initialized=true;
                self.legacy_ready=false;
                return Some(reply(id,json!({"protocolVersion":LEGACY,"capabilities":{"tools":{"listChanged":false}},
                    "serverInfo":server_info(self.local),"instructions":instructions(self.local)}),false,self.local));
            }
            if method=="ping"{return Some(if only_params(&params,&["_meta"]){reply(id,json!({}),false,self.local)}else{err(id,-32602,"Unknown ping parameter")});}
            if !self.legacy_ready {return Some(err(id,-32602,"Supply modern request metadata or initialize the legacy connection first"));}
        }
        let result=match method {
            "server/discover"=>{
                if !only_params(&params,&["_meta"]){return Some(err(id,-32602,"Unknown discovery parameter"));}
                let mut result=json!({"supportedVersions":[MODERN,LEGACY],"capabilities":{"tools":{"listChanged":false}},
                    "instructions":instructions(self.local)});
                if !self.local{result["ttlMs"]=json!(300000);result["cacheScope"]=json!("public");}
                reply(id,result,true,self.local)
            },
            "tools/list"=>{
                if !only_params(&params,&["_meta","cursor"]){return Some(err(id,-32602,"Unknown list parameter"));}
                if params.get("cursor").is_some_and(|v|!v.is_null()){return Some(err(id,-32602,"No additional pages"));}
                let mut result=json!({"tools":tools(self.local)});
                if modern&&!self.local{result["ttlMs"]=json!(300000);result["cacheScope"]=json!("public");}
                reply(id,result,modern,self.local)
            }
            "tools/call"=>tool_call(id,&params,modern,self.local),
            _=>err(id,-32601,"Method not supported"),
        };
        Some(result)
    }
}
// Bound each frame before extending the Vec. Drain oversized frames, then continue.
fn read_frame(r:&mut impl BufRead)->io::Result<Option<std::result::Result<Vec<u8>,()>>>{
    let mut frame=Vec::new();let mut oversized=false;
    loop{
        let bytes=r.fill_buf()?;
        if bytes.is_empty(){return Ok(None);}
        // An unterminated final fragment is not a complete stdio message.
        let end=bytes.iter().position(|&b|b==b'\n');
        let n=end.map_or(bytes.len(),|i|i+1);
        let payload=if end.is_some(){n-1}else{n};
        if !oversized && frame.len()+payload<=MAX_FRAME{frame.extend_from_slice(&bytes[..payload]);}
        else{oversized=true;frame.clear();}
        r.consume(n);
        if end.is_some(){return Ok(Some(if oversized{Err(())}else{Ok(frame)}));}
    }
}
pub(super) fn serve()->io::Result<()>{serve_mode(false)}
pub(super) fn serve_local()->io::Result<()>{serve_mode(true)}
fn serve_mode(local:bool)->io::Result<()>{
    let mut input=io::stdin().lock();let mut out=io::stdout().lock();let mut state=State{local,..Default::default()};
    while let Some(frame)=read_frame(&mut input)? {
        let response=match frame{
            Err(())=>Some(err(Value::Null,-32600,"Frame exceeds the maximum size")),
            Ok(frame)=>match serde_json::from_slice(&frame){
                Ok(value)=>state.handle(value),
                Err(_)=>Some(err(Value::Null,-32700,"Parse error")),
            },
        };
        if let Some(response)=response{
            serde_json::to_writer(&mut out,&response)?;out.write_all(b"\n")?;out.flush()?;
        }
    }
    Ok(())
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]
    fn explicit_local_mode_separates_tool_registry_and_never_advertises_public_cache(){
        let meta=json!({(VERSION_KEY):MODERN,(CAP_KEY):{}});
        let mut local=State{local:true,..Default::default()};
        let r=local.handle(json!({"jsonrpc":"2.0","id":1,"method":"server/discover","params":{"_meta":meta}})).unwrap();
        assert!(r["result"].get("cacheScope").is_none());
        assert!(r["result"]["instructions"].as_str().unwrap().contains("may log or forward"));
        assert_eq!(r["result"]["_meta"][INFO_KEY]["name"],"bibledesk-local-passage-context");
        let list=local.handle(json!({"jsonrpc":"2.0","id":2,"method":"tools/list","params":{"_meta":meta}})).unwrap();
        assert_eq!(list["result"]["tools"].as_array().unwrap().len(),1);
        assert_eq!(list["result"]["tools"][0]["name"],"bibledesk_local_passage_context");
        assert!(list["result"].get("cacheScope").is_none());
        let args=json!({"edition":"ASV","reference":"Genesis 1:1"});
        let unknown=local.handle(json!({"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"_meta":meta,"name":"bibledesk_verse","arguments":args}})).unwrap();
        assert_eq!(unknown["error"]["code"],-32602);
        let mut public=State::default();
        let refuse=public.handle(json!({"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"_meta":meta,"name":"bibledesk_local_passage_context","arguments":args}})).unwrap();
        assert_eq!(refuse["error"]["code"],-32602);
        let bad=local.handle(json!({"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"_meta":meta,"name":"bibledesk_local_passage_context","arguments":{"edition":"ASV","reference":"Genesis 1:1","path":"private"}}})).unwrap();
        assert_eq!(bad["error"]["code"],-32602);
        let r=local.handle(json!({"jsonrpc":"2.0","id":6,"method":"tools/call","params":{"_meta":meta,"name":"bibledesk_local_passage_context","arguments":args}})).unwrap();
        assert_eq!(r["result"]["structuredContent"]["schema"],super::super::local_passage_context::SCHEMA);
        assert_eq!(r["result"]["structuredContent"]["data"]["reference"]["verse"],1);
        assert!(r["result"]["structuredContent"]["data"].get("reading").is_none());
        let mut legacy=State{local:true,..Default::default()};
        let r=legacy.handle(json!({"jsonrpc":"2.0","id":7,"method":"initialize","params":{"protocolVersion":LEGACY,"capabilities":{},"clientInfo":{"name":"fixture","version":"1"}}})).unwrap();
        assert_eq!(r["result"]["serverInfo"]["name"],"bibledesk-local-passage-context");
        assert!(legacy.handle(json!({"jsonrpc":"2.0","method":"notifications/initialized"})).is_none());
        let r=legacy.handle(json!({"jsonrpc":"2.0","id":8,"method":"tools/list"})).unwrap();
        assert_eq!(r["result"]["tools"].as_array().unwrap().len(),1);
    }
    #[test]
    fn modern_discovery_and_public_tool_schema(){
        let mut s=State::default();
        let meta=json!({(VERSION_KEY):MODERN,(CAP_KEY):{}});
        let res=s.handle(json!({"jsonrpc":"2.0","id":1,"method":"server/discover","params":{"_meta":meta}})).unwrap();
        assert_eq!(res["result"]["resultType"],"complete");
        let res=s.handle(json!({"jsonrpc":"2.0","id":2,"method":"tools/list","params":{"_meta":meta}})).unwrap();
        assert_eq!(res["result"]["tools"].as_array().unwrap().len(),6);
        assert!(res["result"]["tools"].as_array().unwrap().iter().all(|t|t["annotations"]["readOnlyHint"]==true));
    }
    #[test]
    fn legacy_requires_initialize_and_notification(){
        let mut s=State::default();
        assert!(s.handle(json!({"jsonrpc":"2.0","id":1,"method":"tools/list"})).unwrap().get("error").is_some());
        let r=s.handle(json!({"jsonrpc":"2.0","id":2,"method":"initialize","params":{"protocolVersion":LEGACY,"capabilities":{},"clientInfo":{"name":"qa","version":"1"}}})).unwrap();
        assert_eq!(r["result"]["protocolVersion"],LEGACY);
        assert!(s.handle(json!({"jsonrpc":"2.0","method":"notifications/initialized","params":{"_meta":{}}})).is_none());
        assert_eq!(s.handle(json!({"jsonrpc":"2.0","id":3,"method":"tools/list"})).unwrap()["result"]["tools"].as_array().unwrap().len(),6);
        let denied=s.handle(json!({"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"export_notes","arguments":{"path":"C:/private"}}})).unwrap();
        assert_eq!(denied["error"]["code"],-32602);
    }
    #[test]
    fn frame_cap_does_not_break_next_request(){
        let mut data=vec![b'x';MAX_FRAME+1];data.extend_from_slice(b"\n{}\n");
        let mut r=std::io::Cursor::new(data);
        assert!(read_frame(&mut r).unwrap().unwrap().is_err());
        assert_eq!(read_frame(&mut r).unwrap().unwrap().unwrap(),b"{}");
        assert!(read_frame(&mut r).unwrap().is_none());
        let mut partial=std::io::Cursor::new(b"{}".to_vec());
        assert!(read_frame(&mut partial).unwrap().is_none());
    }
    #[test]
    fn invalid_ids_and_missing_modern_metadata_are_rejected(){
        let mut s=State::default();
        let invalid=s.handle(json!({"jsonrpc":"wrong","id":false})).unwrap();
        assert!(invalid.get("id").is_none());
        let missing=s.handle(json!({"jsonrpc":"2.0","id":"missing","method":"server/discover"})).unwrap();
        assert_eq!(missing["id"],"missing");
        assert_eq!(missing["error"]["code"],-32602);
        let no_caps=s.handle(json!({"jsonrpc":"2.0","id":-3,"method":"tools/list","params":{"_meta":{(VERSION_KEY):MODERN}}})).unwrap();
        assert_eq!(no_caps["id"],-3);
        assert_eq!(no_caps["error"]["code"],-32602);
    }
}
