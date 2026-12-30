import {randomBytes} from 'node:crypto';
import assert from 'node:assert/strict';
import {fork,spawn} from 'node:child_process';
import {fileURLToPath} from 'node:url';
const testBinary=process.argv[2];
if(!testBinary)throw Error('explicit isolated Rust test executable required');
const child=fork(fileURLToPath(new URL('./native-device-wire-rust-fixture.mjs',import.meta.url)),[],{
 execArgv:['--import','tsx'],stdio:['ignore','ignore','ignore','ipc']});
let seq=0;const pending=new Map();
child.on('message',m=>{const f=pending.get(m.id);if(f){pending.delete(m.id);clearTimeout(f.timer);f.resolve(m);}});
const command=(kind,more={})=>new Promise((resolve,reject)=>{
 const id=++seq,timer=setTimeout(()=>{pending.delete(id);reject(Error('synthetic fixture command timeout'));},12000);
 pending.set(id,{resolve,timer});child.send({id,kind,...more});
});
const key=randomBytes(32),instance=randomBytes(32).toString('hex');
const clock=Math.floor(Date.now()/1000);
try {
 const data=await command('init',{key:[...key],instance,clock});
 assert.equal(data.ok,true);
 const consent=await command('consent',{enabled:true});assert.equal(consent.ok,true);
 const target=await command('enroll');assert.equal(target.ok,true);
 const other=await command('enroll');assert.equal(other.ok,true);
 const env={...process.env,BD_DEVICE_JOINED_QA:'1',BD_DEVICE_QA_PORT:String(data.port),BD_DEVICE_QA_KEY:key.toString('hex'),
 BD_DEVICE_QA_INSTANCE:instance,BD_DEVICE_QA_GRANT:data.grant,BD_DEVICE_QA_PROOF:data.device,BD_DEVICE_QA_ACCOUNT:data.account,
 BD_DEVICE_QA_TARGET_GRANT:target.grant,BD_DEVICE_QA_TARGET_PROOF:target.device};
 const result=await new Promise((resolve,reject)=>{
  const proc=spawn(process.argv[2],['--ignored','--exact','sync::connected::unified_owner::tests::actual_joined_unified_owner'],{env,stdio:['ignore','pipe','pipe']});
  let stdout='',stderr='';
  proc.stdout.on('data',b=>stdout+=b.toString());proc.stderr.on('data',b=>stderr+=b.toString());
  const timer=setTimeout(()=>{proc.kill();reject(Error('synthetic Rust test timeout'));},45000);
  proc.once('error',error=>{clearTimeout(timer);reject(error);});
  proc.once('exit',(code)=>{clearTimeout(timer);resolve({code,stdout,stderr});});
 });
 if(result.code!==0){process.stdout.write(result.stdout);process.stderr.write(result.stderr);}
 assert.equal(result.code,0);assert.match(result.stdout,/1 passed; 0 failed/);
 process.stdout.write(result.stdout);
}finally {
 try{if(child.connected)await command('close');}catch{}
 if(child.connected)child.disconnect();
 await new Promise(resolve=>{if(child.exitCode!==null||child.signalCode!==null)resolve();else child.once('exit',resolve);});
}
