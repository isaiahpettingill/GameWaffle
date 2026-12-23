//! Native Studio and the Node-hosted Studio share one AssemblyScript compiler.
//! The subprocess receives the current validated draft, never the stale
//! on-disk project, and returns only WASM event artifacts.
use crate::{assets::Sprite, project::{Error,ProjectStore}};
use std::collections::BTreeMap;
use ciborium::value::Value;
type Result<T> = std::result::Result<T,Error>;

#[cfg(not(target_arch="wasm32"))]
fn compiler_root()->Result<std::path::PathBuf>{
    if let Some(root)=std::env::var_os("GAMEWAFFLE_COMPILER_ROOT"){
        return Ok(root.into());
    }
    if let Ok(exe)=std::env::current_exe(){
        if let Some(dir)=exe.parent(){
            if dir.join("v3-tools/src/v3/studio-compile.mjs").is_file(){return Ok(dir.join("v3-tools"));}
            if dir.join("src/v3/studio-compile.mjs").is_file(){return Ok(dir.to_owned());}
        }
    }
    let root=std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..");
    if root.join("src/v3/studio-compile.mjs").is_file(){return Ok(root);}
    Err("Cannot find the V3 AssemblyScript compiler".into())
}

#[cfg(not(target_arch="wasm32"))]
pub fn available()->bool {std::env::var_os("GAMEWAFFLE_V3_WEBVIEW").is_some() || compiler_root().is_ok()}
#[cfg(target_arch="wasm32")]
pub fn available()->bool {true}

#[cfg(not(target_arch="wasm32"))]
pub fn attach(store:&ProjectStore,sprites:&mut BTreeMap<String,Sprite>)->Result<()>{
    use std::{process::Command,fs};
    use crate::project::create_archive;
    if let Some(exe)=std::env::var_os("GAMEWAFFLE_V3_WEBVIEW"){
        let temp=tempfile::tempdir()?;
        let input=temp.path().join("jobs.json");
        let output=temp.path().join("results.json");
        use std::sync::{OnceLock,Mutex};
        static GUESTS:OnceLock<Mutex<BTreeMap<String,Vec<u8>>>>=OnceLock::new();
        let cache=GUESTS.get_or_init(||Mutex::new(BTreeMap::new()));
        let mut jobs=BTreeMap::new();
        let mut keys=BTreeMap::new();
        let mut guests=BTreeMap::<String,BTreeMap<String,Vec<u8>>>::new();
        {
            let cached=cache.lock().map_err(|_|"AssemblyScript guest cache locked")?;
            for (id,sprite) in sprites.iter(){
                for (event,program) in &sprite.program {
                    let job=program.v3_job.clone().ok_or_else(||format!("Missing V3 job {id}/{event}"))?;
                    let key=job_key(&job)?;
                    keys.insert((id.clone(),event.clone()),key.clone());
                    if let Some(bytes)=cached.get(&key){
                        guests.entry(id.clone()).or_default().insert(event.clone(),bytes.clone());
                    }else{
                        jobs.entry(id.clone()).or_insert_with(BTreeMap::new).insert(event.clone(),job);
                    }
                }
            }
        }
        if !jobs.is_empty(){
            fs::write(&input,serde_json::to_vec(&jobs)?)?;
            let result=Command::new(exe).arg("--v3-compile").arg(&input).arg(&output).output()?;
            if !result.status.success(){
                let detail=fs::read_to_string(&output).unwrap_or_else(|_|String::from_utf8_lossy(&result.stderr).into_owned());
                return Err(format!("AssemblyScript build failed: {detail}").into());
            }
            let fresh:BTreeMap<String,BTreeMap<String,Vec<u8>>>=serde_json::from_slice(&fs::read(output)?)?;
            let mut cached=cache.lock().map_err(|_|"AssemblyScript guest cache locked")?;
            let mut size:usize=cached.values().map(Vec::len).sum();
            for (id,events) in fresh{
                for (event,bytes) in events{
                    if let Some(key)=keys.get(&(id.clone(),event.clone())){
                        // Bound resident guest memory; large builds may bypass the cache.
                        if bytes.len()<=64*1024*1024{
                            if size+bytes.len()>64*1024*1024||cached.len()>=512{cached.clear();size=0;}
                            size+=bytes.len();
                            cached.insert(key.clone(),bytes.clone());
                        }
                    }
                    guests.entry(id.clone()).or_default().insert(event,bytes);
                }
            }
        }
        for (id,sprite) in sprites {
            for (event,program) in &mut sprite.program{
                let bytes=guests.get_mut(id).and_then(|events|events.remove(event)).ok_or_else(||format!("Missing compiled guest {id}/{event}"))?;
                program.v3=Some(ciborium::from_reader(bytes.as_slice())?);
            }
        }
        return Ok(());
    }
    let root=compiler_root()?;
    let temp=tempfile::tempdir()?;
    let archive=temp.path().join("draft.waffleproj");
    let output=temp.path().join("guests.cbor");
    let files=store.list("")?.into_iter().map(|name|{
        let bytes=store.read(&name)?.into_owned();Ok((name,bytes))
    }).collect::<Result<Vec<_>>>()?;
    create_archive(&archive,files.iter().map(|(name,data)|(name.as_str(),data.as_slice())))?;
    let bundled=root.join(if cfg!(windows){"node.exe"}else{"node"});
    let node=if bundled.is_file(){bundled.into_os_string()}else{std::env::var_os("GAMEWAFFLE_NODE").unwrap_or_else(||"node".into())};
    let mut command=Command::new(node);
    command.current_dir(&root).arg(root.join("src/v3/studio-compile.mjs")).arg(&archive).arg(&output);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000); // Do not open a console for every editor save.
    }
    let result=command.output().map_err(|e|format!("Cannot start AssemblyScript compiler: {e}"))?;
    if !result.status.success(){return Err(format!("AssemblyScript build failed: {}",String::from_utf8_lossy(&result.stderr)).into());}
    let mut guests:BTreeMap<String,BTreeMap<String,Value>>=ciborium::from_reader(fs::File::open(output)?)?;
    for (id,sprite) in sprites{
        for (event,program) in &mut sprite.program{
            program.v3=Some(guests.get_mut(id).and_then(|events|events.remove(event))
                .ok_or_else(||format!("AssemblyScript compiler did not produce {id}/{event}"))?);
        }
    }
    if let Some((id,events))=guests.iter().find(|(_,events)|!events.is_empty()){
        return Err(format!("Native and AssemblyScript compilers disagree on {id}: {:?}",events.keys().collect::<Vec<_>>()).into());
    }
    Ok(())
}
// Browser Studio compiles asynchronously in its service worker. The Rust
// compiler validates the draft first, then requests only missing event artifacts.
// No draft is committed until the complete, validated cartridge is available.
#[cfg(target_arch="wasm32")]
mod browser {
    use super::*;
    use std::cell::RefCell;
    use sha2::{Digest,Sha256};
    use serde_json::Value as Json;
    thread_local! {
        static PENDING: RefCell<BTreeMap<String,Json>> = RefCell::new(BTreeMap::new());
        static CACHE: RefCell<BTreeMap<String,Value>> = RefCell::new(BTreeMap::new());
    }
    pub fn pending()->String {
        PENDING.with(|jobs| serde_json::to_string(&std::mem::take(&mut *jobs.borrow_mut())).expect("serialize V3 jobs"))
    }
    pub fn provide(key:&str, bytes:&[u8])->Result<()> {
        let value= ciborium::from_reader(bytes)?;
        CACHE.with(|cache| cache.borrow_mut().insert(key.to_owned(), value));
        Ok(())
    }
    pub fn clear(){
        PENDING.with(|jobs| jobs.borrow_mut().clear());
        CACHE.with(|cache| cache.borrow_mut().clear());
    }
    pub fn attach(_: &ProjectStore,sprites:&mut BTreeMap<String,Sprite>)->Result<()>{
        let mut missing=false;
        for (id,sprite) in sprites {
            for (event,program) in &mut sprite.program {
                let job=program.v3_job.as_ref().ok_or_else(||format!("Missing V3 compile input: {id}/{event}"))?;
                let key=format!("{:x}",Sha256::digest(serde_json::to_vec(job)?));
                if let Some(value)=CACHE.with(|cache| cache.borrow().get(&key).cloned()) {
                    program.v3=Some(value);
                } else {
                    PENDING.with(|pending| pending.borrow_mut().insert(key,job.clone()));
                    missing=true;
                }
            }
        }
        if missing { return Err("AssemblyScript compilation pending".into()); }
        CACHE.with(|cache|{if cache.borrow().len()>512 {cache.borrow_mut().clear();}});
        Ok(())
    }
}
#[cfg(target_arch="wasm32")]
pub use browser::{attach,pending,provide,clear};

// Parsing is independent from guest compilation. The returned tree lives in
// process memory only; its key includes the exact source and configuration.
#[cfg(target_arch="wasm32")]
thread_local! {
    static PARSER: std::cell::RefCell<Option<Box<dyn Fn(&str)->Result<String>>>> = std::cell::RefCell::new(None);
}
#[cfg(target_arch="wasm32")]
pub fn set_parser(parser:Box<dyn Fn(&str)->Result<String>>){
    PARSER.with(|p|*p.borrow_mut()=Some(parser));
}
#[cfg(target_arch="wasm32")]
pub fn parse_source(job:&serde_json::Value)->Result<serde_json::Value>{
    let input=serde_json::to_string(job)?;
    let result=PARSER.with(|p| {
        let p=p.borrow();
        p.as_ref().ok_or("AssemblyScript parser not initialized")?(&input)
    })?;
    Ok(serde_json::from_str(&result)?)
}

#[cfg(not(target_arch="wasm32"))]
fn job_key(job:&serde_json::Value)->Result<String>{
    use sha2::{Digest,Sha256};
    Ok(format!("{:x}",Sha256::digest(serde_json::to_vec(job)?)))
}

#[cfg(not(target_arch="wasm32"))]
fn parse_cache()->&'static std::sync::Mutex<BTreeMap<String,serde_json::Value>>{
    static CACHE:std::sync::OnceLock<std::sync::Mutex<BTreeMap<String,serde_json::Value>>>=std::sync::OnceLock::new();
    CACHE.get_or_init(||std::sync::Mutex::new(BTreeMap::new()))
}

// Populate the parser cache in one helper process instead of launching a
// platform WebView per source. Invalid files are parsed normally on demand.
#[cfg(not(target_arch="wasm32"))]
pub fn prefetch_sources(jobs:Vec<serde_json::Value>)->Result<()>{
    use std::{process::Command,fs};
    let Some(exe)=std::env::var_os("GAMEWAFFLE_V3_WEBVIEW") else{return Ok(());};
    let mut missing=BTreeMap::new();
    {
        let cache=parse_cache().lock().map_err(|_|"AssemblyScript parser cache locked")?;
        for job in jobs{
            let key=job_key(&job)?;
            if !cache.contains_key(&key){missing.insert(key,job);}
        }
    }
    if missing.is_empty(){return Ok(());}
    let temp=tempfile::tempdir()?;
    let input=temp.path().join("batch.json");
    let output=temp.path().join("result.json");
    fs::write(&input,serde_json::to_vec(&serde_json::json!({"sources":{"parse":{"kind":"parse-batch","jobs":missing}}}))?)?;
    let result=Command::new(exe).arg("--v3-compile").arg(&input).arg(&output).output()?;
    if !result.status.success(){return Err("AssemblyScript parser batch failed".into());}
    let result:BTreeMap<String,BTreeMap<String,Vec<u8>>>=serde_json::from_slice(&fs::read(output)?)?;
    let bytes=result.get("sources").and_then(|events|events.get("parse")).ok_or("Missing parsed sources")?;
    let parsed:BTreeMap<String,serde_json::Value>=ciborium::from_reader(bytes.as_slice())?;
    let mut cache=parse_cache().lock().map_err(|_|"AssemblyScript parser cache locked")?;
    if cache.len()+parsed.len()>1024{cache.clear();}
    cache.extend(parsed);
    Ok(())
}

#[cfg(not(target_arch="wasm32"))]
pub fn parse_source(job:&serde_json::Value)->Result<serde_json::Value>{
    use std::{process::Command,fs};
    type Json=serde_json::Value;
    let input=serde_json::to_vec(job)?;
    let key=job_key(job)?;
    let cache=parse_cache();
    if let Some(value)=cache.lock().map_err(|_|"AssemblyScript parser cache locked")?.get(&key).cloned(){return Ok(value);}
    let temp=tempfile::tempdir()?;
    let source=temp.path().join("parse.json");
    let output=temp.path().join("result.json");
    let value:Json=if let Some(exe)=std::env::var_os("GAMEWAFFLE_V3_WEBVIEW"){
        fs::write(&source,serde_json::to_vec(&serde_json::json!({"source":{"parse":job}}))?)?;
        let result=Command::new(exe).arg("--v3-compile").arg(&source).arg(&output).output()?;
        if !result.status.success(){return Err(format!("AssemblyScript parse failed: {}",fs::read_to_string(&output).unwrap_or_else(|_|String::from_utf8_lossy(&result.stderr).into_owned())).into());}
        let result:BTreeMap<String,BTreeMap<String,Vec<u8>>>=serde_json::from_slice(&fs::read(&output)?)?;
        let bytes=result.get("source").and_then(|events|events.get("parse")).ok_or("Missing parsed script")?;
        ciborium::from_reader(bytes.as_slice())?
    }else{
        let root=compiler_root()?;
        fs::write(&source,input)?;
        let node=std::env::var_os("GAMEWAFFLE_NODE").unwrap_or_else(||"node".into());
        let result=Command::new(node).current_dir(&root).arg(root.join("src/v3/studio-parse.mjs")).arg(&source).arg(&output).output()?;
        if !result.status.success(){return Err(format!("AssemblyScript parse failed: {}",String::from_utf8_lossy(&result.stderr)).into());}
        serde_json::from_slice(&fs::read(&output)?)?
    };
    let mut cache=cache.lock().map_err(|_|"AssemblyScript parser cache locked")?;
    if cache.len()>=1024{cache.clear();}
    cache.insert(key,value.clone());
    Ok(value)
}
