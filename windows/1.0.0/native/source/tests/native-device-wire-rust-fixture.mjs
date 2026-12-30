// Child fixture: synthetic only, private IPC controls never production routes.
import { readFile } from 'node:fs/promises';
import { randomBytes } from 'node:crypto';
import { PGlite } from '@electric-sql/pglite';
import { drizzle } from 'drizzle-orm/pglite';
import { hashPassword } from '@/lib/password';
import { createNativeSessionAuthority, NATIVE_ORIGIN, NATIVE_AUDIENCE } from '../src/lib/native-session-authority.ts';
import { startNativeAuthorityTransport } from '../src/lib/native-authority-transport.ts';
const fresh=()=>randomBytes(32).toString('hex');
const deployment='transport-fixture';
const ctx={origin:NATIVE_ORIGIN,audience:NATIVE_AUDIENCE,purpose:'enroll-personal-device'};
let pg,authority,transport,secret,instance,device,grant,checks=0,delay=0,clock=1800000000;
let active=false;
const account='fictional_A',email='transport-reader@example.invalid',password='fictional transport password';
async function start(){
 return startNativeAuthorityTransport({enabled:true,port:0,instance,key:Uint8Array.from(secret),deployment},async(c,a)=>{
  ++checks;if(delay)await new Promise(r=>setTimeout(r,delay));
  return authority.client.check(c,a);
 },()=>clock,authority.client);
}
process.on('message',async m=>{
 try {
  if(m.kind==='init'&&!active){
   active=true;secret=m.key;instance=m.instance;clock=m.clock;
   pg=new PGlite();
   await pg.exec('CREATE TABLE users(id text PRIMARY KEY,email text UNIQUE NOT NULL,password_hash text,name text,created_at timestamptz DEFAULT now())');
   await pg.query('INSERT INTO users(id,email,password_hash) VALUES($1,$2,$3)',[account,email,await hashPassword(password)]);
   await pg.exec(await readFile(new URL('../drizzle/private/native-enrollment-v1.sql',import.meta.url),'utf8'));
   authority=createNativeSessionAuthority(drizzle(pg),{enabled:true,origin:NATIVE_ORIGIN,audience:NATIVE_AUDIENCE,deployment},()=>clock);
   device=fresh();const pending=await authority.client.begin({...ctx,email,password,deviceProof:device});
   if(!pending)throw Error('fixture');
   const enrolled=await authority.client.complete({...ctx,challenge:pending.challenge,deviceProof:device,consent:true});
   if(!enrolled)throw Error('fixture');
   grant=enrolled.grant;transport=await start();
   process.send({id:m.id,ok:true,port:transport.port,instance,grant,device,account,clock});
  }else if(m.kind==='consent'){
   const v=await authority.client.setConsent({grant,deviceProof:device},account,'notes',m.enabled);
   process.send({id:m.id,ok:!!v});
  }else if(m.kind==='delay'){delay=m.ms;process.send({id:m.id,ok:true});}
  else if(m.kind==='stats'){process.send({id:m.id,ok:true,checks});}
  else if(m.kind==='restart'){await transport.close();instance=m.instance;transport=await start();process.send({id:m.id,ok:true,port:transport.port});}
  else if(m.kind==='clock'){clock=m.clock;process.send({id:m.id,ok:true});}
  else if(m.kind==='enroll'){
   device=fresh();const pending=await authority.client.begin({...ctx,email,password,deviceProof:device});
   const enrolled=pending&&await authority.client.complete({...ctx,challenge:pending.challenge,deviceProof:device,consent:true});
   if(!enrolled)throw Error('fixture');
   grant=enrolled.grant;process.send({id:m.id,ok:true,grant,device,expires:enrolled.expires});
  }
  else if(m.kind==='revoke'){const v=await authority.client.signOut({grant,deviceProof:device},account);process.send({id:m.id,ok:v});}
  else if(m.kind==='close'){await transport.close();await pg.close();process.send({id:m.id,ok:true});process.disconnect();}
  else process.send({id:m.id,ok:false});
 }catch {process.send({id:m.id,ok:false});}
});
