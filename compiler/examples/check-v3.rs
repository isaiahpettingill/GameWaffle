use gamewaffle_compiler::{build::compile_cartridge, project::ProjectStore};
use ed25519_dalek::SigningKey;
fn main()->Result<(),Box<dyn std::error::Error+Send+Sync>>{
    let path=std::env::args().nth(1).ok_or("Specify project directory")?;
    let out=std::env::args().nth(2).ok_or("Specify output cartridge")?;
    let project=ProjectStore::open(std::path::Path::new(&path))?;
    let cart=compile_cartridge(&project,None,&SigningKey::from_bytes(&[7;32]))?;
    std::fs::write(out,cart)?;
    Ok(())
}
