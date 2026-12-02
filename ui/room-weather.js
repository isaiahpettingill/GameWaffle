import {weather_segments} from '../web-built/runtime/runtime.js';

const colors={
  snow:'#f0f6ff',
  rain:'#b1d5f5',
  wind:'#e3f0ff',
};

export function drawWeather(ctx,shader,view,tick,direction) {
  const color=colors[shader.kind];
  if(!color||!shader.strength)return;
  const segments=weather_segments(shader.kind,new Int32Array(view),tick??0,direction,shader.strength);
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
  ctx.strokeStyle=color;
  paths.forEach((path,i)=>{
    ctx.globalAlpha=i/20;
    ctx.stroke(path);
  });
  ctx.restore();
}
