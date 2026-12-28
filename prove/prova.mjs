import http from 'node:http'; import { spawn } from 'node:child_process'; import fs from 'node:fs'; import os from 'node:os'; import path from 'node:path'; import { fileURLToPath } from 'node:url'; import assert from 'node:assert/strict';
const T=fs.mkdtempSync(path.join(os.tmpdir(),'ml ')); const ok=path.join(T,'bozze con spazi'), fuori=path.join(T,'fuori'); fs.mkdirSync(ok); fs.mkdirSync(fuori); fs.symlinkSync(fuori,path.join(ok,'link'),'junction'); fs.writeFileSync(path.join(fuori,'segreto.txt'),'x'); fs.writeFileSync(path.join(ok,'in.txt'),'CONTENUTO-INPUT'); fs.writeFileSync(path.join(ok,'grande.txt'),'a b '.repeat(10000));
let modo='codice', ultimo, chiusi=0, inviati=0;
const srv=http.createServer((q,r)=>{ if(q.url==='/v1/models')return r.end('{"data":[{"id":"finto"}]}'); if(q.url==='/props')return r.end('{"default_generation_settings":{"n_ctx":4096}}');
 let b='';q.on('data',d=>b+=d);q.on('end',async()=>{ultimo=JSON.parse(b);inviati=0;let fin=false;r.on('close',()=>{fin=true;chiusi++;});
  const s=(c,k='content',f=null)=>r.write('data: '+JSON.stringify({choices:[{delta:{[k]:c},finish_reason:f}]})+'\n\n');
  if(modo==='500'){r.statusCode=500;return r.end('rotto');}
  if(modo==='codice'){for(const c of ['Ecco:\n```py\n','def f():\n','    return "però"\n','```\nFine'])s(c);s('','content','stop');r.write('data: [DONE]\n\n');return r.end();}
  if(modo==='due'){s('```a\n1\n```\n```b\n2\n```');s('','content','stop');return r.end();}
  if(modo==='tagliato'){s('def g(');s('','content','length');return r.end();}
  if(modo==='interrotto'){s('meta');return r.end();}
  if(modo==='muto')return s('inizio');
  if(modo==='lento'){await new Promise(z=>setTimeout(z,700));s('ok');s('','content','stop');return r.end();}
  const par='In questo paragrafo '+Array.from({length:120},(_,i)=>'parola'+(i*7919%997)).join(' ')+'. ';
  while(!fin&&inviati<20000){inviati++; if(modo==='loop')s('Aspetta, ricontrollo. '); if(modo==='pensa')s('Hmm, vediamo. ','reasoning_content'); if(modo==='lungo')s(par.split(' ')[inviati%122]+' '); if(inviati%50===0)await new Promise(z=>setImmediate(z));} if(!fin)r.end();
 });}); await new Promise(z=>srv.listen(0,'127.0.0.1',z));
const cfgF=path.join(T,'cfg.json'); const cfg=(x={})=>fs.writeFileSync(cfgF,JSON.stringify({indirizzo:`http://127.0.0.1:${srv.address().port}`,cartelle_scrittura:[ok],cartelle_lettura:[ok],secondi_senza_risposta:1,...x}));
function cliente(){const p=spawn('node',[fileURLToPath(new URL('../plugins/team-ai/server/modello-locale.mjs',import.meta.url))],{env:{...process.env,MODELLO_LOCALE_CONFIG:cfgF}});let n=0,buf='';const at=new Map();p.stdout.on('data',d=>{buf+=d;const l=buf.split('\n');buf=l.pop();for(const x of l){const j=JSON.parse(x);at.get(j.id)?.(j);}});p.stderr.on('data',d=>console.log('ERR',''+d));
 const q=(method,params)=>new Promise(z=>{const id=++n;at.set(id,z);p.stdin.write(JSON.stringify({jsonrpc:'2.0',id,method,params})+'\n');});
 return {p,q,t:async(name,a={})=>{const r=(await q('tools/call',{name,arguments:a})).result;return {e:r.isError,x:r.content[0].text};}};}
const c=cliente(); let n=0; const test=async(nome,f)=>{await f();n++;console.log('ok',nome);};
await test('senza configurazione',async()=>{await c.q('initialize',{protocolVersion:'2025-06-18'});assert.equal((await c.q('tools/list')).result.tools.length,1);assert.match((await c.t('stato')).x,/NON DISPONIBILE/);});
cfg(); const f=x=>path.join(ok,x);
await test('stato e avviso contesto',async()=>{assert.equal((await c.q('tools/list')).result.tools.length,3);const r=await c.t('stato');assert.match(r.x,/finto/);assert.match(r.x,/ATTENZIONE/);});
await test('salva solo il codice',async()=>{const r=await c.t('genera_su_file',{compito:'x',file:f('sub/a.py'),file_contesto:[f('in.txt')]});assert.ok(!r.e,r.x);assert.equal(fs.readFileSync(f('sub/a.py'),'utf8'),'def f():\n    return "però"\n');assert.match(ultimo.messages[0].content,/CONTENUTO-INPUT/);assert.equal(ultimo.max_tokens,2000);assert.equal(ultimo.chat_template_kwargs.enable_thinking,false);assert.ok(!r.x.includes('def f'));});
await test('non sovrascrive',async()=>{assert.match((await c.t('genera_su_file',{compito:'x',file:f('sub/a.py')})).x,/esiste/);assert.ok(!(await c.t('genera_su_file',{compito:'x',file:f('sub/a.py'),sovrascrivi:true})).e);});
for(const [k,p] of Object.entries({'fuori':path.join(fuori,'a'),'..':ok+'/../fuori/a','link':f('link/a'),'prefisso simile':ok+'2/a','nascosto':f('.git/hooks/x'),'relativo':'a.py','flusso NTFS':f('a.txt:b'),'nome riservato':f('NUL.txt'),'punto finale':f('a.')})) await test('rifiuta scrittura: '+k,async()=>{const r=await c.t('genera_su_file',{compito:'x',file:p});assert.ok(r.e,r.x);assert.deepEqual(fs.readdirSync(fuori),['segreto.txt']);});
await test('rifiuta lettura fuori',async()=>{for(const p of [path.join(fuori,'segreto.txt'),f('link/segreto.txt')])assert.match((await c.t('rispondi',{compito:'x',file_contesto:[p]})).x,/Fuori/);});
await test('troppo lungo',async()=>assert.match((await c.t('rispondi',{compito:'x',file_contesto:[f('grande.txt')]})).x,/Troppo lungo/));
for(const m of ['loop','pensa','lungo']) await test('ferma loop: '+m,async()=>{modo=m;const k=chiusi;const r=await c.t('genera_su_file',{compito:'x',file:f(m+'.py')});assert.match(r.x,/FERMATO \(loop\)/);assert.ok(!fs.existsSync(f(m+'.py')));await new Promise(z=>setTimeout(z,100));assert.ok(chiusi>k&&inviati<20000);console.log('   fermato dopo',inviati,'pezzi inviati');});
for(const m of ['tagliato','interrotto']) await test(m,async()=>{modo=m;const r=await c.t('genera_su_file',{compito:'x',file:f(m)});assert.match(r.x,new RegExp(m));assert.ok(!fs.existsSync(f(m)));});
await test('silenzio',async()=>{modo='muto';assert.match((await c.t('rispondi',{compito:'x'})).x,/silenzio/);});
await test('due blocchi',async()=>{modo='due';assert.match((await c.t('genera_su_file',{compito:'x',file:f('due')})).x,/NON SALVATO/);});
await test('errore 500',async()=>{modo='500';assert.match((await c.t('rispondi',{compito:'x'})).x,/500/);});
await test('uno alla volta, anche da due sessioni',async()=>{modo='lento';const d=cliente();const a=c.t('rispondi',{compito:'x'});await new Promise(z=>setTimeout(z,250));assert.match((await c.t('rispondi',{compito:'y'})).x,/OCCUPATO/);assert.match((await d.t('rispondi',{compito:'y'})).x,/OCCUPATO/);assert.ok(!(await a).e);assert.ok(!(await d.t('rispondi',{compito:'y'})).e);d.p.stdin.end();});
await test('sessione uccisa: lucchetto liberato',async()=>{modo='muto';cfg({secondi_senza_risposta:30});const d=cliente();d.t('rispondi',{compito:'x'});await new Promise(z=>setTimeout(z,300));d.p.kill('SIGKILL');await new Promise(z=>setTimeout(z,200));modo='codice';assert.ok(!(await c.t('rispondi',{compito:'x'})).e);});
await test('annullamento',async()=>{modo='muto';const k=chiusi;c.p.stdin.write(JSON.stringify({jsonrpc:'2.0',id:900,method:'tools/call',params:{name:'rispondi',arguments:{compito:'x'}}})+'\n');await new Promise(z=>setTimeout(z,200));c.p.stdin.write(JSON.stringify({jsonrpc:'2.0',method:'notifications/cancelled',params:{requestId:900}})+'\n');await new Promise(z=>setTimeout(z,200));assert.ok(chiusi>k);modo='codice';assert.ok(!(await c.t('rispondi',{compito:'x'})).e);});
await test('indirizzo esterno rifiutato',async()=>{cfg({indirizzo:'http://example.com'});assert.match((await c.t('stato')).x,/su questo PC/);});
await test('disco intero e cartelle vuote rifiutati',async()=>{cfg({cartelle_scrittura:[path.parse(ok).root]});assert.ok((await c.t('genera_su_file',{compito:'x',file:f('z')})).e);cfg({cartelle_scrittura:[]});assert.match((await c.t('genera_su_file',{compito:'x',file:f('z')})).x,/Nessuna cartella/);});
await test('modello spento',async()=>{cfg({indirizzo:'http://127.0.0.1:9'});assert.match((await c.t('rispondi',{compito:'x'})).x,/spento|bad port|fetch/);assert.match((await c.t('stato')).x,/NON DISPONIBILE/);});
console.log(n,'prove superate'); c.p.kill(); srv.closeAllConnections(); srv.close(); fs.rmSync(T,{recursive:true});
