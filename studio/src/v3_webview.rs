//! Isolated compiler process. The compiler runs in the platform WebView,
//! not in a Node process. Only the draft jobs and compiled bytes cross IPC.
use std::{fs, path::PathBuf, time::{Duration,Instant}};
use tauri::{WebviewUrl,WebviewWindowBuilder};
use tiny_http::{Server,Response,Header,Method};

pub fn run(input:PathBuf,output:PathBuf,migration:bool) {
    let execute=||->Result<(),Box<dyn std::error::Error>>{
        let exe=std::env::current_exe()?;
        let installed=exe.parent().ok_or("Missing executable directory")?.join("web-built/site/v3-compiler.js");
        let bundle=if installed.is_file(){installed}else{PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../web-built/site/v3-compiler.js")};
        let compiler=fs::read(bundle)?;
        let jobs=fs::read(input)?;
        let server=Server::http("127.0.0.1:0").map_err(|e|e.to_string())?;
        let mut random=[0u8;24];
        getrandom::fill(&mut random).map_err(|e|e.to_string())?;
        let token=random.iter().map(|b|format!("{b:02x}")).collect::<Vec<_>>().join("");
        let base=format!("/{token}/");
        let port=server.server_addr().to_ip().ok_or("Missing compiler address")?.port();
        let url=format!("http://127.0.0.1:{port}{base}").parse()?;
        let target=output.clone();
        std::thread::spawn(move ||{
            let html=r#"<!doctype html><meta charset="utf-8"><script type="module">
              const worker=new Worker('./run.js',{type:'module'});
              worker.onerror=event=>fetch('./error',{method:'POST',body:event.message||'Compiler worker failed'});
            </script>"#;
            let js=if migration {r#"try {
              const {migrateArchive}=await import('./v3-compiler.js');
              const bytes=new Uint8Array(await (await fetch('./jobs')).arrayBuffer());
              await fetch('./result',{method:'POST',body:await migrateArchive(bytes)});
            } catch(error){await fetch('./error',{method:'POST',body:String(error?.stack??error)});}"#} else {r#"try {
              const {compileJob}=await import('./v3-compiler.js');
              const jobs=await (await fetch('./jobs')).json(), result=Object.create(null);
              for(const [id,events] of Object.entries(jobs)){
                result[id]=Object.create(null);
                for(const [event,job] of Object.entries(events))result[id][event]=Array.from(await compileJob(job));
              }
              await fetch('./result',{method:'POST',body:JSON.stringify(result)});
            } catch(error){await fetch('./error',{method:'POST',body:String(error?.stack??error)});}"#};
            let start=Instant::now();
            while start.elapsed()<Duration::from_secs(180){
                let Ok(Some(mut req))=server.recv_timeout(Duration::from_secs(1)) else {continue};
                let path=req.url().strip_prefix(&base).unwrap_or("").to_owned();
                if req.url()==base && req.method()==&Method::Get {
                    let _=req.respond(Response::from_string(html).with_header(Header::from_bytes("Content-Type","text/html").unwrap()));
                } else if req.method()==&Method::Get && matches!(path.as_str(),"run.js"|"v3-compiler.js"|"jobs"){
                    let (body,mime)=match path.as_str(){"run.js"=>(js.as_bytes().to_vec(),"text/javascript"),"v3-compiler.js"=>(compiler.clone(),"text/javascript"),_=>(jobs.clone(),if migration{"application/octet-stream"}else{"application/json"})};
                    let _=req.respond(Response::from_data(body).with_header(Header::from_bytes("Content-Type",mime).unwrap()));
                } else if req.method()==&Method::Post && matches!(path.as_str(),"result"|"error"){
                    let mut bytes=Vec::new();
                    use std::io::Read;
                    let success=req.as_reader().take(512*1024*1024).read_to_end(&mut bytes).is_ok() && fs::write(&target,bytes).is_ok();
                    let _=req.respond(Response::empty(200));
                    std::process::exit(if success&&path=="result"{0}else{1});
                } else {let _=req.respond(Response::empty(404));}
            }
            let _=fs::write(&target,"AssemblyScript compiler timed out");
            std::process::exit(1);
        });
        tauri::Builder::default().setup(move |app|{
            WebviewWindowBuilder::new(app,"compiler",WebviewUrl::External(url)).visible(false).build()?;
            Ok(())
        }).run(tauri::generate_context!())?;
        Ok(())
    };
    if let Err(error)=execute(){let _=fs::write(output,error.to_string());std::process::exit(1);}
}
