//! Convert old projects in the same isolated WebView as the V3 compiler.
use std::{fs,io, path::{Path,PathBuf},process::Command};
use gamewaffle_compiler::project::{ProjectStore,read_manifest};
use crate::starter_project::Error;
use serde_json::Value;
use tempfile::NamedTempFile;

pub fn upgrade(path:&Path)->Result<PathBuf,Error>{
    let path=path.canonicalize()?;
    let manifest:Value=serde_json::from_slice(&read_manifest(&path)?)?;
    let store=ProjectStore::open(&path)?;
    match manifest["scriptRuntime"].as_str(){
        Some("v3")=>{
            let mut old=false;
            for name in store.list("")?.into_iter().filter(|name|name.ends_with(".as")){
                if std::str::from_utf8(&store.read(&name)?)?.lines().any(|line|["// @gw-config ","// @gw-cache ","// @gw-layout "].iter().any(|prefix|line.trim_start().starts_with(*prefix))){old=true;break;}
            }
            if !old{return Ok(path);}
        },
        None|Some("v2")=>(),
        Some(other)=>return Err(format!("Unsupported scripting runtime: {other}").into()),
    }
    let input=store.export()?;
    let temp=tempfile::tempdir()?;
    let source=temp.path().join("input.waffleproj");
    let output=temp.path().join("output.waffleproj");
    fs::write(&source,input)?;
    let result=Command::new(std::env::current_exe()?).arg("--v3-migrate").arg(source).arg(&output).output()?;
    if !result.status.success(){
        let detail=fs::read_to_string(&output).unwrap_or_else(|_|String::from_utf8_lossy(&result.stderr).into_owned());
        return Err(format!("Project conversion failed: {detail}").into());
    }
    let bytes=fs::read(output)?;
    let converted=ProjectStore::from_archive_bytes(&bytes)?;
    let manifest:Value=serde_json::from_slice(&converted.read("project.json")?)?;
    if manifest["scriptRuntime"]!="v3"{return Err("Converter did not produce a V3 project".into());}
    let folder=path.parent().ok_or("Project needs a parent folder")?;
    let base=(if path.is_dir(){path.file_name()}else{path.file_stem()}).ok_or("Project needs a name")?.to_string_lossy();
    for index in 1.. {
        let suffix=if index==1{String::new()}else{format!("-{index}")};
        let target=folder.join(format!("{base}-v3{suffix}.waffleproj"));
        let mut file=NamedTempFile::new_in(folder)?;
        use std::io::Write;
        file.write_all(&bytes)?;
        match file.persist_noclobber(&target){
            Ok(_)=>return Ok(target),
            Err(error) if error.error.kind()==io::ErrorKind::AlreadyExists=>continue,
            Err(error)=>return Err(error.error.into()),
        }
    }
    unreachable!()
}
