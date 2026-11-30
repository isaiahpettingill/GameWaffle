// Inspect the compiled collision grid, not visual layers. Only expose air in
// a single connected walkable area, so a template cannot strand a player in
// a disconnected pocket behind a matching doorway.
export function roomPortals(room,sprites){
  const {cols,rows,size,entities,solids}=room;
  const grid=new Uint8Array(cols*rows);
  for(const index of room.blockers)grid[index]=1;
  const mark=(x,y,w,h)=>{
    const left=Math.max(0,Math.floor((x-w/2)/size)),right=Math.min(cols,Math.ceil((x+w/2)/size));
    const top=Math.max(0,Math.floor((y-h/2)/size)),bottom=Math.min(rows,Math.ceil((y+h/2)/size));
    for(let row=top;row<bottom;row++)if(left<right)grid.fill(1,row*cols+left,row*cols+right);
  };
  for(const solid of solids)if(solid.x>0&&solid.x<cols*size&&solid.y>0&&solid.y<rows*size)
    mark(solid.x,solid.y,solid.width,solid.height);
  for(const spawn of entities){
    const sprite=sprites[spawn.sprite];
    const mode=(spawn.physics??sprite?.physics)?.mode;
    if(!['static','breakable','one_way','kinematic'].includes(mode))continue;
    const shapes=sprite?.collider??[];
    if(!shapes.length){
      mark(spawn.x,spawn.y,sprite?.width??size,sprite?.height??size);
      continue;
    }
    for(const shape of shapes){
      if(shape.kind==='circle'){
        mark(spawn.x+shape.center[0],spawn.y+shape.center[1],shape.radius*2,shape.radius*2);
      }else{
        const xs=shape.points.map(([x])=>x),ys=shape.points.map(([,y])=>y);
        const l=Math.min(...xs),r=Math.max(...xs),t=Math.min(...ys),b=Math.max(...ys);
        mark(spawn.x+(l+r)/2,spawn.y+(t+b)/2,r-l,b-t);
      }
    }
  }
  const start=entities.find(entity=>entity.player===0);
  const cx=Math.min(cols-1,Math.floor((start?.x??cols*size/2)/size));
  const cy=Math.min(rows-1,Math.floor((start?.y??rows*size/2)/size));
  let nearest=-1,best=Infinity;
  for(let i=0;i<grid.length;i++)if(!grid[i]){
    const distance=Math.abs(i%cols-cx)+Math.abs(Math.floor(i/cols)-cy);
    if(distance<best){best=distance;nearest=i;}
  }
  if(nearest<0)return [[],[],[],[]];
  const queue=[nearest];grid[nearest]=2;
  const visit=index=>{if(!grid[index]){grid[index]=2;queue.push(index);}};
  for(let i=0;i<queue.length;i++){
    const index=queue[i],x=index%cols;
    if(x>0)visit(index-1);
    if(x+1<cols)visit(index+1);
    if(index>=cols)visit(index-cols);
    if(index+cols<grid.length)visit(index+cols);
  }
  const spans=(length,cell,inside)=>{
    const result=[];
    for(let i=0;i<length;i++){
      if(grid[cell(i)]!==2||grid[inside(i)]!==2)continue;
      const tail=result.at(-1);
      if(tail?.[1]===i*size)tail[1]+=size;
      else result.push([i*size,(i+1)*size]);
    }
    return result;
  };
  return [
    spans(rows,i=>i*cols,i=>i*cols+Math.min(1,cols-1)),
    spans(rows,i=>(i+1)*cols-1,i=>(i+1)*cols-1-Math.min(1,cols-1)),
    spans(cols,i=>i,i=>i+Math.min(1,rows-1)*cols),
    spans(cols,i=>i+(rows-1)*cols,i=>i+Math.max(0,rows-2)*cols),
  ];
}
