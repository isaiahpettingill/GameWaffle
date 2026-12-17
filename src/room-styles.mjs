const directions=['right','down','left','up'];
const rotations=[0,90,180,270];
export const roomStyles=[['platformer','Platformer'],['top_down','Top-down'],
  ['roguelike','Roguelike'],['scroll','Infinite scroll']];

export function starterRoom(style,size,{cols=28,rows=16}={}){
  const topDown=style==='top_down'||style==='roguelike';
  const room={cols,rows,view:topDown?'top_down':'platformer',entities:[],layers:[
    {name:topDown?'Ground':'Background',order:0,collidable:false,cells:[]},
    {name:topDown?'Walls':'Terrain',order:2,collidable:true,cells:[]},
  ]};
  if(style==='roguelike')room.generation={kind:style,columns:3,rows:3,templates:[]};
  if(style==='scroll'){
    room.generation={kind:style,direction:'right',speed:36,templates:[]};
    room.cols=Math.max(room.cols,Math.ceil(256/size));
    room.rows=Math.max(room.rows,Math.ceil(256/size));
  }
  return room;
}

export function encounterTables(tables,sprites){
  return Object.fromEntries(Object.entries(tables??{}).map(([id,table])=>{
    if(!/^[a-zA-Z_][a-zA-Z_0-9]{0,63}$/.test(id)||typeof table.name!=='string'||!table.name.trim())
      throw Error('Choose a valid encounter table name');
    return [id,encounterChoices(table.choices,sprites,table.name)];
  }));
}

export function encounterChoices(choices,sprites,label){
  if(!Array.isArray(choices)||!choices.length||choices.length>16)throw Error(label+': choose 1–16 encounter outcomes');
  const used=new Set();
  return choices.map(({sprite=null,weight=1})=>{
    if(sprite!==null&&!Object.hasOwn(sprites,sprite))throw Error(label+': unknown encounter entity '+sprite);
    if(used.has(sprite))throw Error(label+': add each outcome once');
    used.add(sprite);
    return {sprite,weight:whole(weight,1,100,'encounter weight')};
  });
}

const whole=(value,min,max,label)=>{
  if(!Number.isInteger(value)||value<min||value>max)throw Error(`Use ${min}–${max} for ${label}`);
  return value;
};
export function planRoomStyles(project,viewFor,size){
  const rooms=project.rooms??{}, roots=new Map(), extra=new Map();
  for(const [id,room] of Object.entries(rooms)){
    const style=room.generation;
    if(style==null)continue;
    if(!['scroll','roguelike'].includes(style.kind))throw Error('Unknown room style in '+id);
    const list=style.templates??[];
    if(!Array.isArray(list)||list.length>16)throw Error(id+': use up to 16 additional room templates');
    const used=new Set();
    const templates=list.map(entry=>{
      const template=entry.room;
      if(typeof template!=='string'||!Object.hasOwn(rooms,template))throw Error(id+': unknown room template '+template);
      if(used.has(template))throw Error(id+': add each room template once');
      if(template!==id&&rooms[template].generation)throw Error(id+': use ordinary rooms as templates');
      used.add(template);
      return {...entry,room:template};
    });
    if(style.kind==='roguelike'){
      const columns=whole(style.columns??3,1,12,'dungeon columns'), rows=whole(style.rows??3,1,12,'dungeon rows');
      if(columns*rows>96)throw Error(id+': use up to 96 dungeon rooms');
      const candidates=(templates.length?templates:[{room:id}]).map(entry=>{
        if(viewFor(entry.room)!=='top_down')throw Error(id+': roguelike templates must be top-down rooms');
        const angles=entry.rotations??[0];
        if(!Array.isArray(angles)||!angles.length||angles.some(angle=>!rotations.includes(angle))||new Set(angles).size!==angles.length)
          throw Error(id+': choose at least one quarter-turn per template');
        return {weight:whole(entry.weight??1,1,100,'room weight'),rooms:angles.map(angle=>{
          if(!angle)return entry.room;
          const variant=`@rotate/${entry.room}/${angle}`;
          extra.set(variant,{source:entry.room,turns:angle/90});
          return variant;
        })};
      });
      if(viewFor(id)!=='top_down')throw Error(id+': a roguelike entrance must be top-down');
      roots.set(id,{kind:'roguelike',columns,rows,candidates,branches:style.branches!==false});
    }else{
      const direction=style.direction??'right';
      if(!directions.includes(direction))throw Error(id+': choose a scroll direction');
      const speed=whole(style.speed??36,1,600,'scroll speed');
      const horizontal=direction==='left'||direction==='right';
      if((horizontal?room.cols:room.rows)*size<256)throw Error(id+': scroll sections must be at least 256 pixels long');
      const course=[id,...templates.map(entry=>entry.room).filter(template=>template!==id)];
      const sections=course.map((source,index)=>{
        const candidate=rooms[source];
        if(candidate.cols!==room.cols||candidate.rows!==room.rows||viewFor(source)!==viewFor(id))
          throw Error(id+': scroll sections must match the entrance size and view');
        const key=`@scroll/${id}/${index}`;
        extra.set(key,{source,scroll:id,index});
        return key;
      });
      roots.set(id,{kind:'scroll',direction,speed,sections});
    }
  }
  return {roots,extra};
}

export function rotatePoint(x,y,width,height,turns){
  return turns===1?[height-y,x]:turns===2?[width-x,height-y]:turns===3?[y,width-x]:[x,y];
}

export function rotateRoom(room,size,turns){
  const {cols,rows}=room;
  return {...room,cols:turns%2?rows:cols,rows:turns%2?cols:rows,
    entities:(room.entities??[]).map(entity=>{
      const [x,y]=rotatePoint(entity.x,entity.y,cols*size,rows*size,turns);
      return {...entity,x,y};
    }),
    layers:(room.layers??[]).map(layer=>({...layer,cells:(layer.cells??[]).map(([x,y,tile,variant])=>[
      ...rotatePoint(x,y,cols-1,rows-1,turns),tile,variant,x,y,
    ])})),
  };
}

const withoutRunWalls=(room,horizontal)=>room.solids.filter(solid=>horizontal
  ? solid.x>=0&&solid.x<=room.width : solid.y>=0&&solid.y<=room.height);
export function stitchScroll(room,previous,next,images,previousImages,nextImages,direction,frames){
  const horizontal=direction==='right'||direction==='left';
  const sign=direction==='left'||direction==='up'?-1:1;
  const extent=horizontal?room.width:room.height;
  const solids=withoutRunWalls(room,horizontal);
  for(const [side,source,art] of [[-1,previous,previousImages],[1,next,nextImages]]){
    const x=horizontal?extent*sign*side:0,y=horizontal?0:extent*sign*side;
    for(const layer of source.baked){
      if(layer.image==='room/background')continue;
      const image=`scroll/${side}/${layer.image}`;
      images.set(image,art.get(layer.image));
      room.baked.push({...layer,image,x:layer.x+x,y:layer.y+y});
    }
    for(const spawn of source.entities){
      if(!spawn.tile||spawn.conditions?.length||!spawn.clip?.length)continue;
      const image=`scroll/${side}/tile/${spawn.clip[0].image}`;
      images.set(image,frames.get(spawn.clip[0].image));
      room.baked.push({image,layer:spawn.layer,x:spawn.x+x-source.size/2,y:spawn.y+y-source.size/2});
      const collider=spawn.clip[0].collider;
      if(['static','one_way'].includes(spawn.physics?.mode)&&collider?.[0]?.kind!=='empty')
        solids.push({x:spawn.x+x,y:spawn.y+y,width:source.size,height:source.size,physics:spawn.physics,...(collider?{collider}:{})});
    }
    for(const solid of withoutRunWalls(source,horizontal)){
      if(solid.physics.mode==='static'&&!solid.seamGate)solids.push({...solid,x:solid.x+x,y:solid.y+y});
    }
  }
  room.solids=solids.sort((a,b)=>Number(b.physics.mode==='static')-Number(a.physics.mode==='static'));
  room.scrollAxis=horizontal?'x':'y';
}
