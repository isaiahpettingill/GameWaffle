import {encodeScriptSource,gameScriptPath,roomScriptPath} from './script-source.mjs';
import {initialGameScript} from './game-script.mjs';
import {initialRoomScript} from './room-script.mjs';
import {starterRoom} from './room-styles.mjs';

export function starterProject(name, style) {
  const room={title:'First room',...starterRoom(style,16,{cols:24,rows:16})};
  const manifest={name,start:'room',tileSize:16,physicsUnits:'pixels',physicsModel:'collider',
    sprites:{},tiles:{},audio:{},rooms:{room},gameScript:gameScriptPath};
  const roomPath=roomScriptPath('room');
  return {
    'project.json':JSON.stringify(manifest,null,2),
    [gameScriptPath]:encodeScriptSource(gameScriptPath,initialGameScript(manifest,{examples:true})),
    [roomPath]:encodeScriptSource(roomPath,initialRoomScript(room)),
  };
}
