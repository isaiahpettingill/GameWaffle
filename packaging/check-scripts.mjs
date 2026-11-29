import assert from 'node:assert/strict';
import {readdir,readFile} from 'node:fs/promises';
import {decodeCbor} from '../src/cartridge.mjs';
import {compileScript} from '../src/script.mjs';
import {parseScript,formatScript,replaceScriptConstants} from '../src/wafflescript.mjs';
import {loadModules} from '../src/modules.mjs';

const folder='demo/scripts/sprites';
for(const name of await readdir(folder)){
  const bytes=await readFile(folder+'/'+name);
  const blocks=name.endsWith('.ws') ? parseScript(bytes.toString('utf8')) : decodeCbor(bytes);
  assert.deepEqual(compileScript(parseScript(formatScript(blocks))),compileScript(blocks));
}
const source=`use score
def double(n)
  return n + n
end
proc award()
  global.points = score.bonus(double(double(1)), 3)
end
on a
  award()
end
`;
const script=parseScript(source);
const modules=await loadModules(script,(file,encoding)=>readFile('demo/'+file,encoding));
const inline=parseScript('on a\n  global.points = ((1 + 1) + (1 + 1)) * 3\nend\n');
assert.deepEqual(compileScript(script,modules),compileScript(inline));
assert.deepEqual(compileScript(script,modules),compileScript(parseScript(formatScript(script)),modules));
const walk=parseScript('on tick\n  walk()\n  builtin.walk(4)\nend\nproc walk()\n  velocity(10, 0)\nend');
assert.deepEqual(walk.events.tick,[{op:'call',name:'walk',args:[]},{op:'walk',speed:4}]);
assert.deepEqual(parseScript(formatScript(walk)),walk);
assert.deepEqual(compileScript(walk),compileScript(parseScript('on tick\n  velocity(10, 0)\n  walk(4)\nend')));
const quoted=parseScript([
  'global `Swim speed` = 2.5',
  'flag `ready?` = false',
  'const `boost #1` = 2.0',
  'def `if`(`input, speed: base`: real, `true`)',
  '  return `input, speed: base` + `true`',
  'end',
  'proc `wait`()',
  '  local_real.`splash\\`\\\\ 🦆` = `if`(global_real.`Swim speed` * const.`boost #1`, 2)',
  '  flag.`ready?` = true',
  'end',
  'on tick',
  '  `wait`()',
  '  wait(2)',
  'end',
].join('\n'));
assert.deepEqual(parseScript(formatScript(quoted)),quoted);
assert.deepEqual(compileScript(quoted),compileScript(parseScript(formatScript(quoted))));
assert.throws(()=>parseScript('on tick\n  local.`a.b` = 1\nend'),/Periods separate scopes/);
assert.throws(()=>parseScript('on tick\n  local.`a = 1\nend'),/Close the name with a backtick/);
assert.throws(()=>parseScript('on tick\n  local.`a\\n` = 1\nend'),/escape a backtick/);
assert.throws(()=>parseScript('proc item_key()\nend'),/reserved for item references/);
assert.throws(()=>compileScript(parseScript('on tick\n  global.result = contact.entity\nend')),/inside for each contact/);
assert.throws(()=>compileScript(parseScript('on tick\n  flag.touch = entity.touching_my_side(entity.id, "diagonal")\nend')),/expects left, right, top, bottom/);
const seconds=parseScript('on a\n  wait_seconds(0.25)\nend');
assert.deepEqual(parseScript(formatScript(seconds)),seconds);
assert.deepEqual(compileScript(seconds),compileScript(parseScript('on a\n  wait(math.ceil(0.25 * 60))\nend')));
assert.throws(()=>compileScript(parseScript('on a\n  wait_seconds("later")\nend')),/numeric/);
assert.throws(()=>compileScript(parseScript('proc spin()\nspin()\nend')),/Recursive/);
assert.throws(()=>compileScript(parseScript('def invalid(n)\nreturn typo\nend')),/parameter/);
assert.throws(()=>parseScript('on tick\n jump(\nend'),e=>e.from===14);
for(const keyword of ['break','continue']){
  assert.throws(()=>compileScript(parseScript(`on tick\n  ${keyword}\nend`)),/inside a loop/);
  assert.throws(()=>compileScript(parseScript(`proc helper()\n  ${keyword}\nend\non tick\n  repeat 1\n    helper()\n  end\nend`)),/inside a loop/);
}
assert.throws(()=>compileScript(parseScript('on tick\n  local.target = each.entity\nend')),/Use each.entity inside for each entity/);
const earlyExit=parseScript('on tick\n repeat 3\n  if action.a\n   continue()\n  end\n  break\n end\n return\nend');
assert.deepEqual(parseScript(formatScript(earlyExit)),earlyExit);
assert.throws(()=>parseScript('on tick\n  return 3\nend'),/without a value/);
console.log('Passed WaffleScript round trips, module expansion, and diagnostics');
const gravity=compileScript(parseScript('on tick\n apply_gravity(none)\nend'));
for(const argument of ['','1'])assert.deepEqual(compileScript(parseScript('on tick\n apply_gravity('+argument+')\nend')),gravity);
assert.notDeepEqual(compileScript(parseScript('on tick\n apply_gravity(0)\nend')),gravity);
assert.throws(()=>compileScript(parseScript('on tick\n jump_force(none)\nend')),/optional/);

const typedSource=`
def label(visible: boolean, name: string)
  return name + "!"
end
def half(amount: real)
  return amount / 2
end
proc set_speed(amount: real)
  set_entity_real(entity.id, "speed", amount)
end
on tick
  local_real.angle = 45
  local_real.speed = half(3)
  set_speed(1)
  velocity(math.clamp(local_real.speed, -2, 2), 0.75)
  entity_velocity(entity.id, 1.25, 0)
  local_bool.active = math.cos(local_real.angle) > 0.5
  local_string.title = label(local_bool.active, text.greeting)
  if local_bool.active
    repeat (1 + 2)
      change local_real.angle by 1.0
    end
    say(local_string.title)
  end
end`;
const typed=parseScript(typedSource);
assert.deepEqual(compileScript(parseScript(formatScript(typed))),compileScript(typed));
for(const [body, expected] of [
  ['local.angle = 1.0',/requires an integer/],
  ['local_real.angle = true',/requires a real/],
  ['local_bool.enabled = "yes"',/requires a boolean/],
  ['local_string.message = true',/requires a string/],
  ['local.foo = math.clamp(1, 0, 2.0)',/Variable foo requires an integer.*Use local_real\.foo to keep decimals.*math.to_integer/],
  ['change global.speed by 0.5',/Variable speed requires an integer.*Use global_real\.speed to keep decimals/],
  ['entity_velocity(1.5, 1.25, 0)',/entity requires an integer/],
  ['local_real.foo = math.clamp(1, "low", 2.5)',/requires numeric values/],
  ['local_real.foo = 1.5 + "2"',/requires a real/],
  ['local.foo = math.random_integer(1.5, 2)',/requires an integer/],
  ['if "yes"\nwait(1)\nend',/requires a boolean/],
  ['wait(1.0)',/requires an integer/],
  ['say(123)',/requires a string/],
  ['local_string.message = label("yes", "hi")',/Parameter visible requires a boolean/],
]){
  assert.throws(()=>compileScript(parseScript(typedSource+'\non start\n'+body+'\nend\n')),expected);
}
assert.throws(()=>compileScript(parseScript('on tick\nsay(text.unknown)\nend'),{},undefined,{text:{}}),/Add .*key .*unknown/);
console.log('Passed typed literals and routine arguments, text round trips, and type errors');

for (const [number,zero] of [['-8','0'],['0.25','0.0']]) {
  const flag = expression => compileScript(parseScript(`on tick\n  flag.ready = ${expression}\nend`));
  assert.deepEqual(flag(number),flag(`${number} != ${zero}`),'Coercion uses a comparison to typed zero');
}

const tunables='const limit = 3 # Maximum shots\nconst gravity = 2.0\n\non tick\n  repeat const.limit\n    apply_gravity(const.gravity)\n  end\nend\n';
const constantUnit=parseScript(tunables);
assert.deepEqual(compileScript(parseScript(formatScript(constantUnit))),compileScript(constantUnit));
const edited=replaceScriptConstants(tunables,constantUnit,{limit:5,gravity:{real:2}});
assert.match(edited,/# Maximum shots/);
assert.equal(replaceScriptConstants(edited,parseScript(edited),{limit:5,gravity:{real:2}}),edited);
assert.throws(()=>compileScript(parseScript(tunables.replace('limit = 3','limit = 3.0'))),/repeat requires an integer/);
assert.throws(()=>compileScript(parseScript(tunables.replace('const limit = 3 # Maximum shots\n',''))),/Unknown constant limit/);
assert.throws(()=>parseScript('const speed = entity.x'),/literal/);

const chain='on tick\n  if action.right\n    velocity(2, 0)\n  elif action.left\n    velocity(-2, 0)\n  else\n    velocity(0, 0)\n  end\nend\n';
const nested=chain.replace('  elif action.left','  else\n    if action.left').replace('  end\nend','    end\n  end\nend');
const thenChain=chain.replace(/^(  (?:if|elif) .+)$/gm,'$1 then');
assert.deepEqual(parseScript(thenChain),parseScript(chain));
assert.deepEqual(compileScript(parseScript(nested)),compileScript(parseScript(chain)));
assert.equal(formatScript(parseScript(nested)),thenChain.trimEnd()+'\n');
const longChain='on tick\nif false\n'+Array.from({length:40},()=> 'elif false\n').join('')+'end\nend\n';
assert.ok(compileScript(parseScript(longChain)).events.tick.b.length>0);
