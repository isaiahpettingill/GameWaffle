import {precipitation_segments,wind_segments} from '../web-built/runtime/runtime.js';

const weather = {
  snow: [80,1,1,'240,246,255'],
  rain: [120,1,5,'177,213,245'],
};

export function drawWeather(ctx,shader,width,height,tick,direction) {
  if(!shader.strength)return;
  const wind=shader.kind==='wind';
  const preset=weather[shader.kind];
  if(wind||preset&&direction!=null){
    const segments=wind?wind_segments(width,height,tick??0,direction??0,shader.strength):
      precipitation_segments(width,height,tick??0,direction,shader.strength,shader.kind==='snow');
    const paths=[];
    for(let i=0;i<segments.length;i+=5){
      const opacity=Math.round(segments[i+4]*20);
      if(opacity===0)continue;
      const path=paths[opacity]??=new Path2D();
      path.moveTo(segments[i],segments[i+1]);
      path.lineTo(segments[i+2],segments[i+3]);
    }
    ctx.save();
    ctx.lineWidth=1;
    ctx.strokeStyle=wind?'#e3f0ff':'rgb('+preset[3]+')';
    paths.forEach((path,i)=>{
      ctx.globalAlpha=i/20;
      ctx.stroke(path);
    });
    ctx.restore();
    return;
  }
  if(!preset)return;
  const [limit,dx,dy,rgb]=preset;
  const count=Math.ceil(limit*shader.strength/100);
  const time=(tick??0)%36000;
  const drift=Math.floor(time*dx/2);
  ctx.fillStyle='rgba('+rgb+','+(65+Math.floor(shader.strength*110/100))/255+')';
  ctx.beginPath();
  for(let i=0;i<count;i++){
    const length=shader.kind==='snow'?1+i%2:1;
    const depth=shader.kind==='snow'?length:5+i%4;
    const x=(i*67+i*i*17+drift)%(width+length)-length;
    const y=(i*53+i*i*23+time*dy)%(height+depth)-depth;
    ctx.rect(x,y,length,depth);
  }
  ctx.fill();
}
