import { decode as decodeQoa } from 'qoa-format';

export function createAudio() {
  let context, master;
  let muted = true, cart, toggleRequest=0;
  const tracks=[.7,.45].map(volume=>({volume,id:undefined,restart:0,generation:0,source:null}));
  const decoded = new Map();
  const effects = new Set();
  function stopTrack(track) {
    track.generation++;
    try { track.source?.stop(); } catch { /* Already stopped. */ }
    track.source=null;
  }
  function startTrack(track) {
    if(!track.source)play(track.id,track.volume,track);
  }
  function setCart(value) {
    for(const track of tracks){
      stopTrack(track);
      track.id=undefined;track.restart=0;
    }
    stopEffects();
    decoded.clear();
    cart = value;
  }
  function decode(id) {
    if (decoded.has(id)) return decoded.get(id);
    const track = cart?.audio[id];
    if (!track || !context) return null;
    const result = (async () => {
      if (track.format !== 'qoa') {
        return context.decodeAudioData(Uint8Array.from(track.data).buffer);
      }
      const sound = decodeQoa(Uint8Array.from(track.data));
      const buffer = context.createBuffer(sound.channelData.length,sound.samples,sound.sampleRate);
      sound.channelData.forEach((channel,index)=>buffer.copyToChannel(channel,index));
      return buffer;
    })();
    decoded.set(id,result);
    return result;
  }
  async function play(id, volume, track, entity) {
    if (muted || !id) return false;
    const generation = track ? ++track.generation : 0, expected = cart;
    const effect = track ? null : {entity, source:null};
    if (effect) effects.add(effect);
    try {
      const buffer = await decode(id);
      if (!buffer || muted || cart !== expected || (track ? generation !== track.generation : !effects.has(effect))) return false;
      const player = context.createBufferSource(), gain = context.createGain();
      player.buffer = buffer;
      player.loop = Boolean(track);
      gain.gain.value = volume;
      player.connect(gain);
      gain.connect(master);
      player.start();
      if (track) track.source=player;
      else {
        effect.source = player;
        player.onended = () => effects.delete(effect);
      }
      return true;
    } catch { return false; }
    finally { if (effect && !effect.source) effects.delete(effect); }
  }
  function stopEffects(entity) {
    for (const effect of effects) {
      if (entity !== undefined && effect.entity !== entity) continue;
      effects.delete(effect);
      try { effect.source?.stop(); } catch { /* Already stopped. */ }
    }
  }
  function apply(commands) {
    for (const command of commands) {
      if (typeof command === 'string') play(command,.65);
      else if (command.kind === 'play') play(command.sound,.65,undefined,command.entity);
      else if (command.kind === 'stop') stopEffects(command.entity);
      else if (command.kind === 'room_changed') {
        for (const effect of effects) effect.entity=undefined;
      }
    }
  }
  function setRoom(id,settings) {
    const room=cart?.rooms[id];
    const next=[settings?.music??room?.music,settings?.ambience??room?.ambience];
    tracks.forEach((track,index)=>{
      const id=next[index]||undefined,restart=settings?.audioRestarts?.[index]??0;
      if(track.id===id&&track.restart===restart)return;
      stopTrack(track);
      track.id=id;track.restart=restart;
      startTrack(track);
    });
  }
  async function setEnabled(enabled) {
    const request=++toggleRequest;
    if(enabled){
      const Context=globalThis.AudioContext??globalThis.webkitAudioContext;
      context ??= new Context();
      if (!master) { master = context.createGain(); master.connect(context.destination); }
      await context.resume();
    }
    if(request!==toggleRequest)return muted;
    muted=!enabled;
    if(muted)tracks.forEach(stopTrack);
    else tracks.forEach(startTrack);
    if (master) master.gain.value = muted ? 0 : 1;
    return muted;
  }
  const toggle=()=>setEnabled(muted);
  function dispose() { toggleRequest++;tracks.forEach(stopTrack); stopEffects(); context?.close().catch(()=>{}); }
  return { setCart, setRoom, apply, setEnabled, toggle, dispose };
}
