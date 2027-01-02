import http from 'node:http'; import { execFileSync, spawn, spawnSync } from 'node:child_process'; import fs from 'node:fs'; import os from 'node:os'; import path from 'node:path'; import assert from 'node:assert/strict';
// Le prove sono divise in gruppi indipendenti, ognuno con la sua cartella, le sue porte e i suoi processi. Senza indicarne uno partono
// insieme; "pc" resta per ultimo e da solo, perché guarda i processi di tutto il computer. Uno solo: node prova.mjs <programma> storia
const GROUPS=['base','plancia','rete','coda','motore','immagini','modelli','confronto','storia','pc'],group=process.argv[3];
if(!group){
 const startedAt=Date.now(),runGroup=label=>new Promise(z=>{const source=Date.now(),p=spawn(process.execPath,[process.argv[1],process.argv[2],label]);let text='';for(const s of [p.stdout,p.stderr])s.on('data',d=>text+=d);
  p.on('close',code=>{const [,doneCount,skipped]=/(\d+) prove superate(?:, (\d+) da fare)?/.exec(text)||[];const passed=code===0&&doneCount!==undefined;console.log(`--- ${label}: ${passed?'superato':'FALLITO'} in ${Math.round((Date.now()-source)/1000)} s\n${text.trim()}`);z({nome:label,bene:passed,fatte:+(doneCount||0),saltate:+(skipped||0)});});});
 const outcomes=[...await Promise.all(GROUPS.filter(x=>x!=='pc').map(runGroup)),await runGroup('pc')],sum=k=>outcomes.reduce((a,x)=>a+x[k],0),failed=outcomes.filter(x=>!x.bene).map(x=>x.nome);
 console.log(`${failed.length?`FALLITI: ${failed.join(', ')}. `:''}In tutto ${sum('fatte')} prove superate${sum('saltate')?`, ${sum('saltate')} da fare su GitHub`:''}, ${Math.round((Date.now()-startedAt)/1000)} s`);process.exit(failed.length?1:0);
}
if(!GROUPS.includes(group)){console.error('Gruppo sconosciuto. Ci sono: '+GROUPS.join(', '));process.exit(1);}
const BIN=path.resolve(process.argv[2]); const T=fs.mkdtempSync(path.join(os.tmpdir(),'ml ')); const ok=path.join(T,'bozze con spazi'), outside=path.join(T,'fuori'); fs.mkdirSync(ok); fs.mkdirSync(outside); fs.symlinkSync(outside,path.join(ok,'link'),'junction'); fs.writeFileSync(path.join(outside,'segreto.txt'),'x'); fs.writeFileSync(path.join(ok,'in.txt'),'CONTENUTO-INPUT'); fs.writeFileSync(path.join(ok,'grande.txt'),'a b '.repeat(10000));
let mode='codice', lastRequest, closedCount=0, sentCount=0;
const srv=http.createServer((q,r)=>{ if(q.url==='/v1/models')return r.end('{"data":[{"id":"finto"}]}'); if(q.url==='/props')return r.end('{"default_generation_settings":{"n_ctx":4096}}');
 let b='';q.on('data',d=>b+=d);q.on('end',async()=>{lastRequest=JSON.parse(b);sentCount=0;let fin=false;r.on('close',()=>{fin=true;closedCount++;});
  const s=(c,k='content',f=null)=>r.write('data: '+JSON.stringify({choices:[{delta:{[k]:c},finish_reason:f}]})+'\n\n');
  if(mode==='500'){r.statusCode=500;return r.end('rotto');}
  if(mode==='uso'){s('ok','content','stop');r.write('data: '+JSON.stringify({choices:[],usage:{prompt_tokens:120,completion_tokens:30,prompt_tokens_details:{cached_tokens:100}}})+'\n\ndata: [DONE]\n\n');return r.end();}
  if(mode==='codice'){for(const c of ['Ecco:\n```py\n','def f():\n','    return "però"\n','```\nFine'])s(c);s('','content','stop');r.write('data: [DONE]\n\n');return r.end();}
  if(mode==='due'){s('```a\n1\n```\n```b\n2\n```');s('','content','stop');return r.end();}
  if(mode==='tagliato'){s('def g(');s('','content','length');return r.end();}
  if(mode==='interrotto'){s('meta');return r.end();}
  if(mode==='muto')return s('inizio');
  if(mode==='lento'){await new Promise(z=>setTimeout(z,1700));s('ok');s('','content','stop');return r.end();}
  const par='In questo paragrafo '+Array.from({length:120},(_,i)=>'parola'+(i*7919%997)).join(' ')+'. ';
  while(!fin&&sentCount<20000){sentCount++; if(mode==='loop')s('Aspetta, ricontrollo. '); if(mode==='pensa')s('Hmm, vediamo. ','reasoning_content'); if(mode==='lungo')s(par.split(' ')[sentCount%122]+' '); if(sentCount%50===0)await new Promise(z=>setImmediate(z));} if(!fin)r.end();
 });}); await new Promise(z=>srv.listen(0,'127.0.0.1',z));
const G=path.join(T,'guardiano'), P=path.join(T,'progetto'); fs.mkdirSync(G); fs.mkdirSync(P); const ENV={...process.env,GUARDIANO_CARTELLA:G,GUARDIANO_SENZA_BROWSER:'1',GUARDIANO_SENZA_ICONA:'1',GUARDIANO_IGNORA_GENERATORI:'1',GUARDIANO_CLAUDE:'',CLAUDE_PROJECT_DIR:P,CLAUDE_CONFIG_DIR:path.join(T,'claude')}; const cfgF=path.join(G,'config.json'); const cfg=(x={})=>fs.writeFileSync(cfgF,JSON.stringify({indirizzo:`http://127.0.0.1:${srv.address().port}`,cartelle_scrittura:[ok],cartelle_lettura:[ok],secondi_senza_risposta:2,cpu_carico_max:0,gpu_temp_max:0,gpu_hotspot_max:0,ram_libera_min_gb:0,gpu_carico_max:0,vram_altri_max_mb:0,schermo_intero:false,...x}));
function client(env=ENV){const p=spawn(BIN,['mcp'],{env});let n=0,buf='';const at=new Map();p.stdout.on('data',d=>{buf+=d;const l=buf.split('\n');buf=l.pop();for(const x of l){const j=JSON.parse(x);at.get(j.id)?.(j);}});p.stderr.on('data',d=>console.log('ERR',''+d));
 const q=(method,params)=>new Promise(z=>{const id=++n;at.set(id,z);p.stdin.write(JSON.stringify({jsonrpc:'2.0',id,method,params})+'\n');});
 return {p,q,t:async(name,a={})=>{const r=(await q('tools/call',{name,arguments:a})).result;return {e:r.isError,x:r.content[0].text};}};}
let c=client(); let n=0,currentGroup='base'; const test=async(label,f)=>{if(currentGroup!==group)return;await f();n++;console.log('ok',label);};
// Le prove che dipendono dalla macchina o che la cambiano girano solo su GitHub: altrove risultano saltate, mai superate né fallite.
let skipped=0; const githubOnly=async(label,reason,f)=>{if(currentGroup!==group)return;if(process.env.GITHUB_ACTIONS)return test(label,f);skipped++;console.log('saltata, solo su GitHub:',label+'.',reason);};
await test('senza configurazione',async()=>{await c.q('initialize',{protocolVersion:'2025-06-18'});assert.equal((await c.q('tools/list')).result.tools.length,7);const x=(await c.t('stato')).x;/* Alla porta predefinita può rispondere il modello dell'utente. */if(!await fetch('http://127.0.0.1:8091/v1/models').catch(()=>null))assert.match(x,/NON DISPONIBILE/);assert.doesNotMatch(x,/AGGIORNAMENTO/);assert.match(x,/bozze/);assert.match(x,/unione automatica/);assert.ok(!fs.existsSync(path.join(P,'bozze')));});
cfg(); const f=x=>path.join(ok,x);
await test('stato e avviso contesto',async()=>{assert.equal((await c.q('tools/list')).result.tools.length,7);const r=await c.t('stato');assert.match(r.x,/finto/);assert.match(r.x,/ATTENZIONE/);});
await test('salva solo il codice',async()=>{const r=await c.t('genera_su_file',{compito:'x',file:f('sub/a.py'),file_contesto:[f('in.txt')]});assert.ok(!r.e,r.x);assert.equal(fs.readFileSync(f('sub/a.py'),'utf8'),'def f():\n    return "però"\n');assert.match(lastRequest.messages[0].content,/CONTENUTO-INPUT/);assert.equal(lastRequest.max_tokens,2000);assert.equal(lastRequest.chat_template_kwargs.enable_thinking,false);assert.ok(!r.x.includes('def f'));});
await test('non sovrascrive',async()=>{assert.match((await c.t('genera_su_file',{compito:'x',file:f('sub/a.py')})).x,/esiste/);assert.ok(!(await c.t('genera_su_file',{compito:'x',file:f('sub/a.py'),sovrascrivi:true})).e);});
await test('il solo nome finisce nella cartella consentita',async()=>{const r=await c.t('genera_su_file',{compito:'x',file:'solo-nome.py'});assert.ok(!r.e,r.x);assert.ok(fs.existsSync(f('solo-nome.py')));fs.rmSync(f('solo-nome.py'));});
for(const [k,p] of Object.entries({'fuori':path.join(outside,'a'),'..':ok+'/../fuori/a','link':f('link/a'),'prefisso simile':ok+'2/a','nascosto':f('.git/hooks/x'),'relativo con ..':'../fuori/a','flusso NTFS':f('a.txt:b'),'nome riservato':f('NUL.txt'),'punto finale':f('a.')})) await test('rifiuta scrittura: '+k,async()=>{const r=await c.t('genera_su_file',{compito:'x',file:p});assert.ok(r.e,r.x);assert.deepEqual(fs.readdirSync(outside),['segreto.txt']);});
await test('rifiuta lettura fuori',async()=>{for(const p of [path.join(outside,'segreto.txt'),f('link/segreto.txt')])assert.match((await c.t('rispondi',{compito:'x',file_contesto:[p]})).x,/Fuori/);});
await test('troppo lungo',async()=>assert.match((await c.t('rispondi',{compito:'x',file_contesto:[f('grande.txt')]})).x,/Troppo lungo/));
for(const m of ['loop','pensa','lungo']) await test('ferma loop: '+m,async()=>{mode=m;const k=closedCount;const r=await c.t('genera_su_file',{compito:'x',file:f(m+'.py')});assert.match(r.x,/FERMATO \(loop\)/);assert.ok(!fs.existsSync(f(m+'.py')));await new Promise(z=>setTimeout(z,100));assert.ok(closedCount>k&&sentCount<20000);console.log('   fermato dopo',sentCount,'pezzi inviati');});
for(const m of ['tagliato','interrotto']) await test(m,async()=>{mode=m;const r=await c.t('genera_su_file',{compito:'x',file:f(m)});assert.match(r.x,new RegExp(m));assert.ok(!fs.existsSync(f(m)));});
await test('silenzio',async()=>{mode='muto';assert.match((await c.t('rispondi',{compito:'x'})).x,/silenzio/);});
await test('due blocchi',async()=>{mode='due';assert.match((await c.t('genera_su_file',{compito:'x',file:f('due')})).x,/NON SALVATO/);});
await test('errore 500',async()=>{mode='500';assert.match((await c.t('rispondi',{compito:'x'})).x,/500/);});
await test('uno alla volta, anche da due sessioni',async()=>{mode='lento';const d=client();const a=c.t('rispondi',{compito:'x'});await new Promise(z=>setTimeout(z,1100));assert.match((await c.t('rispondi',{compito:'y'})).x,/OCCUPATO/);assert.match((await d.t('rispondi',{compito:'y'})).x,/OCCUPATO/);assert.ok(!(await a).e);assert.ok(!(await d.t('rispondi',{compito:'y'})).e);d.p.stdin.end();});
await test('sessione uccisa: lucchetto liberato',async()=>{mode='muto';cfg({secondi_senza_risposta:30});const d=client();d.t('rispondi',{compito:'x'});await new Promise(z=>setTimeout(z,1200));d.p.kill('SIGKILL');await new Promise(z=>setTimeout(z,200));mode='codice';assert.ok(!(await c.t('rispondi',{compito:'x'})).e);});
await test('annullamento',async()=>{mode='muto';const k=closedCount;c.p.stdin.write(JSON.stringify({jsonrpc:'2.0',id:900,method:'tools/call',params:{name:'rispondi',arguments:{compito:'x'}}})+'\n');await new Promise(z=>setTimeout(z,1200));c.p.stdin.write(JSON.stringify({jsonrpc:'2.0',method:'notifications/cancelled',params:{requestId:900}})+'\n');await new Promise(z=>setTimeout(z,600));assert.ok(closedCount>k);mode='codice';assert.ok(!(await c.t('rispondi',{compito:'x'})).e);});
await test('indirizzo esterno rifiutato',async()=>{cfg({indirizzo:'http://example.com'});assert.match((await c.t('stato')).x,/su questo PC/);});
await test('disco intero rifiutato',async()=>{cfg({cartelle_scrittura:[path.parse(ok).root]});assert.ok((await c.t('genera_su_file',{compito:'x',file:f('z')})).e);});
await test('modello spento',async()=>{cfg({indirizzo:'http://127.0.0.1:9'});assert.match((await c.t('rispondi',{compito:'x'})).x,/spento/);assert.match((await c.t('stato')).x,/NON DISPONIBILE/);});
await test('crea bozze nel progetto, fuori da git',async()=>{mode='codice';cfg({cartelle_scrittura:[],cartelle_lettura:[]});const b=path.join(P,'bozze');const r=await c.t('genera_su_file',{compito:'x',file:path.join(b,'a.py')});assert.ok(!r.e,r.x);assert.ok(fs.existsSync(path.join(b,'a.py')));assert.equal(fs.readFileSync(path.join(b,'.gitignore'),'utf8'),'*\n');assert.ok((await c.t('genera_su_file',{compito:'x',file:path.join(P,'a.py')})).e);});
await test('bozze: ricordate finché servono, poi cancellate se nessuno le ha toccate',async()=>{
 const b=path.join(P,'bozze'),J=path.join(G,'bozze.json');for(const n of ['tenuta.py','cambiata.py','unita.py'])assert.ok(!(await c.t('genera_su_file',{compito:'x',file:n})).e);
 fs.writeFileSync(path.join(b,'mia.py'),'scritta da altri');fs.renameSync(path.join(b,'unita.py'),path.join(P,'unita.py'));fs.appendFileSync(path.join(b,'cambiata.py'),'# mano');
 let x=(await c.t('stato')).x;assert.match(x,/Bozze non ancora unite: a\.py, tenuta\.py\./);
 const j=fs.readFileSync(J,'utf8');assert.equal(j.match(/"ora"/g).length,2);/* Come testo: JavaScript arrotonda le impronte. */fs.writeFileSync(J,j.replace(/"ora":(\d+)/g,(_,t)=>`"ora":${t-8*86400}`));
 x=(await c.t('stato')).x;assert.doesNotMatch(x,/Bozze non ancora/);assert.deepEqual(fs.readdirSync(b).sort(),['.gitignore','cambiata.py','mia.py']);assert.ok(fs.existsSync(path.join(P,'unita.py')));
 for(const n of ['bozze/cambiata.py','bozze/mia.py','unita.py'])fs.rmSync(path.join(P,n));});
await test('senza elenco legge il progetto, non i file nascosti né altrove',async()=>{mode='codice';cfg({cartelle_scrittura:[],cartelle_lettura:[]});fs.mkdirSync(path.join(P,'src'));fs.writeFileSync(path.join(P,'src','a.txt'),'DAL-PROGETTO');fs.writeFileSync(path.join(P,'.env'),'NASCOSTO');fs.symlinkSync(outside,path.join(P,'src','link'),'junction');
 for(const p of [path.join(P,'src','a.txt'),'src/a.txt']){const r=await c.t('rispondi',{compito:'x',file_contesto:[p]});assert.ok(!r.e,r.x);assert.match(lastRequest.messages[0].content,/DAL-PROGETTO/);}
 for(const p of [path.join(P,'.env'),'.env','src/link/segreto.txt','../fuori/segreto.txt',path.join(outside,'segreto.txt')])assert.ok((await c.t('rispondi',{compito:'x',file_contesto:[p]})).e,p);
 cfg({cartelle_scrittura:[],cartelle_lettura:[ok]});assert.ok((await c.t('rispondi',{compito:'x',file_contesto:[path.join(P,'src','a.txt')]})).e);
 cfg({cartelle_scrittura:[],cartelle_lettura:[]});fs.unlinkSync(path.join(P,'src','link'));fs.rmSync(path.join(P,'src'),{recursive:true});fs.rmSync(path.join(P,'.env'));});
await test('bozze che porta altrove rifiutata',async()=>{const b=path.join(P,'bozze');fs.rmSync(b,{recursive:true});fs.symlinkSync(outside,b,'junction');assert.match((await c.t('genera_su_file',{compito:'x',file:path.join(b,'a.py')})).x,/collegamento/);assert.deepEqual(fs.readdirSync(outside),['segreto.txt']);fs.unlinkSync(b);});
await test('nome breve di Windows',async()=>{if(process.platform!=='win32')return;cfg();fs.mkdirSync(f('.nascosta'));assert.ok((await c.t('genera_su_file',{compito:'x',file:f('NASCOS~1/a')})).e);});
await test('hardware: non parte e si ferma a metà',async()=>{cfg({ram_libera_min_gb:4000});assert.match((await c.t('rispondi',{compito:'x'})).x,/PREFERISCI CLOUD.*RAM/);cfg({secondi_senza_risposta:60});mode='muto';const k=closedCount,r=c.t('rispondi',{compito:'x'});await new Promise(z=>setTimeout(z,1200));cfg({ram_libera_min_gb:4000});assert.match((await r).x,/FERMATO \(hardware\)/);await new Promise(z=>setTimeout(z,200));assert.ok(closedCount>k);});
await test('Solo cloud ferma il compito in corso',async()=>{cfg({secondi_senza_risposta:60});const r=c.t('rispondi',{compito:'x'});await new Promise(z=>setTimeout(z,1200));cfg({preferenza:'cloud'});assert.match((await r).x,/FERMATO \(utente\)/);assert.match((await c.t('rispondi',{compito:'x'})).x,/PREFERISCI CLOUD/);});
const statusBar=(p,windowName='five_hour')=>new Promise(z=>{const b=spawn(BIN,['barra'],{env:ENV});let o='';b.stdout.on('data',d=>o+=d);b.on('close',()=>z(o));b.stdin.end(JSON.stringify({rate_limits:{[windowName]:{used_percentage:p,resets_at:Math.floor(Date.now()/1000)+3600}}}));});
await test('piano quasi finito: preferisce il locale',async()=>{mode='codice';cfg();assert.match(await statusBar(91.4),/91%/);assert.match((await c.t('stato')).x,/PREFERISCI LOCALE.*91%/);assert.ok(!(await c.t('rispondi',{compito:'x'})).e);cfg({ram_libera_min_gb:4000});assert.match((await c.t('stato')).x,/ASPETTA/);assert.match(await statusBar(10),/10%/);cfg();assert.match((await c.t('stato')).x,/EQUILIBRIO/);});
await test('Preferisci locale: niente Sonnet se il modello locale è libero',async()=>{
 const hook=x=>new Promise(z=>{const b=spawn(BIN,['ruoli'],{env:ENV});let o='';b.stdout.on('data',d=>o+=d);b.on('close',()=>z(o&&JSON.parse(o).hookSpecificOutput));b.stdin.end(JSON.stringify({tool_name:'Agent',tool_input:{prompt:'x',...x}}));}),dev={subagent_type:'team-ai:sviluppatore'},denied=async x=>(await hook(x)).permissionDecision==='deny';
 mode='codice';cfg({preferenza:'locale'});assert.match((await c.t('stato')).x,/PREFERISCI LOCALE.*non avviare agenti Sonnet/);assert.ok(await denied(dev));assert.ok(await denied({subagent_type:'general-purpose',model:'sonnet'}));for(const x of [{subagent_type:'team-ai:revisore',model:'sonnet'},{subagent_type:'Explore'}])assert.ok(!await denied(x));
 // Occupato, spento, PC sotto sforzo o altra modalità: gli sviluppatori servono.
 mode='lento';const job=c.t('rispondi',{compito:'x'});await new Promise(z=>setTimeout(z,1100));assert.ok(!await denied(dev));await job;assert.ok(await denied(dev));
 for(const x of [{preferenza:'locale',ram_libera_min_gb:4000},{preferenza:'locale',indirizzo:'http://127.0.0.1:9'},{}]){cfg(x);assert.ok(!await denied(dev));}
 cfg({ruolo_sviluppatore:'opus'});assert.equal((await hook(dev)).updatedInput.model,'opus');mode='codice';cfg();});
await test('percentuali del piano da Claude Code, senza chiederle due volte',async()=>{
 const g=path.join(T,'piano');fs.mkdirSync(g);const CL=path.join(path.dirname(BIN),'examples','claude'+(process.platform==='win32'?'.exe':''));
 const openPopup=async claude=>{const p=spawn(BIN,['plancia'],{env:{...ENV,GUARDIANO_CARTELLA:g,GUARDIANO_CLAUDE:claude,CLAUDECODE:'1',ANTHROPIC_API_KEY:'x'}}),u=await new Promise(z=>p.stdout.on('data',d=>{const m=/http:\S+/.exec(d);if(m)z(new URL(m[0]));}));
  let l;for(let i=0;i<50;i++){l=(await(await fetch(u.origin+'/api/stato',{headers:{'X-Guardiano':u.hash.slice(1)}})).json()).limiti;if(l.errore||l.settimana)break;await new Promise(z=>setTimeout(z,200));}
  p.kill();return l;};
 assert.match((await openPopup('')).errore,/non trovato/);
 const f=path.join(g,'limiti.json'),x=JSON.parse(fs.readFileSync(f,'utf8'));fs.writeFileSync(f,JSON.stringify({...x,chiesto:0,errore:null}));
 let l=await openPopup(CL);assert.equal(l.errore,null);assert.equal(l.cinque_ore.percento,44);assert.equal(l.settimana.percento,91);assert.equal(l.settimana.fonte,'Claude Code');
 const previous=l.settimana.letto;await new Promise(z=>setTimeout(z,1500));l=await openPopup(CL);assert.equal(l.settimana.letto,previous);});
await test('aggiornamenti: solo se accesi in Claude Code, o quando li chiede l\'utente',async()=>{
 const ex=process.platform==='win32'?'.exe':'',CL=path.join(path.dirname(BIN),'examples','claude'+ex),PL=path.join(T,'plugins'),d=path.join(PL,'cache','mio','team','0.0.1','server'),B2=path.join(d,'guardiano'+ex),g=path.join(T,'agg');
 fs.mkdirSync(d,{recursive:true});fs.mkdirSync(g);fs.copyFileSync(BIN,B2);fs.chmodSync(B2,0o755);
 const trial=async(enabled,ask,claude=CL)=>{fs.rmSync(path.join(g,'aggiornamenti.json'),{force:true});fs.writeFileSync(path.join(PL,'known_marketplaces.json'),JSON.stringify({mio:{autoUpdate:enabled}}));
  const p=spawn(B2,['plancia'],{env:{...ENV,GUARDIANO_CARTELLA:g,GUARDIANO_CLAUDE:claude}}),u=await new Promise(z=>p.stdout.on('data',x=>{const m=/http:\S+/.exec(x);if(m)z(new URL(m[0]));})),H={'X-Guardiano':u.hash.slice(1)};
  if(ask)assert.equal((await fetch(u.origin+'/api/aggiorna',{method:'POST',body:'{}',headers:H})).status,200);
  let a;for(let i=0;i<(enabled||ask?50:8);i++){a=(await(await fetch(u.origin+'/api/stato',{headers:H})).json()).aggiornamenti;if(a.chiesto&&!a.in_corso)break;await new Promise(z=>setTimeout(z,200));}
  const exited=new Promise(z=>p.on('exit',z));p.kill();await exited;return a;};
 let a=await trial(false,false);assert.ok(a.possibili&&!a.automatici);assert.equal(a.chiesto,0);
 a=await trial(false,true);assert.ok(a.chiesto>0);assert.equal(a.errore,null);
 a=await trial(true,false);assert.ok(a.automatici&&a.chiesto>0);assert.equal(a.errore,null);
 a=await trial(true,false,'');assert.match(a.errore,/non trovato/);});
currentGroup='plancia';
await test('percentuali del piano scritte insieme da più programmi: non se ne perde nessuna',async()=>{const F=path.join(G,'limiti.json');
 for(let k=0;k<5;k++){fs.rmSync(F,{force:true});await Promise.all([1,2,3,4].flatMap(p=>[statusBar(p),statusBar(p,'seven_day')]));const l=JSON.parse(fs.readFileSync(F,'utf8'));assert.ok(l.cinque_ore&&l.settimana,'giro '+k);}
 fs.rmSync(F);});
await test('plancia: protetta e funzionante',async()=>{await statusBar(10);mode='loop';await c.t('rispondi',{compito:'x'});mode='codice';const p=spawn(BIN,['plancia'],{env:ENV});const url=await new Promise(z=>p.stdout.on('data',d=>{const m=/http:\S+/.exec(d);if(m)z(new URL(m[0]));}));const k=url.hash.slice(1),o=url.origin;
 const q=(via,op={})=>fetch(o+via,{...op,headers:{'X-Guardiano':k,...op.headers}});
 assert.ok((await (await fetch(o)).text()).includes('Guardiano'));assert.equal((await fetch(o+'/api/config')).status,403);assert.equal((await q('/api/config',{headers:{'X-Guardiano':'x'}})).status,403);
 const other=await new Promise(z=>http.get({host:'127.0.0.1',port:url.port,path:'/',headers:{Host:'evil.com'}},r=>{r.resume();z(r.statusCode);}));assert.equal(other,403);
 const {config,consigli:adviceMap}=await (await q('/api/config')).json();assert.deepEqual(Object.keys(adviceMap).sort(),Object.keys(config).sort());assert.equal(adviceMap.contesto.valore,4096);assert.match(adviceMap.ram_libera_min_gb.motivo,/un decimo/);assert.equal(adviceMap.temperatura.motivo,null);const save=x=>q('/api/config',{method:'POST',body:JSON.stringify({...config,...x})});
 assert.equal((await save({gpu_temp_max:70})).status,200);assert.equal(JSON.parse(fs.readFileSync(cfgF)).gpu_temp_max,70);
 for(const x of [{indirizzo:'http://evil.com:80'},{cartelle_scrittura:[path.parse(ok).root]},{cartelle_scrittura:['relativa']},{sottocartella:'../x'},{sottocartella:'.git'},{unione_pr:'boh'},{uso_pc:'boh'},{contesto:-1},{inventato:1}])assert.equal((await save(x)).status,400,JSON.stringify(x));
 assert.equal((await q('/api/limiti',{method:'POST',body:'{"settimana":{"percento":50,"ore":10}}'})).status,200);const s=await (await q('/api/stato')).json();assert.equal(s.limiti.settimana.percento,50);assert.equal(s.limiti.cinque_ore.percento,10);assert.ok(s.hardware.ram_totale_gb>0);assert.match(s.versione,/^\d+\.\d+\.\d+(-mod\d+)?$/);assert.equal(spawnSync(BIN,['versione'],{encoding:'utf8'}).stdout.trim(),s.versione);assert.equal(s.uso.attivo,'personalizzato');assert.equal(s.uso.contesto,config.contesto);assert.equal(s.versione_nuova,null);assert.equal(s.versione_pubblicata,null);assert.ok(s.registro.length>0);assert.ok(!JSON.stringify(s.registro).includes('Aspetta'));const output=new Promise(z=>p.on('exit',z)),t0=Date.now();assert.equal((await q('/api/chiusa',{method:'POST'})).status,200);await output;const t=Date.now()-t0;assert.ok(t>3000&&t<9000,'spenta dopo '+t);});
currentGroup='rete';
// L'accesso è aperto su questo PC, senza passare dalla rete né dal firewall.
await test('rete locale: spenta all\'avvio, link usa e getta, tutto tranne i programmi, niente tracce',async()=>{
 mode='codice';for(const x of ['immagine.txt','immagine.png','immagine-prima-0.png','altro.png'])fs.writeFileSync(path.join(G,x),'RESTO');
 const PORT=await new Promise(z=>{const s=http.createServer().listen(0,'127.0.0.1',()=>{const {port}=s.address();s.close(()=>z(port));});}),start=async(exe=BIN)=>{const p=spawn(exe,['plancia'],{env:{...ENV,GUARDIANO_RETE_PROVA:'127.0.0.1:'+PORT}}),u=await new Promise(z=>p.stdout.on('data',d=>{const m=/http:\S+/.exec(d);if(m)z(new URL(m[0]));}));return {p,o:u.origin,k:u.hash.slice(1)};};
 const ask=(o,k,via,body)=>fetch(o+via,{signal:AbortSignal.timeout(5000),method:body?'POST':'GET',headers:{'X-Guardiano':k},body:body&&JSON.stringify(body)}),json=async(...a)=>{const r=await ask(...a);assert.equal(r.status,200,a[2]+': '+(r.ok?'':await r.clone().text()));return r.json();},code=async(...a)=>(await ask(...a)).status;
 const until=async(f,what,turns=60)=>{for(let i=0;i<turns;i++){const x=await f();if(x)return x;await new Promise(z=>setTimeout(z,200));}assert.fail('tempo scaduto: '+what);};
 const pc=await start(),R='/api/rete',net=async(x=pc)=>(await json(x.o,x.k,'/api/stato')).rete;
 assert.equal((await net()).accesa,false);assert.equal(await code(pc.o,pc.k,R,{azione:'invita'}),400);
 // I file provvisori rimasti da una chiusura improvvisa spariscono, gli altri no.
 await until(()=>!fs.readdirSync(G).some(x=>/^immagine[-.]/.test(x)),'pulizia');assert.ok(fs.existsSync(path.join(G,'altro.png')));fs.rmSync(path.join(G,'altro.png'));
 await json(pc.o,pc.k,R,{azione:'accendi'});const o='http://'+(await until(async()=>{const r=await net();return r.accesa&&r;},'accensione')).indirizzo;
 const {link,qr,scade}=await json(pc.o,pc.k,R,{azione:'invita'}),token=new URL(link).hash.slice(8);assert.ok(link.startsWith(o));assert.equal(token.length,32);assert.equal(qr.length,33);assert.ok(scade>Date.now()/1000);
 // La pagina si apre senza consumare il link, ma da sola non dà nulla. Nemmeno la chiave del PC vale da qui.
 for(let i=0;i<2;i++)assert.ok((await(await fetch(o)).text()).includes('Guardiano'));for(const k of ['','x',pc.k,token])assert.equal(await code(o,k,'/api/stato'),403);
 assert.equal(await new Promise(z=>http.get({host:'127.0.0.1',port:new URL(o).port,path:'/',headers:{Host:'evil.com'}},r=>{r.resume();z(r.statusCode);})),403);
 assert.equal((await fetch(o+'/api/entra',{method:'POST',headers:{'X-Guardiano':token.replace(/./g,'0')}})).status,403);
 const got=await fetch(o+'/api/entra',{method:'POST',headers:{'X-Guardiano':token,'User-Agent':'x iPhone <b>'}});assert.equal(got.status,200);const {chiave:k}=await got.json();
 assert.equal((await fetch(o+'/api/entra',{method:'POST',headers:{'X-Guardiano':token}})).status,403);assert.equal(await code(pc.o,k,'/api/stato'),403);
 let r=await net();assert.deepEqual([r.invito,r.dispositivi.map(d=>d.nome)],[null,['iPhone']]);assert.deepEqual(await net({o,k}),{remoto:true});
 // Impostazioni sì; programmi, percorsi di rete e nuovi inviti no.
 const {config}=await json(o,k,'/api/config');await json(o,k,'/api/config',{...config,gpu_temp_max:71});assert.equal((await json(pc.o,pc.k,'/api/config')).config.gpu_temp_max,71);
 for(const x of [{llama_server:'C:\\x.exe'},{programma_immagini:'x'},{cartelle_lettura:['\\\\altro\\x']}])assert.equal(await code(o,k,'/api/config',{...config,...x}),400);
 assert.equal(await code(o,k,'/api/cerca',{percorso:'\\\\altro\\x'}),400);for(const azione of ['invita','accendi','spegni','scollega'])assert.equal(await code(o,k,R,{azione,id:1}),400);
 // La risposta la vede solo chi l'ha chiesta e non finisce in nessun file.
 await json(o,k,'/api/chat',{messaggi:[{mio:true,testo:'DOMANDA-SEGRETA'}],modello:''});const reply=await until(async()=>{const d=await json(o,k,'/api/diretto');return !d.in_corso&&d;},'chat');assert.match(reply.testo,/però/);assert.match(lastRequest.messages.at(-1).content,/DOMANDA-SEGRETA/);assert.equal((await json(pc.o,pc.k,'/api/diretto')).testo,'');
 for(const x of fs.readdirSync(G).filter(x=>!x.endsWith('.lock')&&fs.statSync(path.join(G,x)).isFile())){const t=fs.readFileSync(path.join(G,x),'utf8');for(const secret of ['DOMANDA-SEGRETA','però',token,k])assert.ok(!t.includes(secret),x);}
 // Una plancia aperta dopo subentra da sola: stesso indirizzo, stessi dispositivi, e nessun rifiuto nel passaggio.
 const seen=new Set();let watched=k,on=true;const polling=(async()=>{while(on){seen.add(await code(o,watched,'/api/stato').catch(()=>0));await new Promise(z=>setTimeout(z,50));}})(),works=()=>code(o,watched,'/api/stato').then(x=>x===200,()=>false);
 const other=await start();await until(async()=>(await net(other)).accesa,'subentro');await until(works,'dispositivo');assert.deepEqual((await net(other)).dispositivi.map(d=>d.nome),['iPhone']);assert.equal((await net()).altrove,true);
 const exited=new Promise(z=>pc.p.on('exit',z));await json(pc.o,pc.k,'/api/chiusa',{});await exited;
 // Chiudere la pagina, sul dispositivo o sul PC, non toglie l'accesso agli altri.
 await json(o,k,'/api/chiusa',{});await json(other.o,other.k,'/api/chiusa',{});await new Promise(z=>setTimeout(z,6500));assert.ok(await works());assert.equal(other.p.exitCode,null);
 // Una versione installata sopra quella in uso prende il suo posto senza aprire nulla.
 const V=path.join(T,'installato');fs.mkdirSync(V);const E=path.join(V,'guardiano'+(process.platform==='win32'?'.exe':''));fs.copyFileSync(BIN,E);const third=await start(E);await until(async()=>(await net(third)).accesa,'terza');
 fs.renameSync(E,E+'.vecchio');fs.copyFileSync(BIN,E);fs.utimesSync(E,new Date(),new Date(Date.now()+60000));await until(async()=>(await net(third)).altrove,'versione installata',150);await until(works,'dispositivo dopo l\'installazione');
 assert.ok(!seen.has(403),[...seen].join());assert.ok(!fs.existsSync(path.join(G,'rete.spegni')));for(const x of fs.readdirSync(G).filter(x=>!x.endsWith('.lock')&&fs.statSync(path.join(G,x)).isFile()))assert.ok(!fs.readFileSync(path.join(G,x),'utf8').includes(k),x);
 // Spenta da una plancia che non ha l'accesso: la porta si chiude. Riaccesa, le chiavi di prima non valgono più.
 on=false;await polling;await json(third.o,third.k,R,{azione:'spegni'});await until(()=>fetch(o).then(()=>false,()=>true),'spegnimento');await until(async()=>!(await net(third)).altrove,'libera');
 // Il programma subentrato non ha una pagina aperta: spento l'accesso deve finire. Su Windows il suo file si cancella solo allora.
 await until(()=>{try{fs.rmSync(E);return true;}catch{return false;}},'fine del programma subentrato',150);
 await json(third.o,third.k,R,{azione:'accendi'});await until(async()=>(await net(third)).accesa,'riaccensione');assert.equal(await code(o,k,'/api/stato'),403);
 // Scollegato o uscito: la chiave non vale più.
 const join=async()=>(await(await fetch(o+'/api/entra',{method:'POST',headers:{'X-Guardiano':new URL((await json(third.o,third.k,R,{azione:'invita'})).link).hash.slice(8)}})).json()).chiave,k2=await join(),k3=await join();
 await json(third.o,third.k,R,{azione:'scollega',id:1});assert.equal(await code(o,k2,'/api/stato'),403);await json(o,k3,'/api/stato');await json(o,k3,R,{azione:'esci'});assert.equal(await code(o,k3,'/api/stato'),403);
 const ended=[other,third].map(x=>x.p.exitCode===null&&new Promise(z=>x.p.on('exit',z)));other.p.kill();third.p.kill();await Promise.all(ended);cfg();});
currentGroup='plancia';
const sandboxed=(x)=>c.t('esegui_isolato',{immagine:'busybox',comando:['true'],...x});
currentGroup='coda';
await test('coda: uno alla volta, priorità, attesa e ripresa',async()=>{
 cfg({secondi_senza_risposta:60});mode='lento';const m=(category,file,x={})=>c.t('metti_in_coda',{tipo:category,compito:'SEGRETO',file:f(file),...x});const Q=path.join(G,'coda.json');
 assert.ok((await m('testo','../fuori/a')).e);assert.ok((await m('video','a')).e);
 const i=await m('immagine','q.png');assert.match(i.x,/numero 1\..*nessun modello per le immagini/);
 for(const [n,p] of [['q1.txt',0],['q2.txt',0],['q3.txt',9]])assert.ok(!(await m('testo',n,{priorita:p})).e);
 let r;for(let k=0;k<8;k++){r=(await c.t('coda',{aspetta_secondi:20})).x;if((r.match(/riuscito/g)||[]).length===3)break;}
 console.log('  ',r.replaceAll('\n',' | '));assert.match(r,/1 q\.png, in attesa: nessun modello/);assert.equal((r.match(/riuscito/g)||[]).length,3);
 const bornAt=n=>fs.statSync(f(n)).mtimeMs;assert.ok(bornAt('q3.txt')<bornAt('q2.txt')&&bornAt('q1.txt')<bornAt('q2.txt'));
 // Solo cloud: aspetta con il motivo, e riparte da solo.
 cfg({preferenza:'cloud'});await m('testo','q4.txt');await new Promise(z=>setTimeout(z,2500));assert.match((await c.t('coda')).x,/q4\.txt, in attesa: PREFERISCI CLOUD/);assert.ok(!fs.existsSync(f('q4.txt')));
 cfg();assert.match((await c.t('coda',{aspetta_secondi:20})).x,/q4\.txt, riuscito/);
 // Togliere un lavoro in corso lo ferma; chiudere la sessione lo lascia alla prossima.
 mode='muto';cfg({secondi_senza_risposta:60});await m('testo','q5.txt');await new Promise(z=>setTimeout(z,2500));const k=closedCount;assert.match((await c.t('coda')).x,/q5\.txt, in corso/);assert.match((await c.t('coda',{annulla:6})).x,/q5\.txt, annullato/);await new Promise(z=>setTimeout(z,900));assert.ok(closedCount>k);assert.ok((await c.t('coda',{annulla:6})).e);
 await m('testo','q6.txt');await new Promise(z=>setTimeout(z,2500));await new Promise(z=>{c.p.on('exit',z);c.p.stdin.end();});mode='codice';assert.match(JSON.stringify(JSON.parse(fs.readFileSync(Q)).lavori.at(-1)),/attesa.*SEGRETO/);
 c=client();for(let k=0;k<40&&!fs.existsSync(f('q6.txt'));k++)await new Promise(z=>setTimeout(z,200));assert.ok(fs.existsSync(f('q6.txt')));
 assert.match((await c.t('coda',{aspetta_secondi:5})).x,/q6\.txt, riuscito/);await c.t('coda',{annulla:1});assert.ok(!fs.readFileSync(Q,'utf8').includes('SEGRETO'));});
currentGroup='plancia';
await test('token usati: ogni risposta una volta, locale a parte, nessun testo salvato',async()=>{
 const S=path.join(T,'claude','projects','p','s1','subagents');fs.mkdirSync(S,{recursive:true});const F=path.join(T,'claude','projects','p','s1.jsonl');
 const x=(id,out,when=new Date())=>JSON.stringify({type:'assistant',timestamp:when.toISOString(),message:{id,model:'claude-opus-5-6',content:[{type:'text',text:'SEGRETO'}],usage:{input_tokens:2,output_tokens:out,cache_read_input_tokens:1000,cache_creation_input_tokens:50}}})+'\n';
 fs.writeFileSync(F,x('a',1)+x('a',40)+x('vecchia',5,new Date(Date.now()-20*864e5))+'{"type":"user","message":{"content":"usage"}}\nrotta\n'+x('b',9).slice(0,50));fs.writeFileSync(path.join(S,'agent-1.jsonl'),x('c',7)+x('a',40));
 const L=path.join(G,'token-locale.json');fs.rmSync(L,{force:true});cfg();mode='uso';assert.ok(!(await c.t('rispondi',{compito:'x'})).e);mode='codice';
 const p=spawn(BIN,['plancia'],{env:ENV});const url=await new Promise(z=>p.stdout.on('data',d=>{const m=/http:\S+/.exec(d);if(m)z(new URL(m[0]));}));
 const nowValue=Math.floor(Date.now()/1000);let t;for(let i=0;i<40&&!t?.cloud;i++){await new Promise(z=>setTimeout(z,100));t=await (await fetch(url.origin+'/api/token',{method:'POST',headers:{'X-Guardiano':url.hash.slice(1)},body:JSON.stringify({oggi:nowValue-7200,settimana:nowValue-7*86400})})).json();}p.kill();
 assert.deepEqual(t.cloud.oggi,{entrata:4,uscita:47,cache_letta:2000,cache_scritta:100});assert.equal(t.cloud.settimana.uscita,47);assert.equal(t.cloud.totale.uscita,52);
 assert.deepEqual(t.locale.oggi,{entrata:20,uscita:30,cache_letta:100,cache_scritta:0});assert.ok(!fs.readFileSync(path.join(G,'token-cloud.json'),'utf8').includes('SEGRETO'));});
await test('codice isolato: cartelle e nomi rifiutati',async()=>{cfg();for(const x of [{cartella:outside},{cartella:f('link')},{cartella:P},{immagine:'--privileged'},{comando:[]}]){const r=await sandboxed(x);assert.ok(r.e,r.x);assert.doesNotMatch(r.x,/NON ESEGUITO|FALLITO|RIUSCITO/);}});
if(process.platform==='linux')await githubOnly('codice isolato: niente rete, niente scrittura, solo le bozze','Serve Docker con l\'immagine busybox.',async()=>{cfg({secondi_massimi:5});
 fs.writeFileSync(f('ciao.sh'),'cat in.txt; ls /sys/class/net');const r=await sandboxed({comando:['sh','ciao.sh']});assert.match(r.x,/RIUSCITO/);assert.match(r.x,/CONTENUTO-INPUT\s*lo\s/);assert.doesNotMatch(r.x,/eth0/);
 assert.match((await sandboxed({comando:['wget','-T','3','-O-','http://1.1.1.1']})).x,/FALLITO[^]*unreachable/);
 assert.match((await sandboxed({comando:['touch','/bozze/nuovo']})).x,/FALLITO[^]*Read-only/);assert.ok(!(await sandboxed({comando:['touch','/tmp/nuovo']})).e);
 assert.match((await sandboxed({comando:['cat','/bozze/link/segreto.txt']})).x,/FALLITO/);
 assert.match((await sandboxed({comando:['sleep','60']})).x,/FERMATO: superati 5/);
 assert.match((await sandboxed({immagine:'inesistente:1'})).x,/NON ESEGUITO.*docker pull/);});
if(process.platform!=='linux'||!process.env.GITHUB_ACTIONS)await test('codice isolato: senza Docker o senza immagine non esegue',async()=>{assert.match((await sandboxed({immagine:'inesistente:1'})).x,/NON ESEGUITO/);});
// Le prove con un modello avviato dal Guardiano: file finti, configurazione, processo in uso.
async function withEngine(){
 const LS=path.join(path.dirname(BIN),'examples','llama-server'+(process.platform==='win32'?'.exe':''));
 const [large,small,broken,drawingModel]=['grande','piccolo','rotto','disegni'].map(x=>{const p=path.join(T,x+'.gguf');fs.writeFileSync(p,'');return p;});
 const tmp=http.createServer();await new Promise(z=>tmp.listen(0,'127.0.0.1',z));const port=tmp.address().port;await new Promise(z=>tmp.close(z));
 const M=(x={})=>cfg({indirizzo:'http://127.0.0.1:'+port,llama_server:LS,modello_normale:large,modello_leggero:small,attesa_cambio_min:0,gpu_carico_max:0,vram_altri_max_mb:0,schermo_intero:false,secondi_senza_risposta:60,...x});
 const pid=()=>JSON.parse(fs.readFileSync(path.join(G,'motore.json'))).processo?.pid,isAlive=p=>{try{process.kill(p,0);return process.platform!=='linux'||!/\) Z /.test(fs.readFileSync(`/proc/${p}/stat`,'utf8'))}catch{return false}};
 const SD=path.join(path.dirname(BIN),'examples','sd-cli'+(process.platform==='win32'?'.exe':'')),I={programma_immagini:SD,modello_immagini:drawingModel,encoder_immagini:small,vae_immagini:large,passi_immagini:5};
 const m=(category,file,x={})=>c.t('metti_in_coda',{tipo:category,compito:'una "volpe" è qui',file:f(file),...x});
 return {LS,SD,I,M,m,pid,vivo:isAlive,porta:port,grande:large,piccolo:small,rotto:broken};}
// La plancia aperta, con le richieste che fa la pagina.
async function withDashboard(){
 const pl=spawn(BIN,['plancia'],{env:ENV}),u=await new Promise(z=>pl.stdout.on('data',d=>{const m=/http:\S+/.exec(d);if(m)z(new URL(m[0]));}));
 const q=async(via,data)=>{const r=await fetch(u.origin+via,{method:data?'POST':'GET',headers:{'X-Guardiano':u.hash.slice(1)},body:data&&JSON.stringify(data)});return r.ok?(r.headers.get('content-type').includes('json')?r.json():r.text()):Promise.reject(new Error(await r.text()));};
 const outcome=async()=>{for(;;){const d=await q('/api/diretto');if(!d.in_corso)return d;await new Promise(z=>setTimeout(z,100));}},chat=async(messages,x={})=>{await q('/api/chat',{messaggi:messages.map((text,i)=>({mio:i%2===0,testo:text})),...x});return outcome();};
 const closeDashboard=async()=>{const stopped=new Promise(z=>pl.on('exit',z));await q('/api/chiusa',{});await stopped;};
 return {u,q,esito:outcome,chat,chiudi:closeDashboard};}
// Un elenco di modelli salvato dalla plancia, con uno per le immagini.
async function withCatalog({SD},q){
 const readConfig=async()=>(await q('/api/config')).config,saveConfig=x=>q('/api/config',x);const baseConfig=await readConfig();
 const [third,drawingFile]=['terzo.gguf','flux-prova.gguf'].map(x=>{const p=path.join(T,'nuovi',x);fs.mkdirSync(path.dirname(p),{recursive:true});fs.writeFileSync(p,'');return p;});
 const newModel=(file,label,category)=>({file,nome:label,tipo:category});const e={...baseConfig,programma_immagini:SD,modello_immagini:drawingFile,modelli:[...baseConfig.modelli,newModel(third,'Terzo','testo'),newModel(drawingFile,'Disegno','immagini')]};
 return {leggiC:readConfig,salvaC:saveConfig,terzo:third,disegno:drawingFile,nuovo:newModel,base:baseConfig,e};}
currentGroup='motore';
await test('motore: avvia, cambia livello, riusa, si spegne',async()=>{
 const {LS,M,pid,vivo:isAlive,porta:port,grande:large,piccolo:small,rotto:broken}=await withEngine();
 M();assert.match((await c.t('stato')).x,/EQUILIBRIO[^]*a riposo/);assert.equal(fs.existsSync(path.join(G,'motore.json'))&&pid()||null,null);
 let r=await c.t('rispondi',{compito:'x'});assert.match(r.x,/sono grande/);const p1=pid();assert.ok(isAlive(p1));
 const log=fs.readFileSync(path.join(G,'motore.log'),'utf8');for(const o of ['--host 127.0.0.1','--cors-origins localhost','--offline','-c 8192'])assert.ok(log.includes(o),o);
 if(process.platform==='win32'){const w=execFileSync('powershell',['-NoProfile','-Command',`(Get-Process -Id ${p1}).MaxWorkingSet.ToInt64()/1GB`],{encoding:'utf8'});assert.equal(Number(w.trim().replace(',','.')),4);}
 await c.t('rispondi',{compito:'x'});assert.equal(pid(),p1,'riavviato senza motivo');
 // Il modello principale cambia: il vecchio processo si chiude e ne parte un altro.
 M({modello_normale:small});r=await c.t('rispondi',{compito:'x'});assert.match(r.x,/sono piccolo/);assert.ok(!isAlive(p1));const p2=pid();assert.notEqual(p1,p2);
 // I livelli di uso del PC: modello, contesto e delega cambiano insieme.
 const engineArgs=()=>fs.readFileSync(path.join(G,'motore.log'),'utf8');
 M({uso_pc:'bilanciato',contesto:16384});assert.match((await c.t('stato')).x,/Limiti: 16384 token in tutto, 2048 di risposta, uso del PC bilanciato/);
 r=await c.t('rispondi',{compito:'x'});assert.match(r.x,/sono grande/);assert.ok(engineArgs().includes('-c 16384'));const pb=pid();
 M({uso_pc:'massimo',contesto:16384});assert.match((await c.t('stato')).x,/LIVELLO MASSIMO/);await c.t('rispondi',{compito:'x'});assert.equal(pid(),pb,'riavviato senza motivo');
 M({uso_pc:'leggero',contesto:16384});assert.match((await c.t('stato')).x,/LIVELLO LEGGERO[^]*Limiti: 8192 token in tutto, 2000 di risposta, uso del PC leggero/);
 r=await c.t('rispondi',{compito:'x'});assert.match(r.x,/sono piccolo/);assert.ok(engineArgs().includes('-c 8192'));const p2b=pid();
 // Solo cloud: la sorveglianza lo spegne.
 assert.ok(!isAlive(p2));M({modello_normale:small,preferenza:'cloud'});for(let i=0;i<30&&isAlive(p2b);i++)await new Promise(z=>setTimeout(z,500));assert.ok(!isAlive(p2b));
 M({modello_normale:broken});r=await c.t('rispondi',{compito:'x'});assert.match(r.x,/chiuso subito[^]*modello rotto/);
 // Un server avviato da altri si usa, ma non si ferma.
 const other=spawn(LS,['-m',large,'--port',String(port),'-c','8192']);await new Promise(z=>setTimeout(z,1500));M({modello_normale:small});r=await c.t('rispondi',{compito:'x'});assert.match(r.x,/sono grande/);M({preferenza:'cloud'});await new Promise(z=>setTimeout(z,6000));assert.ok(isAlive(other.pid));other.kill();await new Promise(z=>setTimeout(z,300));
 // Chiudendo l'ultima sessione il modello si spegne; con un'altra aperta resta.
 M();const d=client();assert.match((await d.t('rispondi',{compito:'x'})).x,/sono grande/);const p3=pid();const finish=x=>new Promise(z=>{x.p.on('exit',z);x.p.stdin.end();});await finish(d);assert.ok(isAlive(p3));
 await finish(c);assert.ok(!isAlive(p3));c=client();
 // Taratura: una alla volta, si interrompe, e un contesto che non parte è solo un limite.
 const trial=(x,later)=>new Promise(z=>{const p=spawn(BIN,['taratura',x],{env:ENV});let o='';for(const s of [p.stdout,p.stderr])s.on('data',d=>o+=d);p.on('close',()=>z(o));later?.();});
 M({preferenza:'cloud'});assert.match(await trial('piccolo'),/Solo cloud/);M({ram_libera_min_gb:4000});assert.match(await trial('piccolo'),/abbastanza RAM/);
 M();const stopNow=trial('grande',async()=>{await new Promise(z=>setTimeout(z,5000));assert.match((await c.t('rispondi',{compito:'x'})).x,/OCCUPATO/);fs.writeFileSync(path.join(G,'taratura.ferma'),'');});assert.match(await stopNow,/annullata/);assert.ok(!fs.existsSync(path.join(G,'modelli-provati.json')));
 M();r=await trial('piccolo');console.log('  ',r.trim());assert.match(r,/contesto fino a 16384 token, 50 token/);assert.equal(JSON.parse(fs.readFileSync(path.join(G,'motore.json'))).processo,null);
 assert.equal(JSON.parse(fs.readFileSync(path.join(G,'modelli-provati.json')))[small].contesto_massimo,16384);
 cfg();});
currentGroup='immagini';
await test('immagini: coda, uso diretto dalla plancia, spegnimento',async()=>{
 const {I,M,m,pid,vivo:isAlive,piccolo:small}=await withEngine();let r;
 // Immagini: Qwen si spegne, l'immagine passa avanti ai testi, poi Qwen riparte da solo.
 M(I);assert.match((await c.t('stato')).x,/Immagini: modello locale pronto/);await c.t('rispondi',{compito:'x'});const p4=pid();assert.ok(isAlive(p4));
 assert.match((await m('immagine','v.jpg')).x,/\.png/);assert.match((await m('immagine','v.png',{larghezza:500})).x,/multipli di 16/);
 await m('immagine','v.png',{altezza:512,seme:7});await m('testo','dopo.txt');await m('immagine','v2.png',{compito:'rotta'});
 let seen='';for(let k=0;k<100&&!fs.existsSync(f('dopo.txt'));k++){await new Promise(z=>setTimeout(z,200));const x=(await c.t('coda')).x;if(/v\.png, in corso: passo \d di 5/.test(x)){seen=x;assert.ok(!isAlive(p4));}}
 assert.ok(seen);assert.equal(fs.readFileSync(f('v.png'),'utf8'),'una "volpe" è qui 1024x512 seme 7');assert.equal(fs.readFileSync(f('dopo.txt'),'utf8'),'sono grande\n');assert.ok(fs.statSync(f('v.png')).mtimeMs<fs.statSync(f('dopo.txt')).mtimeMs);
 r=await c.t('coda',{aspetta_secondi:5});assert.match(r.x,/v2\.png, FALLITO: Generazione non riuscita[^]*descrizione rotta/);for(const x of ['immagine.txt','immagine.png'])assert.ok(!fs.existsSync(path.join(G,x)));
 // Solo cloud la ferma a metà: resta in coda e riparte quando si può.
 await m('immagine','v3.png');M({...I,passi_immagini:50});await new Promise(z=>setTimeout(z,3000));M({...I,preferenza:'cloud'});await new Promise(z=>setTimeout(z,4000));assert.match((await c.t('coda')).x,/v3\.png, in attesa: /);M(I);for(let k=0;k<60&&!fs.existsSync(f('v3.png'));k++)await new Promise(z=>setTimeout(z,300));assert.ok(fs.existsSync(f('v3.png')));
 // Uso diretto dalla plancia: stesso turno, nessun testo salvato, Qwen spento alla fine.
 const {u,q,esito:outcome,chat,chiudi:closeDashboard}=await withDashboard();
 assert.equal((await fetch(u.origin+'/api/immagine')).status,403);
 await assert.rejects(q('/api/immagine',{descrizione:'x',larghezza:512,altezza:512,modifica:true}),/Nessuna immagine/);
 let d1=await chat(['PRIVATO QUANTI']);assert.equal(d1.testo,'sono grande, 1 messaggi');assert.equal(d1.errore,null);assert.equal(d1.modello,'grande');
 d1=await chat(['PRIVATO','sono grande','QUANTI'],{modello:small});assert.equal(d1.testo,'sono piccolo, 3 messaggi');assert.match((await c.t('rispondi',{compito:'x'})).x,/sono grande/);
 // La traduzione usa il modello già acceso, con le istruzioni a parte dal testo.
 await assert.rejects(q('/api/traduci',{testo:' '}),/Scrivi/);await q('/api/traduci',{testo:'PRIVATO QUANTI'});d1=await outcome();assert.equal(d1.errore,null);assert.match(d1.testo,/^sono (grande|piccolo), 2 messaggi$/);
 await assert.rejects(chat([' ']),/Scrivi/);await assert.rejects(q('/api/immagine',{descrizione:'x',larghezza:500,altezza:512}),/multipli/);await assert.rejects(q('/api/immagine',{descrizione:'x',larghezza:2048,altezza:2048}),/troppo grande/);
 // Un'immagine di Claude in corso: la chat aspetta, poi passa davanti agli altri compiti.
 await m('immagine','w1.png');await new Promise(z=>setTimeout(z,1200));await m('immagine','w2.png');await q('/api/chat',{messaggi:[{mio:true,testo:'PRIVATO'}]});await assert.rejects(chat(['x']),/in corso/);let note='';for(let k=0;k<20&&!note;k++){note=(await q('/api/diretto')).nota;await new Promise(z=>setTimeout(z,50));}assert.match(note,/tocca a te/);
 d1=await outcome();assert.equal(d1.testo,'sono grande',d1.errore);assert.ok(fs.existsSync(f('w1.png'))&&!fs.existsSync(f('w2.png')));for(let k=0;k<60&&!fs.existsSync(f('w2.png'));k++)await new Promise(z=>setTimeout(z,300));assert.ok(fs.existsSync(f('w2.png')));
 await q('/api/immagine',{descrizione:'PRIVATO lago',larghezza:512,altezza:512});await new Promise(z=>setTimeout(z,1500));const s1=await q('/api/stato');assert.match(s1.diretto.nota,/passo \d di 5/);assert.equal(s1.modello.in_uso,true);
 d1=await outcome();assert.equal(d1.errore,null);assert.match(await q('/api/immagine'),/^PRIVATO lago 512x512/);assert.ok(!fs.existsSync(path.join(G,'immagini'))&&!fs.existsSync(path.join(G,'immagine.png')));
 await q('/api/immagine',{descrizione:'y',larghezza:512,altezza:512});await new Promise(z=>setTimeout(z,1200));await q('/api/ferma',{});d1=await outcome();assert.match(d1.errore,/annullat/i);assert.match(await q('/api/immagine'),/^PRIVATO lago/);assert.ok(!fs.existsSync(path.join(G,'immagini')));
 for(const x of fs.readdirSync(G).filter(x=>fs.statSync(path.join(G,x)).isFile()))assert.ok(!fs.readFileSync(path.join(G,x),'utf8').includes('PRIVATO'),x);
 M({...I,preferenza:'cloud'});assert.match((await chat(['x'])).errore,/Solo cloud/);M(I);
 M(I);
 // Senza sessioni di Claude: la pagina basta, e chiudendola Qwen si spegne.
 const via=new Promise(z=>c.p.on('exit',z));c.p.stdin.end();await via;assert.equal((await chat(['x'])).testo,'sono grande');const p5=pid();assert.ok(isAlive(p5));
 if(process.env.CI&&process.platform==='win32'){await q('/api/collegamento',{});assert.equal((await q('/api/stato')).collegamento,true);const l=execFileSync('powershell',['-NoProfile','-Command',"$l=(New-Object -ComObject WScript.Shell).CreateShortcut((Join-Path ([Environment]::GetFolderPath('Programs')) 'Guardiano.lnk'));$l.TargetPath+'|'+$l.Arguments"],{encoding:'utf8'}).trim();assert.equal(l.toLowerCase(),(fs.realpathSync.native(BIN)+'|apri').toLowerCase());}
 await closeDashboard();assert.ok(!isAlive(p5));c=client();});
currentGroup='modelli';
await test('modelli: elenco, scelta, passi, modifica e misure grandi',async()=>{
 const k=await withEngine(),{SD,M,grande:large,piccolo:small}=k;M();const {q,esito:outcome,chat,chiudi:closeDashboard}=await withDashboard();let r,d1;
 // Elenco dei modelli: la configurazione vecchia vale finché non si salva, poi resta una copia.
 const oldOne=fs.readFileSync(cfgF,'utf8'),copy=path.join(G,'config-prima-dell-elenco.json');assert.ok(!oldOne.includes('modelli')&&!fs.existsSync(copy));
 const {leggiC:readConfig,salvaC:saveConfig,terzo:third,disegno:drawingFile,nuovo:newModel,base:baseConfig,e}=await withCatalog(k,q);
 assert.deepEqual(baseConfig.modelli.map(x=>[x.nome,x.tipo]),[['grande','testo'],['piccolo','testo']]);assert.equal((await q('/api/stato')).azioni.immagine,false);
 assert.deepEqual((await q('/api/cerca',{percorso:path.join(T,'nuovi')})).trovati.map(x=>[x.nome,x.tipo]),[['flux-prova','immagini'],['terzo','testo']]);
 await assert.rejects(saveConfig({...e,modello_normale:drawingFile}),/non è nell'elenco/);await assert.rejects(saveConfig({...e,modelli:[...e.modelli,newModel(path.join(T,'manca.gguf'),'x','testo')]}),/file esistente/);
 await saveConfig(e);assert.equal(fs.readFileSync(copy,'utf8'),oldOne);assert.equal((await readConfig()).contesto,JSON.parse(oldOne).contesto??8192);assert.deepEqual((await q('/api/stato')).azioni,{chat:true,immagine:true});
 assert.match((await c.t('stato')).x,/puoi sceglierne uno con "modello": grande, principale; piccolo, leggero; Terzo\./);
 r=await c.t('rispondi',{compito:'x',modello:'terzo'});assert.match(r.x,/sono terzo[^]*, Terzo\]/);assert.match((await c.t('rispondi',{compito:'x',modello:'boh'})).x,/sconosciuto: boh\. Disponibili: grande, piccolo, Terzo/);
 d1=await chat(['x'],{modello:third});assert.equal(d1.modello,'Terzo');await q('/api/immagine',{descrizione:'x',larghezza:256,altezza:256,modello:drawingFile});d1=await outcome();assert.equal(d1.errore,null);
 // La sequenza dei passi arriva a sd-cli e non può contenere altre opzioni.
 const withSequence=s=>({...e,modelli:e.modelli.map(x=>x.file===drawingFile?{...x,passi:2,sequenza:s}:x)});for(const s of ['--llm','1.0, 0.5','a;b'])await assert.rejects(saveConfig(withSequence(s)),/sequenza/);
 await saveConfig(withSequence('1.0,0.5,0.0'));await q('/api/immagine',{descrizione:'x',larghezza:256,altezza:256});d1=await outcome();assert.equal(d1.errore,null);assert.match(await q('/api/immagine'),/1\.0,0\.5,0\.0$/);
 const updateEstimate=await q('/api/token',{oggi:0,settimana:0});assert.ok(updateEstimate.immagini.oggi.create>=2&&updateEstimate.immagini.totale.secondi>0);assert.equal((await q('/api/stato')).registro.find(x=>x.strumento==='immagine').misura,'256x256');
 // Una modifica parte dall'ultima immagine, che poi viene sostituita. La visione serve solo in quel caso.
 await saveConfig({...e,modelli:e.modelli.map(x=>x.file===drawingFile?{...x,passi:2,visione:large}:x)});for(const [description,edit] of [['prima',false],['dopo',true]]){await q('/api/immagine',{descrizione:description,larghezza:256,altezza:256,modifica:edit});d1=await outcome();assert.equal(d1.errore,null);const x=await q('/api/immagine');if(edit)assert.match(x,/^dopo 256x256 seme \d+ \[prima: prima 256x256 seme \d+\] con visione$/);else assert.match(x,/^prima 256x256 seme \d+$/);}
 await assert.rejects(q('/api/immagine',{descrizione:'x',larghezza:1536,altezza:1536,modifica:true}),/fino a 1024x1024/);
 // Sopra la misura normale il calcolo va diviso in parti.
 await q('/api/immagine',{descrizione:'grande',larghezza:2048,altezza:1152});d1=await outcome();assert.equal(d1.errore,null);assert.match(await q('/api/immagine'),/^grande 2048x1152 seme \d+ a pezzi$/);
 // Tokenizer e LoRA arrivano a sd-cli. Il prompt mostrato è quello esatto: la LoRA per le modifiche c'è solo quando si modifica.
 const LD=path.join(T,'lora'),tok=path.join(LD,'tokenizer.json'),style=path.join(LD,'stile.gguf'),fix=path.join(LD,'cambia.safetensors');fs.mkdirSync(LD);for(const x of [tok,style,fix])fs.writeFileSync(x,'');
 const withLora=(lora,x={})=>({...e,modelli:e.modelli.map(m=>m.file===drawingFile?{...m,passi:2,tokenizer:tok,lora,...x}:m)}),loras=[{file:style,forza:.8,parola:'mio_stile'},{file:fix,quando:'modifica'}];
 for(const [l,x,error] of [[[{file:path.join(LD,'manca.gguf')}],{},/file esistente/],[[{file:style,forza:3}],{},/da 0 a 2/],[[loras[0],{file:drawingFile}],{},/stessa cartella/],[[],{tokenizer:style},/Tokenizer/]])await assert.rejects(saveConfig(withLora(l,x)),error);
 await saveConfig(withLora(loras));const sentTexts=['mio_stile, volpe<lora:stile:0.8>','mio_stile, lupo<lora:stile:0.8><lora:cambia:1>'];
 for(const [i,x] of ['volpe','lupo'].entries()){await q('/api/immagine',{descrizione:x,larghezza:256,altezza:256,modifica:!!i});d1=await outcome();assert.equal(d1.errore,null);assert.deepEqual(d1.prompt,[{modello:'Disegno',testo:sentTexts[i]}]);const y=await q('/api/immagine');assert.ok(y.startsWith(sentTexts[i]+' 256x256')&&y.endsWith(' con tokenizer con lora'),y);}
 // I punteggi sono facoltativi: assenti o rovinati non danno errori. Chi ha zero nelle modifiche non le riceve.
 const second=path.join(T,'ritocca.gguf'),marks=f=>f.replace(/\.gguf$/,'.punteggi.json'),scores=async()=>(await q('/api/config')).punteggi;fs.writeFileSync(second,'');
 await saveConfig({...e,modelli:[...e.modelli.map(x=>x.file===drawingFile?{...x,passi:2}:x),{...newModel(second,'Ritocca','immagini'),passi:2}]});assert.deepEqual(await scores(),{});
 fs.writeFileSync(marks(second),'{rotto');assert.deepEqual(await scores(),{});fs.writeFileSync(marks(drawingFile),JSON.stringify({velocita:5,modifica:0,prove:[]}));assert.deepEqual(await scores(),{[drawingFile]:{velocita:5,modifica:0,qualita:null}});
 const create=x=>q('/api/immagine',{descrizione:'gatto',larghezza:256,altezza:256,...x});await assert.rejects(create({modifica:true}),/Disegno non sa modificare/);await assert.rejects(create({secondo:{modello:drawingFile}}),/non sa modificare/);
 // Doppio passaggio: il secondo modello parte dall'immagine del primo. Se non riesce, resta la prima.
 await assert.rejects(create({secondo:{modello:'boh'}}),/sconosciuto/);await assert.rejects(create({larghezza:1536,altezza:1536,secondo:{modello:second}}),/fino a 1024x1024/);
 await create({secondo:{modello:second,descrizione:'più blu'}});for(let k=0;k<100&&!(await q('/api/diretto')).pronte;k++)await new Promise(z=>setTimeout(z,50));d1=await q('/api/diretto');assert.deepEqual([d1.in_corso,d1.pronte],[true,1]);assert.match(await q('/api/immagine'),/^gatto 256x256 seme \d+$/);
 d1=await outcome();assert.deepEqual([d1.errore,d1.pronte,d1.prompt],[null,2,[{modello:'Disegno',testo:'gatto'},{modello:'Ritocca',testo:'più blu'}]]);assert.match(await q('/api/immagine'),/^più blu 256x256 seme \d+ \[prima: gatto 256x256 seme \d+\]$/);
 await create({secondo:{modello:second}});d1=await outcome();assert.equal(d1.prompt[1].testo,'gatto');await create({secondo:{modello:second,descrizione:'rotta'}});d1=await outcome();assert.match(d1.errore,/non riuscita/);assert.equal(d1.pronte,1);assert.match(await q('/api/immagine'),/^gatto 256x256 seme \d+$/);
 fs.rmSync(marks(drawingFile));
 assert.ok(!fs.readdirSync(G).some(x=>/^immagine/.test(x)));
 // Il ruolo fissato dall'utente vince sulla richiesta di Claude. Un file sparito non impedisce di cambiare il resto.
 await saveConfig({...e,ruolo_locale:small});assert.match((await c.t('rispondi',{compito:'x',modello:'terzo'})).x,/sono piccolo/);fs.rmSync(third);await saveConfig({...e,modelli:e.modelli.map(x=>x.file===large?{...x,nome:'Grande'}:x)});
 await saveConfig({...e,modelli:e.modelli.filter(x=>x.tipo==='testo'&&x.file!==third),modello_immagini:''});assert.equal((await q('/api/stato')).azioni.immagine,false);assert.ok(fs.existsSync(drawingFile));
 await closeDashboard();});
currentGroup='confronto';
await test('confronto: due modelli, stesso seme, immagini e misure',async()=>{
 const k=await withEngine();k.M();const {u,q,esito:outcome,chiudi:closeDashboard}=await withDashboard();const {salvaC:saveConfig,disegno:first,nuovo:newModel,e}=await withCatalog(k,q);let d1;
 const second=path.join(T,'disegno-secondo.gguf');fs.writeFileSync(second,'');const models=[...e.modelli.map(x=>x.file===first?{...x,passi:2}:x),{...newModel(second,'Secondo','immagini'),passi:4,sequenza:'0.9,0'}];await saveConfig({...e,modelli:models});
 const base={descrizione:'PRIVATO volpe',larghezza:256,altezza:256,modelli:[first,second]},start=x=>q('/api/confronto',{...base,...x}),current=async()=>(await q('/api/confronto')).confronto;
 assert.equal(await current(),null);
 for(const [x,error] of [[{descrizione:' '},/Scrivi/],[{modelli:[first,first]},/diversi/],[{modelli:[first,'boh']},/sconosciuto/],[{modelli:[first,k.grande]},/sconosciuto/],[{modelli:[first]},/non validi/],[{larghezza:100},/multipli di 16/]])await assert.rejects(start(x),error);
 assert.equal(await current(),null);await start();await assert.rejects(start(),/Aspetta/);await new Promise(z=>setTimeout(z,300));d1=await q('/api/diretto');assert.deepEqual([d1.confronto,d1.immagine,d1.storia,d1.testo],[true,false,false,'']);assert.match(d1.nota,/modello 1 di 2|Preparazione/);
 d1=await outcome();assert.equal(d1.errore,null);let r=await current();assert.deepEqual(r.modelli.map(x=>[x.nome,x.pronta,x.errore,x.in_corso]),[['Disegno',true,null,false],['Secondo',true,null,false]]);
 // Stessa richiesta e stesso seme, ognuno con le proprie impostazioni.
 const pictures=[await q('/api/confronto/1'),await q('/api/confronto/2')];assert.equal(pictures[0],`PRIVATO volpe 256x256 seme ${r.seme}`);assert.equal(pictures[1],pictures[0]+'0.9,0');await assert.rejects(q('/api/confronto/3'),/non disponibile/);
 assert.deepEqual(r.modelli.map(x=>x.prompt),[{modello:'Disegno',testo:'PRIVATO volpe'},{modello:'Secondo',testo:'PRIVATO volpe'}]);
 const [a,b]=r.modelli.map(x=>x.misure);assert.deepEqual([a.passi,b.passi],[2,4]);assert.ok(b.secondi>a.secondi&&a.secondi>.7&&a.secondi<10,JSON.stringify(a));
 for(const m of [a,b]){assert.ok(m.secondi_passo>.2&&m.secondi_passo<1,JSON.stringify(m));assert.ok(m.secondi_preparazione>=0&&m.secondi_finitura>=0);assert.ok(Math.abs(m.secondi_preparazione+m.secondi_passo*m.passi+m.secondi_finitura-m.secondi)<.2,JSON.stringify(m));assert.ok(m.ram_max_gb>0&&m.ram_max_gb<1);assert.equal(m.ram_tetto_gb,4);assert.equal(m.a_pezzi,false);}
 // Con un'immagine di partenza la modificano entrambi. Vale per un solo confronto.
 const upload=(body,k=1)=>fetch(u.origin+'/api/confronto/partenza/'+k,{method:'POST',headers:{'X-Guardiano':u.hash.slice(1)},body}),png=x=>Buffer.concat([Buffer.from([137,80,78,71,13,10,26,10]),Buffer.from(x)]);
 assert.equal(r.modifica,false);await assert.rejects(q('/api/confronto/partenza/1'),/non disponibile/);await assert.rejects(start({modifica:true}),/Scegli l'immagine/);
 for(const [x,error,k] of [['testo',/PNG/],[png('x'.repeat(8e6)),/troppo grande/],[png('y'),/sconosciuta/,2],[png('y'),/sconosciuta/,3]]){const y=await upload(x,k);assert.equal(y.status,400);assert.match(await y.text(),error);}
 assert.ok((await upload(png('PRIVATO foto'+'x'.repeat(2e6)))).ok);await start({modifica:true});d1=await outcome();assert.equal(d1.errore,null);r=await current();assert.deepEqual([r.modifica,r.proprie],[true,false]);assert.match(await q('/api/confronto/partenza/1'),/PRIVATO foto/);await assert.rejects(q('/api/confronto/partenza/2'),/non disponibile/);
 for(const i of [1,2])assert.match(await q('/api/confronto/'+i),/^PRIVATO volpe 256x256 seme \d+[\d.,]* \[prima: [^]*PRIVATO foto/);
 // Oppure ognuno modifica la propria.
 for(const i of [1,2])assert.ok((await upload(png('PROPRIA-'+i),i)).ok);await start({modifica:true});d1=await outcome();assert.equal(d1.errore,null);r=await current();assert.deepEqual([r.modifica,r.proprie],[true,true]);
 for(const i of [1,2]){const x=await q('/api/confronto/'+i);assert.ok(x.includes('PROPRIA-'+i)&&!x.includes('PROPRIA-'+(3-i)),x);assert.ok((await q('/api/confronto/partenza/'+i)).includes('PROPRIA-'+i));}
 await assert.rejects(start({modifica:true}),/Scegli l'immagine/);await upload(png('y'));await assert.rejects(start({modifica:true,larghezza:1536,altezza:1536}),/fino a 1024x1024/);
 const marks=second.replace('.gguf','.punteggi.json');fs.writeFileSync(marks,'{"modifica":0}');await upload(png('y'));await assert.rejects(start({modifica:true}),/Secondo non sa modificare/);fs.rmSync(marks);
 // Un modello che non riesce non toglie l'altra immagine.
 const broken=path.join(T,'disegno-rotto.gguf');fs.writeFileSync(broken,'');await saveConfig({...e,modelli:[...models,{...newModel(broken,'Rotto','immagini'),passi:2,sequenza:'0.1,0'}]});
 await start({modelli:[broken,first],descrizione:'solo-rotto'});d1=await outcome();assert.equal(d1.errore,null);r=await current();assert.deepEqual(r.modelli.map(x=>x.pronta),[false,true]);assert.match(r.modelli[0].errore,/Generazione non riuscita/);assert.equal(r.modelli[0].misure,null);assert.equal(r.numero,4);assert.equal(r.modifica,false);await assert.rejects(q('/api/confronto/1'),/non disponibile/);
 // Se non può partire, il confronto precedente resta.
 const now=(await q('/api/config')).config;await q('/api/config',{...now,preferenza:'cloud'});await start();d1=await outcome();assert.match(d1.errore,/Solo cloud/);assert.equal((await current()).numero,4);assert.match(await q('/api/confronto/2'),/^solo-rotto/);await q('/api/config',now);
 await start({descrizione:'rotta'});d1=await outcome();assert.match(d1.errore,/Nessuno dei due/);
 // Ferma interrompe anche il secondo.
 await start({modelli:[second,first]});await new Promise(z=>setTimeout(z,900));await q('/api/ferma',{});d1=await outcome();assert.match(d1.errore,/annullat|fermato/i);r=await current();assert.deepEqual(r.modelli.map(x=>[x.pronta,x.in_corso]),[[false,false],[false,false]]);
 for(const x of fs.readdirSync(G).filter(x=>fs.statSync(path.join(G,x)).isFile()))assert.ok(!/^immagine/.test(x)&&!fs.readFileSync(path.join(G,x),'utf8').includes('PRIVATO'),x);
 await closeDashboard();});
currentGroup='storia';
await test('storia: scene, ripresa, rifacimento e modello già caldo',async()=>{
 const k=await withEngine(),{M,grande:large,pid,vivo:isAlive}=k;M();let {q,esito:outcome,chiudi:closeDashboard}=await withDashboard(),d1;const {salvaC:saveConfig,disegno:drawingFile,e}=await withCatalog(k,q);
 await saveConfig({...e,modelli:e.modelli.map(x=>x.file===drawingFile?{...x,passi:2,visione:large}:x)});
 // Le istruzioni si cambiano dalla plancia, le regole fisse restano e un'altra versione riporta le predefinite.
 const guide=()=>q('/api/istruzioni'),saveGroup=(label,text)=>q('/api/istruzioni',{nome:label,testo:text}),IS=path.join(G,'istruzioni.json');let g=await guide();
 assert.deepEqual(Object.keys(g).sort(),['storia','traduzione']);assert.ok(Object.values(g).every(x=>x.testo===x.predefinite));assert.match(g.storia.regole,/always adults/);assert.doesNotMatch(g.storia.testo,/always adults/);
 for(const [x,error] of [[['boh','x'],/sconosciute/],[['storia','x'.repeat(8001)],/troppo lunghe/]])await assert.rejects(saveGroup(...x),error);
 const title=async()=>{await q('/api/storia',{testo:'x',immagini:3});for(let k=0;k<100&&!(await q('/api/storia')).storia;k++)await new Promise(z=>setTimeout(z,100));const s=(await q('/api/storia')).storia?.titolo;await q('/api/ferma',{});await outcome();return s;},translate=async()=>{await q('/api/traduci',{testo:'x'});return (await outcome()).testo;};
 await saveGroup('storia','ISTRUZIONI MIE');g=await saveGroup('traduzione',' ISTRUZIONI MIE ');assert.equal(g.traduzione.testo,'ISTRUZIONI MIE');assert.equal(await title(),'Mie con regole');assert.match(await translate(),/istruzioni mie$/);
 g=await saveGroup('traduzione','');assert.equal(g.traduzione.testo,g.traduzione.predefinite);assert.equal(g.storia.testo,'ISTRUZIONI MIE');assert.doesNotMatch(await translate(),/istruzioni mie/);
 fs.writeFileSync(IS,JSON.stringify({...JSON.parse(fs.readFileSync(IS,'utf8')),versione:'0.0.1'}));g=await guide();assert.equal(g.storia.testo,g.storia.predefinite);
 await closeDashboard();({q,esito:outcome,chiudi:closeDashboard}=await withDashboard());
 // Una storia: una sceneggiatura, poi una scena alla volta che guarda la precedente. Fermata, riprende da dove era.
 const story=()=>q('/api/storia'),readyOnes=async()=>(await story()).storia.scene.filter(x=>x.pronta).length;
 assert.equal((await story()).storia,null);for(const via of ['/api/prosegui','/api/scena'])await assert.rejects(q(via,{numero:1}),/Nessuna storia/);
 for(const [x,error] of [[{testo:' ',immagini:4},/Scrivi/],[{testo:'x',immagini:2},/da 3 a 20/],[{testo:'x'.repeat(6001),immagini:4},/troppo lungo/]])await assert.rejects(q('/api/storia',x),error);
 await q('/api/storia',{testo:'PRIVATO Ada va al mare',immagini:4});d1=await outcome();assert.equal(d1.errore,null);
 // Dopo il testo si ferma: l'utente lo corregge, poi chiede le immagini.
 await new Promise(z=>setTimeout(z,700));let written=(await story()).storia;assert.equal(await readyOnes(),0);assert.ok(!(await q('/api/diretto')).in_corso);assert.deepEqual([written.arte,written.personaggi],['acquerello',[{nome:'Ada',aspetto:'cappotto rosso'}]]);
 const revision=(x={})=>({numero:written.numero,titolo:'Nuovo',arte:'inchiostro',personaggi:['cappotto verde'],scene:written.scene.map((y,i)=>({frase:y.testo,immagine:i===3?'scena 4 corretta':y.immagine,secondi:i===3?7:y.secondi})),...x}),revise=x=>q('/api/sceneggiatura',x);
 for(const [x,error] of [[{numero:99},/cambiata/],[{scene:[]},/cambiata/],[{titolo:'x'.repeat(201)},/troppo lungo/],[{scene:written.scene.map(()=>({frase:'',immagine:' ',secondi:4}))},/Scena 1/]])await assert.rejects(revise(revision(x)),error);
 await revise(revision());await q('/api/prosegui',{});await assert.rejects(revise(revision()),/Aspetta/);for(let k=0;k<200&&!((await story()).storia&&await readyOnes()>=2);k++)await new Promise(z=>setTimeout(z,100));
 d1=await q('/api/diretto');assert.equal(d1.storia,true);assert.equal(d1.testo,'');assert.match(d1.nota,/immagine [234] di 4/);await q("/api/ferma",{});d1=await outcome();assert.match(d1.errore,/annullat|fermato/i);const doneCount=await readyOnes();assert.ok(doneCount>=2&&doneCount<4);await assert.rejects(q('/api/scena',{numero:4}),/non è ancora stata creata/);
 await q('/api/prosegui',{});d1=await outcome();assert.equal(d1.errore,null);let st=(await story()).storia;const {prompt:lastPrompt,...lastScene}=st.scene[3];assert.equal(lastPrompt.modello,'Disegno');assert.ok((await q('/api/storia/4')).startsWith(lastPrompt.testo+' 1024x688')&&lastPrompt.testo.startsWith('scena 4 corretta\n'));assert.deepEqual([st.titolo,st.solo_testo,st.scene.length,lastScene],['Nuovo',false,4,{testo:'PRIVATO 4',secondi:7,pronta:true,cancellata:false,versione:0,immagine:'scena 4 corretta'}]);assert.match(await q('/api/storia/4'),/^scena 4 corretta\n/);
 assert.match(await q('/api/storia/1'),/^scena 1\n[^\[]*Ada: cappotto verde[^\[]*Art style: inchiostro[^\[]*1024x688 seme \d+$/);assert.match(await q('/api/storia/2'),/^scena 2\n[^\[]*reference image[^]*\[prima: scena 1\n/);
 await assert.rejects(q('/api/storia/5'),/non disponibile/);await assert.rejects(q('/api/prosegui',{}),/già completa/);assert.ok((await story()).secondi_immagine>0);
 // Rifare una scena: da capo con un altro seme, o correggendo quella che c'è. Le altre non cambiano.
 for(const [x,error] of [[{numero:9},/Numero non valido/],[{numero:0},/Numero non valido/],[{numero:1,correzione:'x'.repeat(2001)},/troppo lung/]])await assert.rejects(q('/api/scena',x),error);
 const scene=async x=>{await q('/api/scena',x);const d=await outcome();assert.equal(d.errore,null);assert.equal(d.storia,true);return q('/api/storia/'+x.numero);},versions=async()=>(await story()).storia.scene.map(x=>x.versione);
 const oneImage=await q('/api/storia/1'),confirmBox=await q('/api/storia/2'),redone=await scene({numero:2});assert.match(redone,/^scena 2\n[^]*\[prima: scena 1\n/);assert.notEqual(redone,confirmBox);assert.equal(await q('/api/storia/1'),oneImage);assert.deepEqual(await versions(),[0,1,0,0]);
 // La prima non ha scene prima di sé: guarda quella dopo. La correzione parte dall'immagine stessa.
 assert.match(await scene({numero:1}),/^scena 1\n[^]*\[prima: scena 2\n/);assert.match(await scene({numero:3,correzione:'PRIVATO cappello verde'}),/^PRIVATO cappello verde\n[^\[]*1024x688 seme \d+[^\[]*\[prima: scena 3\n/);
 // Fermata a metà, resta quella di prima.
 await q('/api/scena',{numero:2,correzione:''});await new Promise(z=>setTimeout(z,300));await q('/api/ferma',{});d1=await outcome();assert.match(d1.errore,/annullat|fermato/i);assert.equal(await q('/api/storia/2'),redone);assert.deepEqual(await versions(),[1,1,1,0]);
 // Un modello che non accetta riferimenti racconta lo stesso, con le sole descrizioni.
 await q('/api/storia',{testo:'NORIF',immagini:3});await outcome();await q('/api/prosegui',{});d1=await outcome();assert.equal(d1.errore,null);st=(await story()).storia;assert.ok(st.solo_testo&&st.scene.every(x=>x.pronta));assert.ok(!(await q('/api/storia/3')).includes('[prima'));
 // I modelli si scelgono per ogni storia. Chi riprende o rifà una scena può cambiare quello dei disegni, altrimenti resta.
 const second=path.join(T,'disegno-due.gguf');fs.writeFileSync(second,'');let cat=(await q('/api/config')).config;await q('/api/config',{...cat,modelli:[...cat.modelli,{file:second,nome:'Due',tipo:'immagini',passi:2,sequenza:'0.9,0'}]});
 for(const [x,error] of [[{modello_testo:'boh'},/sconosciuto/],[{modello_testo:second},/sconosciuto/],[{modello_immagini:large},/sconosciuto/]])await assert.rejects(q('/api/storia',{testo:'x',immagini:3,...x}),error);
 const drawn=async n=>/seme \d+0\.9,0/.test((await q('/api/storia/'+n)).split(' [prima')[0]),lightName=cat.modelli.find(x=>x.file===cat.modello_leggero).nome;
 await q('/api/storia',{testo:'x',immagini:3,modello_testo:cat.modello_leggero,modello_immagini:second});d1=await outcome();assert.equal(d1.errore,null);assert.equal(d1.modello,lightName);await q('/api/prosegui',{});d1=await outcome();assert.equal(d1.errore,null);assert.equal((await story()).storia.modello_immagini,second);for(const n of [1,2,3])assert.ok(await drawn(n));
 await scene({numero:2});assert.ok(await drawn(2));await scene({numero:2,modello_immagini:drawingFile});assert.ok(!await drawn(2)&&await drawn(1));await assert.rejects(q('/api/scena',{numero:2,modello_immagini:'boh'}),/sconosciuto/);
 // Chi non sa modificare disegna con le sole descrizioni, senza provare il riferimento, e non riceve correzioni.
 const marks=second.replace('.gguf','.punteggi.json');fs.writeFileSync(marks,'{"modifica":0}');await assert.rejects(q('/api/scena',{numero:2,correzione:'x',modello_immagini:second}),/Due non sa modificare/);
 assert.ok(!(await scene({numero:2,modello_immagini:second})).includes('[prima'));st=(await story()).storia;assert.ok(st.solo_testo);assert.match(st.scene[1].prompt.testo,/Art style/);fs.rmSync(marks);
 for(const x of fs.readdirSync(G).filter(x=>fs.statSync(path.join(G,x)).isFile()))assert.ok(!/^immagine/.test(x)&&!fs.readFileSync(path.join(G,x),'utf8').includes('PRIVATO'),x);
 // Mentre si scrive si carica il modello leggero, ma un'immagine lo interrompe. Poi traduce il modello già acceso.
 assert.ok(!pid());await q('/api/scalda',{});await q('/api/immagine',{descrizione:'x',larghezza:256,altezza:256});d1=await outcome();assert.equal(d1.errore,null);assert.ok(!pid());
 await q('/api/scalda',{});for(let k=0;k<100&&!pid();k++)await new Promise(z=>setTimeout(z,100));const warm=pid();assert.ok(isAlive(warm));
 await q('/api/traduci',{testo:'una volpe'});d1=await outcome();assert.equal(d1.errore,null);assert.equal(d1.testo,'sono piccolo');assert.equal(pid(),warm);
 await closeDashboard();});
currentGroup='pc';
await test('si ferma se un altro programma sta creando un\'immagine',async()=>{
 const {SD,M}=await withEngine(),text=path.join(T,'altro.txt');fs.writeFileSync(text,'x');M();
 const other=spawn(SD,['--prompt-file',text,'--steps','100','-o',path.join(T,'altro.png')]),{GUARDIANO_IGNORA_GENERATORI,...env}=ENV,d=client(env);await new Promise(z=>setTimeout(z,500));
 assert.match((await d.t('rispondi',{compito:'x'})).x,/Un altro programma sta creando/);const closed=new Promise(z=>other.on('exit',z));other.kill();await closed;d.p.stdin.end();cfg();});
if(process.platform==='win32')await githubOnly('firewall: blocca internet, non questo PC, e si accorge se il programma cambia','Modifica le regole del firewall di Windows.',async()=>{
 // Un finto llama-server.exe: Node con quel nome, che a richiesta prova a uscire su internet.
 const code="require('http').createServer((q,r)=>{const s=require('net').connect(443,'github.com');const f=x=>{s.destroy();r.end(x)};s.setTimeout(5000,()=>f('chiuso'));s.on('connect',()=>f('aperto'));s.on('error',()=>f('chiuso'))}).listen(+process.argv[1],'127.0.0.1',()=>console.log('su'))";
 const port=18091,D1=path.join(T,"l'IA uno"),D2=path.join(T,'due');for(const d of [D1,D2]){fs.mkdirSync(d);fs.copyFileSync(process.execPath,path.join(d,'llama-server.exe'));}
 const up=async d=>{const x=spawn(path.join(d,'llama-server.exe'),['-e',code,String(port)]);await new Promise(z=>x.stdout.once('data',z));return x;};
 const down=x=>new Promise(z=>{x.on('exit',z);x.kill();}),// Un collegamento nuovo ogni volta: mentre PowerShell lavora, quello di prima scade.
  exits=()=>new Promise((z,no)=>http.get({host:'127.0.0.1',port:port,agent:false},r=>{let o='';r.on('data',d=>o+=d);r.on('end',()=>z(o));}).on('error',no));
 const fw=(...a)=>{const r=spawnSync(BIN,['firewall',...a],{env:ENV,encoding:'utf8'});console.log('  ',a[0]||'verifica',':',(r.stdout+r.stderr).trim());return r.stdout;};
 cfg({indirizzo:'http://127.0.0.1:'+port});assert.match(fw(),/sconosciuto/);let x=await up(D1);
 try{assert.match(fw(),/assente/);assert.equal(await exits(),'aperto');
 const added=fw('aggiungi');if(!/attiva/.test(added)){const s=spawnSync(BIN,['firewall','mostra'],{env:ENV,encoding:'utf8'}).stdout;const r=spawnSync('powershell',['-NoProfile','-NonInteractive','-Command',s],{encoding:'utf8'});console.log(s,r.status,r.stderr);}
 assert.match(added,/attiva/);assert.equal(await exits(),'chiuso');
 await down(x);assert.match(fw(),/attiva/);x=await up(D2);assert.match(fw(),/da aggiornare/);assert.equal(await exits(),'aperto');
 assert.match(fw('aggiungi'),/attiva/);assert.equal(await exits(),'chiuso');}
 finally{assert.match(fw('togli'),/assente/);assert.equal(await exits(),'aperto');await down(x);}
 cfg();});
if(process.platform==='win32')await githubOnly('icona: parte con Claude, apre la plancia con un clic, si spegne da sola','Clicca l\'icona e chiude la plancia: potrebbero essere quelle del Guardiano installato.',async()=>{cfg();
 const processes=()=>execFileSync('powershell',['-NoProfile','-Command',"Get-CimInstance Win32_Process -Filter \"Name='guardiano.exe'\" | ForEach-Object { \"$($_.ProcessId) $([int]($_.WorkingSetSize/1MB)) MB $($_.CommandLine)\" }"],{encoding:'utf8'}).split('\n').map(x=>x.trim()).filter(Boolean);
 const {GUARDIANO_SENZA_ICONA,...env}=ENV;const m=spawn(BIN,['mcp'],{env});await new Promise(z=>setTimeout(z,4000));
 let p=processes();console.log('  ',p.filter(x=>/ icona/.test(x)));assert.equal(p.filter(x=>/ icona --con-claude/.test(x)).length,1);assert.equal(p.filter(x=>/ plancia/.test(x)).length,0);
 const click=spawnSync('powershell',['-NoProfile','-ExecutionPolicy','Bypass','-File',new URL('icona.ps1',import.meta.url).pathname.slice(1)],{encoding:'utf8'});assert.match(click.stdout,/cliccata/,click.stderr);
 await new Promise(z=>setTimeout(z,2000));p=processes().filter(x=>/ plancia/.test(x));assert.equal(p.length,1);process.kill(Number(p[0].split(' ')[0]));
 // Un'icona della stessa versione resta; una più vecchia, che non lascia il segno, cede il posto.
 const mark=path.join(G,'icona.versione'),iconPid=()=>Number(processes().find(x=>/ icona/.test(x)).split(' ')[0]),previous=iconPid(),another=()=>spawn(BIN,['icona','--con-claude'],{env:ENV,stdio:'ignore'});
 assert.match(fs.readFileSync(mark,'utf8'),/^\d+\.\d+\.\d+$/);another();await new Promise(z=>setTimeout(z,2000));assert.equal(iconPid(),previous);
 fs.rmSync(mark);another();await new Promise(z=>setTimeout(z,4000));assert.equal(processes().filter(x=>/ icona/.test(x)).length,1);assert.notEqual(iconPid(),previous);assert.ok(fs.existsSync(mark));
 const closedPage=new Promise(z=>m.on('close',z));m.stdin.end();await closedPage;await new Promise(z=>setTimeout(z,9000));const icons=()=>processes().filter(x=>/ icona/.test(x)).length;
 // Resta finché è aperta un'altra sessione (c), poi si spegne.
 assert.equal(icons(),1);c.p.stdin.end();await new Promise(z=>setTimeout(z,9000));assert.equal(icons(),0);
 // Avviata a mano, dice se Windows l'ha accettata.
 const i=spawn(BIN,['icona'],{env:ENV});const row=await new Promise(z=>i.stdout.once('data',d=>z(''+d)));console.log('  ',row.trim());i.kill();assert.match(row,/Icona/);});
console.log(n,'prove superate'+(skipped?`, ${skipped} da fare su GitHub`:'')); // Chiusa con garbo, la sessione spegne anche il suo modello finto.
if(c.p.exitCode===null)await new Promise(z=>{c.p.on('exit',z);c.p.stdin.end();}); srv.closeAllConnections(); srv.close(); 
// Un programma avviato dal Guardiano, per esempio il controllo del firewall, può tenere la cartella ancora per un po'.
for(let i=0;;i++)try{fs.rmSync(T,{recursive:true,force:true});break;}catch(e){if(i===150)throw e;await new Promise(z=>setTimeout(z,200));}
