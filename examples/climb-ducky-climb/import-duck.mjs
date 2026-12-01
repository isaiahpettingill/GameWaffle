// Keep the original editable layers and tags. Append one empty frame that can
// be selected before the player's first script tick has had a chance to hide it.
export function addHiddenDuckFrame(source){
  const data=Buffer.from(source);
  const frameCount=data.readUInt16LE(6);
  const firstSize=data.readUInt32LE(128);
  const chunkCount=data.readUInt16LE(134);
  let pos=144;
  for(let i=0;i<chunkCount;i++){
    const size=data.readUInt32LE(pos);
    if(data.readUInt16LE(pos+4)===0x2018){
      const name=Buffer.from('Hidden');
      const tag=Buffer.alloc(19+name.length);
      tag.writeUInt16LE(frameCount,0);
      tag.writeUInt16LE(frameCount,2);
      tag.writeUInt16LE(name.length,17);
      name.copy(tag,19);
      data.writeUInt32LE(size+tag.length,pos);
      data.writeUInt16LE(data.readUInt16LE(pos+6)+1,pos+6);
      const empty=Buffer.alloc(16);
      empty.writeUInt32LE(empty.length,0);
      empty.writeUInt16LE(0xf1fa,4);
      empty.writeUInt16LE(100,8);
      data.writeUInt32LE(firstSize+tag.length,128);
      data.writeUInt16LE(frameCount+1,6);
      data.writeUInt32LE(data.length+tag.length+empty.length,0);
      return Buffer.concat([data.subarray(0,pos+size),tag,data.subarray(pos+size),empty]);
    }
    pos+=size;
  }
  throw Error('Expected Game Boy duck animation tags in the first Aseprite frame');
}
