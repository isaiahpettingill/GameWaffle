import {decodeCbor} from '../src/cartridge.mjs';
import {instanceNames} from '../src/instances.mjs';

async function previewHashes(previews,tilesOnly){
  const hashes={};
  const jobs=[];
  const hash=(id,bytes)=>jobs.push(crypto.subtle.digest('SHA-256',bytes).then(data=>{hashes[id]=Array.from(new Uint8Array(data),n=>n.toString(16).padStart(2,'0')).join('');}));
  for(const [id,data] of Object.entries(tilesOnly?previews:previews.tilePreviews??{}))data.variants.forEach((bytes,index)=>hash('tile/'+id+'/'+index,bytes));
  if(!tilesOnly){
    for(const [id,bytes] of Object.entries(previews.spritePreviews??{}))hash('sprite/'+id,bytes);
    if(previews.coverArt)hash('cover',previews.coverArt);
  }
  await Promise.all(jobs);
  return hashes;
}

self.onmessage=async ({data:{id,action,args}})=>{
  try{
    let result;
    switch(action){
      case 'validate': {
        const {source,moduleName,registry,original,base,v3}=args;
        const {validateUnit,validateText}=await import('./script-validation.js');
        const {parseV3,recursiveRoutines}=await import('../src/v3/source.mjs');
        const unit=v3?parseV3(source,{moduleName,original}):await validateText(source,moduleName,registry,base);
        if(v3){await validateUnit(unit,moduleName,registry,source,base);unit.v3Source=source;}
        result={unit,warnings:v3?recursiveRoutines(unit):[]};break;
      }
      case 'format': {
        result=args.v3?(await import('../src/v3/source.mjs')).v3SourceFor(args.unit,args.moduleName):args.unit.source??(await import('../src/wafflescript.mjs')).formatScript(args.unit);break;
      }
      case 'document': {
        const {assemblyDocument,assemblyMetadata}=await import('../src/script-source.mjs');
        result={assemblyDocument:assemblyDocument(args.path,args.unit),assemblyMetadata:assemblyMetadata(args.path,args.unit)};break;
      }
      case 'normalize':result=(await import('../src/v3/routines.mjs')).normalizeV3Routines(args.unit);break;
      case 'cbor':result=decodeCbor(new Uint8Array(args.bytes));break;
      case 'previews': {
        const previews=decodeCbor(new Uint8Array(args.bytes));
        result={previews,hashes:await previewHashes(previews,args.tilesOnly)};break;
      }
      case 'json':result=JSON.parse(new TextDecoder().decode(args.bytes));break;
      case 'manifest':{
        const value=JSON.parse(new TextDecoder().decode(args.bytes));
        if(value.project){
          for(const map of Object.values(value.project.rooms)){
            map.entities??=[];map.layers??=[];
            const names=instanceNames(map.entities);
            map.entities.forEach((entity,index)=>{entity.name=names[index];});
          }
        }
        result={value,snapshot:value.project?JSON.stringify(value.project):''};break;
      }
      default:throw Error('Unknown editor worker job');
    }
    self.postMessage({id,result});
  }catch(error){self.postMessage({id,error:{message:error.message,from:error.from,to:error.to}});}
};
