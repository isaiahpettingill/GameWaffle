//! Native Studio and the Node-hosted Studio share one AssemblyScript compiler.
//! The subprocess receives the current validated draft, never the stale
//! on-disk project, and returns only WASM event artifacts.
use crate::{assets::Sprite, project::{Error,ProjectStore,create_archive}};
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
pub fn available()->bool {compiler_root().is_ok()}
#[cfg(target_arch="wasm32")]
pub fn available()->bool {false}

#[cfg(not(target_arch="wasm32"))]
pub fn attach(store:&ProjectStore,sprites:&mut BTreeMap<String,Sprite>)->Result<()>{
    use std::{process::Command,fs};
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
#[cfg(target_arch="wasm32")]
pub fn attach(_: &ProjectStore,_:&mut BTreeMap<String,Sprite>)->Result<()>{
    Err("Use the Node-hosted Studio to compile V3 projects; the offline web compiler is not supported yet".into())
}
