import {execFileSync} from 'node:child_process';
import {readFile,writeFile} from 'node:fs/promises';
import {join} from 'node:path';

const [dir]=process.argv.slice(2);
if(!dir)throw Error('Usage: node experiments/riscv-vm/wasm-fixtures.mjs FIXTURE_DIRECTORY');
const compile=(name)=>execFileSync('wat2wasm',[join(dir,name+'.wat'),'-o',join(dir,name+'.wasm')],{stdio:'inherit'});

function lower(statements){
  let count=0;
  const field=scope=>{
    if(scope==='global')return ['i64','$i'];
    if(scope==='global_real')return ['f64','$f'];
    throw Error('Unsupported global scope');
  };
  function expression(value){
    if(Number.isSafeInteger(value))return ['i64',`(i64.const ${value})`];
    if(Number.isFinite(value?.real))return ['f64',`(f64.const ${value.real})`];
    if(value?.get==='total'){
      const [type,local]=field(value.scope);
      return [type,`(local.get ${local})`];
    }
    if(value?.calc){
      const [type,left]=expression(value.left),[rightType,right]=expression(value.right);
      if(type!==rightType)throw Error('Unsupported mixed operands');
      return [type,math(type,value.calc,left,right)];
    }
    throw Error('Unsupported expression');
  }
  function math(type,op,left,right){
    if(type==='i64'&&(op==='add'||op==='subtract'))return `(call $checked_${op} ${left} ${right})`;
    const instruction={add:'add',subtract:'sub',multiply:'mul'}[op];
    if(type==='f64'&&instruction)return `(call $finite (f64.${instruction} ${left} ${right}))`;
    throw Error('Unsupported arithmetic');
  }
  function sequence(rows){
    return rows.map(row=>{
      if(row.op==='repeat'&&Number.isSafeInteger(row.times)&&row.times>=0&&row.times<=1024){
        const n=count++;
        return `(local.set $n${n} (i32.const ${row.times}))
          (block $end${n} (loop $loop${n}
            (br_if $end${n} (i32.eqz (local.get $n${n})))
            ${sequence(row.body)}
            (local.set $n${n} (i32.sub (local.get $n${n}) (i32.const 1)))
            (br $loop${n})))`;
      }
      if(row.op==='if'&&row.condition?.action==='a'&&!row.otherwise)
        return `(if (call $input (i32.const 16)) (then ${sequence(row.body)}))`;
      if((row.op==='set'||row.op==='change')&&row.name==='total'){
        const [type,local]=field(row.scope),[valueType,value]=expression(row.value);
        if(type!==valueType)throw Error('Unsupported assignment');
        return `(local.set ${local} ${row.op==='set'?value:math(type,'add',`(local.get ${local})`,value)})`;
      }
      throw Error('Unsupported statement '+row.op);
    }).join('\n');
  }
  const body=sequence(statements);
  const locals=Array.from({length:count},(_,i)=>`(local $n${i} i32)`).join(' ');
  return `(module (import "host" "input" (func $input (param i32) (result i32)))
    (global $integer (mut i64) (i64.const 0)) (global $real (mut f64) (f64.const 0))
    (func (export "integer") (result i64) (global.get $integer))
    (func (export "real") (result f64) (global.get $real))
    (func $finite (param $value f64) (result f64)
      (if (i32.eqz (f64.le (f64.abs (local.get $value)) (f64.const 0x1.fffffffffffffp1023))) (then unreachable))
      (local.get $value))
    (func $checked_add (param $a i64) (param $b i64) (result i64) (local $r i64)
      (local.set $r (i64.add (local.get $a) (local.get $b)))
      (if (i64.lt_s (i64.and (i64.xor (local.get $a) (local.get $r)) (i64.xor (local.get $b) (local.get $r))) (i64.const 0)) (then unreachable))
      (local.get $r))
    (func $checked_subtract (param $a i64) (param $b i64) (result i64) (local $r i64)
      (local.set $r (i64.sub (local.get $a) (local.get $b)))
      (if (i64.lt_s (i64.and (i64.xor (local.get $a) (local.get $b)) (i64.xor (local.get $a) (local.get $r))) (i64.const 0)) (then unreachable))
      (local.get $r))
    (func (export "tick") (local $i i64) (local $f f64) ${locals}
      (local.set $i (global.get $integer)) (local.set $f (global.get $real))
      ${body}
      (global.set $integer (local.get $i)) (global.set $real (local.get $f))))`;
}

for(const name of ['integer','real','host','call0','call1','call64']){
  const unit=JSON.parse(await readFile(join(dir,name+'.json'),'utf8'));
  await writeFile(join(dir,name+'.wat'),lower(unit.events.tick));
  compile(name);
}
await writeFile(join(dir,'input.wat'),`(module
  (global $held (mut i32) (i32.const 16)) (global $calls (mut i32) (i32.const 0))
  (func (export "setHeld") (param i32) (global.set $held (local.get 0)))
  (func (export "calls") (result i32) (global.get $calls))
  (func (export "input") (param i32) (result i32)
    (global.set $calls (i32.add (global.get $calls) (i32.const 1)))
    (i32.and (global.get $held) (local.get 0))))`);
compile('input');
