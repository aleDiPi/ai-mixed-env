import http from 'node:http'; import { execFileSync, spawn, spawnSync } from 'node:child_process'; import fs from 'node:fs'; import os from 'node:os'; import path from 'node:path'; import assert from 'node:assert/strict';
// Le prove sono divise in gruppi indipendenti, ognuno con la sua cartella, le sue porte e i suoi processi. Senza indicarne uno partono
// insieme; "pc" resta per ultimo e da solo, perché guarda i processi di tutto il computer. Uno solo: node prova.mjs <programma> storia
const GRUPPI=['base','plancia','coda','motore','immagini','modelli','storia','pc'],gruppo=process.argv[3];
if(!gruppo){
 const inizio=Date.now(),esegui=nome=>new Promise(z=>{const da=Date.now(),p=spawn(process.execPath,[process.argv[1],process.argv[2],nome]);let testo='';for(const s of [p.stdout,p.stderr])s.on('data',d=>testo+=d);
  p.on('close',codice=>{const [,fatte,saltate]=/(\d+) prove superate(?:, (\d+) da fare)?/.exec(testo)||[];const bene=codice===0&&fatte!==undefined;console.log(`--- ${nome}: ${bene?'superato':'FALLITO'} in ${Math.round((Date.now()-da)/1000)} s\n${testo.trim()}`);z({nome,bene,fatte:+(fatte||0),saltate:+(saltate||0)});});});
 const esiti=[...await Promise.all(GRUPPI.filter(x=>x!=='pc').map(esegui)),await esegui('pc')],somma=k=>esiti.reduce((a,x)=>a+x[k],0),male=esiti.filter(x=>!x.bene).map(x=>x.nome);
 console.log(`${male.length?`FALLITI: ${male.join(', ')}. `:''}In tutto ${somma('fatte')} prove superate${somma('saltate')?`, ${somma('saltate')} da fare su GitHub`:''}, ${Math.round((Date.now()-inizio)/1000)} s`);process.exit(male.length?1:0);
}
if(!GRUPPI.includes(gruppo)){console.error('Gruppo sconosciuto. Ci sono: '+GRUPPI.join(', '));process.exit(1);}
const BIN=path.resolve(process.argv[2]); const T=fs.mkdtempSync(path.join(os.tmpdir(),'ml ')); const ok=path.join(T,'bozze con spazi'), fuori=path.join(T,'fuori'); fs.mkdirSync(ok); fs.mkdirSync(fuori); fs.symlinkSync(fuori,path.join(ok,'link'),'junction'); fs.writeFileSync(path.join(fuori,'segreto.txt'),'x'); fs.writeFileSync(path.join(ok,'in.txt'),'CONTENUTO-INPUT'); fs.writeFileSync(path.join(ok,'grande.txt'),'a b '.repeat(10000));
let modo='codice', ultimo, chiusi=0, inviati=0;
const srv=http.createServer((q,r)=>{ if(q.url==='/v1/models')return r.end('{"data":[{"id":"finto"}]}'); if(q.url==='/props')return r.end('{"default_generation_settings":{"n_ctx":4096}}');
 let b='';q.on('data',d=>b+=d);q.on('end',async()=>{ultimo=JSON.parse(b);inviati=0;let fin=false;r.on('close',()=>{fin=true;chiusi++;});
  const s=(c,k='content',f=null)=>r.write('data: '+JSON.stringify({choices:[{delta:{[k]:c},finish_reason:f}]})+'\n\n');
  if(modo==='500'){r.statusCode=500;return r.end('rotto');}
  if(modo==='uso'){s('ok','content','stop');r.write('data: '+JSON.stringify({choices:[],usage:{prompt_tokens:120,completion_tokens:30,prompt_tokens_details:{cached_tokens:100}}})+'\n\ndata: [DONE]\n\n');return r.end();}
  if(modo==='codice'){for(const c of ['Ecco:\n```py\n','def f():\n','    return "però"\n','```\nFine'])s(c);s('','content','stop');r.write('data: [DONE]\n\n');return r.end();}
  if(modo==='due'){s('```a\n1\n```\n```b\n2\n```');s('','content','stop');return r.end();}
  if(modo==='tagliato'){s('def g(');s('','content','length');return r.end();}
  if(modo==='interrotto'){s('meta');return r.end();}
  if(modo==='muto')return s('inizio');
  if(modo==='lento'){await new Promise(z=>setTimeout(z,1700));s('ok');s('','content','stop');return r.end();}
  const par='In questo paragrafo '+Array.from({length:120},(_,i)=>'parola'+(i*7919%997)).join(' ')+'. ';
  while(!fin&&inviati<20000){inviati++; if(modo==='loop')s('Aspetta, ricontrollo. '); if(modo==='pensa')s('Hmm, vediamo. ','reasoning_content'); if(modo==='lungo')s(par.split(' ')[inviati%122]+' '); if(inviati%50===0)await new Promise(z=>setImmediate(z));} if(!fin)r.end();
 });}); await new Promise(z=>srv.listen(0,'127.0.0.1',z));
const G=path.join(T,'guardiano'), P=path.join(T,'progetto'); fs.mkdirSync(G); fs.mkdirSync(P); const ENV={...process.env,GUARDIANO_CARTELLA:G,GUARDIANO_SENZA_BROWSER:'1',GUARDIANO_SENZA_ICONA:'1',GUARDIANO_IGNORA_GENERATORI:'1',GUARDIANO_CLAUDE:'',CLAUDE_PROJECT_DIR:P,CLAUDE_CONFIG_DIR:path.join(T,'claude')}; const cfgF=path.join(G,'config.json'); const cfg=(x={})=>fs.writeFileSync(cfgF,JSON.stringify({indirizzo:`http://127.0.0.1:${srv.address().port}`,cartelle_scrittura:[ok],cartelle_lettura:[ok],secondi_senza_risposta:2,cpu_carico_max:0,ram_libera_min_gb:0,gpu_carico_max:0,vram_altri_max_mb:0,schermo_intero:false,...x}));
function cliente(env=ENV){const p=spawn(BIN,['mcp'],{env});let n=0,buf='';const at=new Map();p.stdout.on('data',d=>{buf+=d;const l=buf.split('\n');buf=l.pop();for(const x of l){const j=JSON.parse(x);at.get(j.id)?.(j);}});p.stderr.on('data',d=>console.log('ERR',''+d));
 const q=(method,params)=>new Promise(z=>{const id=++n;at.set(id,z);p.stdin.write(JSON.stringify({jsonrpc:'2.0',id,method,params})+'\n');});
 return {p,q,t:async(name,a={})=>{const r=(await q('tools/call',{name,arguments:a})).result;return {e:r.isError,x:r.content[0].text};}};}
let c=cliente(); let n=0,corrente='base'; const test=async(nome,f)=>{if(corrente!==gruppo)return;await f();n++;console.log('ok',nome);};
// Le prove che dipendono dalla macchina o che la cambiano girano solo su GitHub: altrove risultano saltate, mai superate né fallite.
let saltate=0; const soloGithub=async(nome,motivo,f)=>{if(corrente!==gruppo)return;if(process.env.GITHUB_ACTIONS)return test(nome,f);saltate++;console.log('saltata, solo su GitHub:',nome+'.',motivo);};
await test('senza configurazione',async()=>{await c.q('initialize',{protocolVersion:'2025-06-18'});assert.equal((await c.q('tools/list')).result.tools.length,7);const x=(await c.t('stato')).x;/* Alla porta predefinita può rispondere il modello dell'utente. */if(!await fetch('http://127.0.0.1:8091/v1/models').catch(()=>null))assert.match(x,/NON DISPONIBILE/);assert.doesNotMatch(x,/AGGIORNAMENTO/);assert.match(x,/bozze/);assert.match(x,/unione automatica/);assert.ok(!fs.existsSync(path.join(P,'bozze')));});
cfg(); const f=x=>path.join(ok,x);
await test('stato e avviso contesto',async()=>{assert.equal((await c.q('tools/list')).result.tools.length,7);const r=await c.t('stato');assert.match(r.x,/finto/);assert.match(r.x,/ATTENZIONE/);});
await test('salva solo il codice',async()=>{const r=await c.t('genera_su_file',{compito:'x',file:f('sub/a.py'),file_contesto:[f('in.txt')]});assert.ok(!r.e,r.x);assert.equal(fs.readFileSync(f('sub/a.py'),'utf8'),'def f():\n    return "però"\n');assert.match(ultimo.messages[0].content,/CONTENUTO-INPUT/);assert.equal(ultimo.max_tokens,2000);assert.equal(ultimo.chat_template_kwargs.enable_thinking,false);assert.ok(!r.x.includes('def f'));});
await test('non sovrascrive',async()=>{assert.match((await c.t('genera_su_file',{compito:'x',file:f('sub/a.py')})).x,/esiste/);assert.ok(!(await c.t('genera_su_file',{compito:'x',file:f('sub/a.py'),sovrascrivi:true})).e);});
await test('il solo nome finisce nella cartella consentita',async()=>{const r=await c.t('genera_su_file',{compito:'x',file:'solo-nome.py'});assert.ok(!r.e,r.x);assert.ok(fs.existsSync(f('solo-nome.py')));fs.rmSync(f('solo-nome.py'));});
for(const [k,p] of Object.entries({'fuori':path.join(fuori,'a'),'..':ok+'/../fuori/a','link':f('link/a'),'prefisso simile':ok+'2/a','nascosto':f('.git/hooks/x'),'relativo con ..':'../fuori/a','flusso NTFS':f('a.txt:b'),'nome riservato':f('NUL.txt'),'punto finale':f('a.')})) await test('rifiuta scrittura: '+k,async()=>{const r=await c.t('genera_su_file',{compito:'x',file:p});assert.ok(r.e,r.x);assert.deepEqual(fs.readdirSync(fuori),['segreto.txt']);});
await test('rifiuta lettura fuori',async()=>{for(const p of [path.join(fuori,'segreto.txt'),f('link/segreto.txt')])assert.match((await c.t('rispondi',{compito:'x',file_contesto:[p]})).x,/Fuori/);});
await test('troppo lungo',async()=>assert.match((await c.t('rispondi',{compito:'x',file_contesto:[f('grande.txt')]})).x,/Troppo lungo/));
for(const m of ['loop','pensa','lungo']) await test('ferma loop: '+m,async()=>{modo=m;const k=chiusi;const r=await c.t('genera_su_file',{compito:'x',file:f(m+'.py')});assert.match(r.x,/FERMATO \(loop\)/);assert.ok(!fs.existsSync(f(m+'.py')));await new Promise(z=>setTimeout(z,100));assert.ok(chiusi>k&&inviati<20000);console.log('   fermato dopo',inviati,'pezzi inviati');});
for(const m of ['tagliato','interrotto']) await test(m,async()=>{modo=m;const r=await c.t('genera_su_file',{compito:'x',file:f(m)});assert.match(r.x,new RegExp(m));assert.ok(!fs.existsSync(f(m)));});
await test('silenzio',async()=>{modo='muto';assert.match((await c.t('rispondi',{compito:'x'})).x,/silenzio/);});
await test('due blocchi',async()=>{modo='due';assert.match((await c.t('genera_su_file',{compito:'x',file:f('due')})).x,/NON SALVATO/);});
await test('errore 500',async()=>{modo='500';assert.match((await c.t('rispondi',{compito:'x'})).x,/500/);});
await test('uno alla volta, anche da due sessioni',async()=>{modo='lento';const d=cliente();const a=c.t('rispondi',{compito:'x'});await new Promise(z=>setTimeout(z,1100));assert.match((await c.t('rispondi',{compito:'y'})).x,/OCCUPATO/);assert.match((await d.t('rispondi',{compito:'y'})).x,/OCCUPATO/);assert.ok(!(await a).e);assert.ok(!(await d.t('rispondi',{compito:'y'})).e);d.p.stdin.end();});
await test('sessione uccisa: lucchetto liberato',async()=>{modo='muto';cfg({secondi_senza_risposta:30});const d=cliente();d.t('rispondi',{compito:'x'});await new Promise(z=>setTimeout(z,1200));d.p.kill('SIGKILL');await new Promise(z=>setTimeout(z,200));modo='codice';assert.ok(!(await c.t('rispondi',{compito:'x'})).e);});
await test('annullamento',async()=>{modo='muto';const k=chiusi;c.p.stdin.write(JSON.stringify({jsonrpc:'2.0',id:900,method:'tools/call',params:{name:'rispondi',arguments:{compito:'x'}}})+'\n');await new Promise(z=>setTimeout(z,1200));c.p.stdin.write(JSON.stringify({jsonrpc:'2.0',method:'notifications/cancelled',params:{requestId:900}})+'\n');await new Promise(z=>setTimeout(z,600));assert.ok(chiusi>k);modo='codice';assert.ok(!(await c.t('rispondi',{compito:'x'})).e);});
await test('indirizzo esterno rifiutato',async()=>{cfg({indirizzo:'http://example.com'});assert.match((await c.t('stato')).x,/su questo PC/);});
await test('disco intero rifiutato',async()=>{cfg({cartelle_scrittura:[path.parse(ok).root]});assert.ok((await c.t('genera_su_file',{compito:'x',file:f('z')})).e);});
await test('modello spento',async()=>{cfg({indirizzo:'http://127.0.0.1:9'});assert.match((await c.t('rispondi',{compito:'x'})).x,/spento/);assert.match((await c.t('stato')).x,/NON DISPONIBILE/);});
await test('crea bozze nel progetto, fuori da git',async()=>{modo='codice';cfg({cartelle_scrittura:[],cartelle_lettura:[]});const b=path.join(P,'bozze');const r=await c.t('genera_su_file',{compito:'x',file:path.join(b,'a.py')});assert.ok(!r.e,r.x);assert.ok(fs.existsSync(path.join(b,'a.py')));assert.equal(fs.readFileSync(path.join(b,'.gitignore'),'utf8'),'*\n');assert.ok((await c.t('genera_su_file',{compito:'x',file:path.join(P,'a.py')})).e);});
await test('senza elenco legge il progetto, non i file nascosti né altrove',async()=>{modo='codice';cfg({cartelle_scrittura:[],cartelle_lettura:[]});fs.mkdirSync(path.join(P,'src'));fs.writeFileSync(path.join(P,'src','a.txt'),'DAL-PROGETTO');fs.writeFileSync(path.join(P,'.env'),'NASCOSTO');fs.symlinkSync(fuori,path.join(P,'src','link'),'junction');
 for(const p of [path.join(P,'src','a.txt'),'src/a.txt']){const r=await c.t('rispondi',{compito:'x',file_contesto:[p]});assert.ok(!r.e,r.x);assert.match(ultimo.messages[0].content,/DAL-PROGETTO/);}
 for(const p of [path.join(P,'.env'),'.env','src/link/segreto.txt','../fuori/segreto.txt',path.join(fuori,'segreto.txt')])assert.ok((await c.t('rispondi',{compito:'x',file_contesto:[p]})).e,p);
 cfg({cartelle_scrittura:[],cartelle_lettura:[ok]});assert.ok((await c.t('rispondi',{compito:'x',file_contesto:[path.join(P,'src','a.txt')]})).e);
 cfg({cartelle_scrittura:[],cartelle_lettura:[]});fs.unlinkSync(path.join(P,'src','link'));fs.rmSync(path.join(P,'src'),{recursive:true});fs.rmSync(path.join(P,'.env'));});
await test('bozze che porta altrove rifiutata',async()=>{const b=path.join(P,'bozze');fs.rmSync(b,{recursive:true});fs.symlinkSync(fuori,b,'junction');assert.match((await c.t('genera_su_file',{compito:'x',file:path.join(b,'a.py')})).x,/collegamento/);assert.deepEqual(fs.readdirSync(fuori),['segreto.txt']);fs.unlinkSync(b);});
await test('nome breve di Windows',async()=>{if(process.platform!=='win32')return;cfg();fs.mkdirSync(f('.nascosta'));assert.ok((await c.t('genera_su_file',{compito:'x',file:f('NASCOS~1/a')})).e);});
await test('hardware: non parte e si ferma a metà',async()=>{cfg({ram_libera_min_gb:4000});assert.match((await c.t('rispondi',{compito:'x'})).x,/PREFERISCI CLOUD.*RAM/);cfg({secondi_senza_risposta:60});modo='muto';const k=chiusi,r=c.t('rispondi',{compito:'x'});await new Promise(z=>setTimeout(z,1200));cfg({ram_libera_min_gb:4000});assert.match((await r).x,/FERMATO \(hardware\)/);await new Promise(z=>setTimeout(z,200));assert.ok(chiusi>k);});
await test('Solo cloud ferma il compito in corso',async()=>{cfg({secondi_senza_risposta:60});const r=c.t('rispondi',{compito:'x'});await new Promise(z=>setTimeout(z,1200));cfg({preferenza:'cloud'});assert.match((await r).x,/FERMATO \(utente\)/);assert.match((await c.t('rispondi',{compito:'x'})).x,/PREFERISCI CLOUD/);});
const barra=(p,finestra='five_hour')=>new Promise(z=>{const b=spawn(BIN,['barra'],{env:ENV});let o='';b.stdout.on('data',d=>o+=d);b.on('close',()=>z(o));b.stdin.end(JSON.stringify({rate_limits:{[finestra]:{used_percentage:p,resets_at:Math.floor(Date.now()/1000)+3600}}}));});
await test('piano quasi finito: preferisce il locale',async()=>{modo='codice';cfg();assert.match(await barra(91.4),/91%/);assert.match((await c.t('stato')).x,/PREFERISCI LOCALE.*91%/);assert.ok(!(await c.t('rispondi',{compito:'x'})).e);cfg({ram_libera_min_gb:4000});assert.match((await c.t('stato')).x,/ASPETTA/);assert.match(await barra(10),/10%/);cfg();assert.match((await c.t('stato')).x,/EQUILIBRIO/);});
await test('percentuali del piano da Claude Code, senza chiederle due volte',async()=>{
 const g=path.join(T,'piano');fs.mkdirSync(g);const CL=path.join(path.dirname(BIN),'examples','claude'+(process.platform==='win32'?'.exe':''));
 const apri=async claude=>{const p=spawn(BIN,['plancia'],{env:{...ENV,GUARDIANO_CARTELLA:g,GUARDIANO_CLAUDE:claude,CLAUDECODE:'1',ANTHROPIC_API_KEY:'x'}}),u=await new Promise(z=>p.stdout.on('data',d=>{const m=/http:\S+/.exec(d);if(m)z(new URL(m[0]));}));
  let l;for(let i=0;i<50;i++){l=(await(await fetch(u.origin+'/api/stato',{headers:{'X-Guardiano':u.hash.slice(1)}})).json()).limiti;if(l.errore||l.settimana)break;await new Promise(z=>setTimeout(z,200));}
  p.kill();return l;};
 assert.match((await apri('')).errore,/non trovato/);
 const f=path.join(g,'limiti.json'),x=JSON.parse(fs.readFileSync(f,'utf8'));fs.writeFileSync(f,JSON.stringify({...x,chiesto:0,errore:null}));
 let l=await apri(CL);assert.equal(l.errore,null);assert.equal(l.cinque_ore.percento,44);assert.equal(l.settimana.percento,91);assert.equal(l.settimana.fonte,'Claude Code');
 const prima=l.settimana.letto;await new Promise(z=>setTimeout(z,1500));l=await apri(CL);assert.equal(l.settimana.letto,prima);});
await test('aggiornamenti: solo se accesi in Claude Code, o quando li chiede l\'utente',async()=>{
 const ex=process.platform==='win32'?'.exe':'',CL=path.join(path.dirname(BIN),'examples','claude'+ex),PL=path.join(T,'plugins'),d=path.join(PL,'cache','mio','team','0.0.1','server'),B2=path.join(d,'guardiano'+ex),g=path.join(T,'agg');
 fs.mkdirSync(d,{recursive:true});fs.mkdirSync(g);fs.copyFileSync(BIN,B2);fs.chmodSync(B2,0o755);
 const prova=async(acceso,chiedi,claude=CL)=>{fs.rmSync(path.join(g,'aggiornamenti.json'),{force:true});fs.writeFileSync(path.join(PL,'known_marketplaces.json'),JSON.stringify({mio:{autoUpdate:acceso}}));
  const p=spawn(B2,['plancia'],{env:{...ENV,GUARDIANO_CARTELLA:g,GUARDIANO_CLAUDE:claude}}),u=await new Promise(z=>p.stdout.on('data',x=>{const m=/http:\S+/.exec(x);if(m)z(new URL(m[0]));})),H={'X-Guardiano':u.hash.slice(1)};
  if(chiedi)assert.equal((await fetch(u.origin+'/api/aggiorna',{method:'POST',body:'{}',headers:H})).status,200);
  let a;for(let i=0;i<(acceso||chiedi?50:8);i++){a=(await(await fetch(u.origin+'/api/stato',{headers:H})).json()).aggiornamenti;if(a.chiesto&&!a.in_corso)break;await new Promise(z=>setTimeout(z,200));}
  const uscito=new Promise(z=>p.on('exit',z));p.kill();await uscito;return a;};
 let a=await prova(false,false);assert.ok(a.possibili&&!a.automatici);assert.equal(a.chiesto,0);
 a=await prova(false,true);assert.ok(a.chiesto>0);assert.equal(a.errore,null);
 a=await prova(true,false);assert.ok(a.automatici&&a.chiesto>0);assert.equal(a.errore,null);
 a=await prova(true,false,'');assert.match(a.errore,/non trovato/);});
corrente='plancia';
await test('percentuali del piano scritte insieme da più programmi: non se ne perde nessuna',async()=>{const F=path.join(G,'limiti.json');
 for(let k=0;k<5;k++){fs.rmSync(F,{force:true});await Promise.all([1,2,3,4].flatMap(p=>[barra(p),barra(p,'seven_day')]));const l=JSON.parse(fs.readFileSync(F,'utf8'));assert.ok(l.cinque_ore&&l.settimana,'giro '+k);}
 fs.rmSync(F);});
await test('plancia: protetta e funzionante',async()=>{await barra(10);modo='loop';await c.t('rispondi',{compito:'x'});modo='codice';const p=spawn(BIN,['plancia'],{env:ENV});const url=await new Promise(z=>p.stdout.on('data',d=>{const m=/http:\S+/.exec(d);if(m)z(new URL(m[0]));}));const k=url.hash.slice(1),o=url.origin;
 const q=(via,op={})=>fetch(o+via,{...op,headers:{'X-Guardiano':k,...op.headers}});
 assert.ok((await (await fetch(o)).text()).includes('Guardiano'));assert.equal((await fetch(o+'/api/config')).status,403);assert.equal((await q('/api/config',{headers:{'X-Guardiano':'x'}})).status,403);
 const altro=await new Promise(z=>http.get({host:'127.0.0.1',port:url.port,path:'/',headers:{Host:'evil.com'}},r=>{r.resume();z(r.statusCode);}));assert.equal(altro,403);
 const {config,consigli}=await (await q('/api/config')).json();assert.deepEqual(Object.keys(consigli).sort(),Object.keys(config).sort());assert.equal(consigli.contesto.valore,4096);assert.match(consigli.ram_libera_min_gb.motivo,/un decimo/);assert.equal(consigli.temperatura.motivo,null);const salva=x=>q('/api/config',{method:'POST',body:JSON.stringify({...config,...x})});
 assert.equal((await salva({gpu_temp_max:70})).status,200);assert.equal(JSON.parse(fs.readFileSync(cfgF)).gpu_temp_max,70);
 for(const x of [{indirizzo:'http://evil.com:80'},{cartelle_scrittura:[path.parse(ok).root]},{cartelle_scrittura:['relativa']},{sottocartella:'../x'},{sottocartella:'.git'},{unione_pr:'boh'},{uso_pc:'boh'},{contesto:-1},{inventato:1}])assert.equal((await salva(x)).status,400,JSON.stringify(x));
 assert.equal((await q('/api/limiti',{method:'POST',body:'{"settimana":{"percento":50,"ore":10}}'})).status,200);const s=await (await q('/api/stato')).json();assert.equal(s.limiti.settimana.percento,50);assert.equal(s.limiti.cinque_ore.percento,10);assert.ok(s.hardware.ram_totale_gb>0);assert.match(s.versione,/^\d+\.\d+\.\d+$/);assert.equal(s.uso.attivo,'personalizzato');assert.equal(s.uso.contesto,config.contesto);assert.equal(s.versione_nuova,null);assert.equal(s.versione_pubblicata,null);assert.ok(s.registro.length>0);assert.ok(!JSON.stringify(s.registro).includes('Aspetta'));const uscita=new Promise(z=>p.on('exit',z)),t0=Date.now();assert.equal((await q('/api/chiusa',{method:'POST'})).status,200);await uscita;const t=Date.now()-t0;assert.ok(t>3000&&t<9000,'spenta dopo '+t);});
const isolata=(x)=>c.t('esegui_isolato',{immagine:'busybox',comando:['true'],...x});
corrente='coda';
await test('coda: uno alla volta, priorità, attesa e ripresa',async()=>{
 cfg({secondi_senza_risposta:60});modo='lento';const m=(tipo,file,x={})=>c.t('metti_in_coda',{tipo,compito:'SEGRETO',file:f(file),...x});const Q=path.join(G,'coda.json');
 assert.ok((await m('testo','../fuori/a')).e);assert.ok((await m('video','a')).e);
 const i=await m('immagine','q.png');assert.match(i.x,/numero 1\..*nessun modello per le immagini/);
 for(const [n,p] of [['q1.txt',0],['q2.txt',0],['q3.txt',9]])assert.ok(!(await m('testo',n,{priorita:p})).e);
 let r;for(let k=0;k<8;k++){r=(await c.t('coda',{aspetta_secondi:20})).x;if((r.match(/riuscito/g)||[]).length===3)break;}
 console.log('  ',r.replaceAll('\n',' | '));assert.match(r,/1 q\.png, in attesa: nessun modello/);assert.equal((r.match(/riuscito/g)||[]).length,3);
 const nata=n=>fs.statSync(f(n)).mtimeMs;assert.ok(nata('q3.txt')<nata('q2.txt')&&nata('q1.txt')<nata('q2.txt'));
 // Solo cloud: aspetta con il motivo, e riparte da solo.
 cfg({preferenza:'cloud'});await m('testo','q4.txt');await new Promise(z=>setTimeout(z,2500));assert.match((await c.t('coda')).x,/q4\.txt, in attesa: PREFERISCI CLOUD/);assert.ok(!fs.existsSync(f('q4.txt')));
 cfg();assert.match((await c.t('coda',{aspetta_secondi:20})).x,/q4\.txt, riuscito/);
 // Togliere un lavoro in corso lo ferma; chiudere la sessione lo lascia alla prossima.
 modo='muto';cfg({secondi_senza_risposta:60});await m('testo','q5.txt');await new Promise(z=>setTimeout(z,2500));const k=chiusi;assert.match((await c.t('coda')).x,/q5\.txt, in corso/);assert.match((await c.t('coda',{annulla:6})).x,/q5\.txt, annullato/);await new Promise(z=>setTimeout(z,900));assert.ok(chiusi>k);assert.ok((await c.t('coda',{annulla:6})).e);
 await m('testo','q6.txt');await new Promise(z=>setTimeout(z,2500));await new Promise(z=>{c.p.on('exit',z);c.p.stdin.end();});modo='codice';assert.match(JSON.stringify(JSON.parse(fs.readFileSync(Q)).lavori.at(-1)),/attesa.*SEGRETO/);
 c=cliente();for(let k=0;k<40&&!fs.existsSync(f('q6.txt'));k++)await new Promise(z=>setTimeout(z,200));assert.ok(fs.existsSync(f('q6.txt')));
 assert.match((await c.t('coda',{aspetta_secondi:5})).x,/q6\.txt, riuscito/);await c.t('coda',{annulla:1});assert.ok(!fs.readFileSync(Q,'utf8').includes('SEGRETO'));});
corrente='plancia';
await test('token usati: ogni risposta una volta, locale a parte, nessun testo salvato',async()=>{
 const S=path.join(T,'claude','projects','p','s1','subagents');fs.mkdirSync(S,{recursive:true});const F=path.join(T,'claude','projects','p','s1.jsonl');
 const x=(id,out,quando=new Date())=>JSON.stringify({type:'assistant',timestamp:quando.toISOString(),message:{id,model:'claude-opus-5-6',content:[{type:'text',text:'SEGRETO'}],usage:{input_tokens:2,output_tokens:out,cache_read_input_tokens:1000,cache_creation_input_tokens:50}}})+'\n';
 fs.writeFileSync(F,x('a',1)+x('a',40)+x('vecchia',5,new Date(Date.now()-20*864e5))+'{"type":"user","message":{"content":"usage"}}\nrotta\n'+x('b',9).slice(0,50));fs.writeFileSync(path.join(S,'agent-1.jsonl'),x('c',7)+x('a',40));
 const L=path.join(G,'token-locale.json');fs.rmSync(L,{force:true});cfg();modo='uso';assert.ok(!(await c.t('rispondi',{compito:'x'})).e);modo='codice';
 const p=spawn(BIN,['plancia'],{env:ENV});const url=await new Promise(z=>p.stdout.on('data',d=>{const m=/http:\S+/.exec(d);if(m)z(new URL(m[0]));}));
 const ora=Math.floor(Date.now()/1000);let t;for(let i=0;i<40&&!t?.cloud;i++){await new Promise(z=>setTimeout(z,100));t=await (await fetch(url.origin+'/api/token',{method:'POST',headers:{'X-Guardiano':url.hash.slice(1)},body:JSON.stringify({oggi:ora-7200,settimana:ora-7*86400})})).json();}p.kill();
 assert.deepEqual(t.cloud.oggi,{entrata:4,uscita:47,cache_letta:2000,cache_scritta:100});assert.equal(t.cloud.settimana.uscita,47);assert.equal(t.cloud.totale.uscita,52);
 assert.deepEqual(t.locale.oggi,{entrata:20,uscita:30,cache_letta:100,cache_scritta:0});assert.ok(!fs.readFileSync(path.join(G,'token-cloud.json'),'utf8').includes('SEGRETO'));});
await test('codice isolato: cartelle e nomi rifiutati',async()=>{cfg();for(const x of [{cartella:fuori},{cartella:f('link')},{cartella:P},{immagine:'--privileged'},{comando:[]}]){const r=await isolata(x);assert.ok(r.e,r.x);assert.doesNotMatch(r.x,/NON ESEGUITO|FALLITO|RIUSCITO/);}});
if(process.platform==='linux')await soloGithub('codice isolato: niente rete, niente scrittura, solo le bozze','Serve Docker con l\'immagine busybox.',async()=>{cfg({secondi_massimi:5});
 fs.writeFileSync(f('ciao.sh'),'cat in.txt; ls /sys/class/net');const r=await isolata({comando:['sh','ciao.sh']});assert.match(r.x,/RIUSCITO/);assert.match(r.x,/CONTENUTO-INPUT\s*lo\s/);assert.doesNotMatch(r.x,/eth0/);
 assert.match((await isolata({comando:['wget','-T','3','-O-','http://1.1.1.1']})).x,/FALLITO[^]*unreachable/);
 assert.match((await isolata({comando:['touch','/bozze/nuovo']})).x,/FALLITO[^]*Read-only/);assert.ok(!(await isolata({comando:['touch','/tmp/nuovo']})).e);
 assert.match((await isolata({comando:['cat','/bozze/link/segreto.txt']})).x,/FALLITO/);
 assert.match((await isolata({comando:['sleep','60']})).x,/FERMATO: superati 5/);
 assert.match((await isolata({immagine:'inesistente:1'})).x,/NON ESEGUITO.*docker pull/);});
if(process.platform!=='linux'||!process.env.GITHUB_ACTIONS)await test('codice isolato: senza Docker o senza immagine non esegue',async()=>{assert.match((await isolata({immagine:'inesistente:1'})).x,/NON ESEGUITO/);});
// Le prove con un modello avviato dal Guardiano: file finti, configurazione, processo in uso.
async function conMotore(){
 const LS=path.join(path.dirname(BIN),'examples','llama-server'+(process.platform==='win32'?'.exe':''));
 const [grande,piccolo,rotto,disegni]=['grande','piccolo','rotto','disegni'].map(x=>{const p=path.join(T,x+'.gguf');fs.writeFileSync(p,'');return p;});
 const tmp=http.createServer();await new Promise(z=>tmp.listen(0,'127.0.0.1',z));const porta=tmp.address().port;await new Promise(z=>tmp.close(z));
 const M=(x={})=>cfg({indirizzo:'http://127.0.0.1:'+porta,llama_server:LS,modello_normale:grande,modello_leggero:piccolo,attesa_cambio_min:0,gpu_carico_max:0,vram_altri_max_mb:0,schermo_intero:false,secondi_senza_risposta:60,...x});
 const pid=()=>JSON.parse(fs.readFileSync(path.join(G,'motore.json'))).processo?.pid,vivo=p=>{try{process.kill(p,0);return process.platform!=='linux'||!/\) Z /.test(fs.readFileSync(`/proc/${p}/stat`,'utf8'))}catch{return false}};
 const SD=path.join(path.dirname(BIN),'examples','sd-cli'+(process.platform==='win32'?'.exe':'')),I={programma_immagini:SD,modello_immagini:disegni,encoder_immagini:piccolo,vae_immagini:grande,passi_immagini:5};
 const m=(tipo,file,x={})=>c.t('metti_in_coda',{tipo,compito:'una "volpe" è qui',file:f(file),...x});
 return {LS,SD,I,M,m,pid,vivo,porta,grande,piccolo,rotto};}
// La plancia aperta, con le richieste che fa la pagina.
async function conPlancia(){
 const pl=spawn(BIN,['plancia'],{env:ENV}),u=await new Promise(z=>pl.stdout.on('data',d=>{const m=/http:\S+/.exec(d);if(m)z(new URL(m[0]));}));
 const q=async(via,dati)=>{const r=await fetch(u.origin+via,{method:dati?'POST':'GET',headers:{'X-Guardiano':u.hash.slice(1)},body:dati&&JSON.stringify(dati)});return r.ok?(r.headers.get('content-type').includes('json')?r.json():r.text()):Promise.reject(new Error(await r.text()));};
 const esito=async()=>{for(;;){const d=await q('/api/diretto');if(!d.in_corso)return d;await new Promise(z=>setTimeout(z,100));}},chat=async(messaggi,x={})=>{await q('/api/chat',{messaggi:messaggi.map((testo,i)=>({mio:i%2===0,testo})),...x});return esito();};
 const chiudi=async()=>{const spenta=new Promise(z=>pl.on('exit',z));await q('/api/chiusa',{});await spenta;};
 return {u,q,esito,chat,chiudi};}
// Un elenco di modelli salvato dalla plancia, con uno per le immagini.
async function conElenco({SD},q){
 const leggiC=async()=>(await q('/api/config')).config,salvaC=x=>q('/api/config',x);const base=await leggiC();
 const [terzo,disegno]=['terzo.gguf','flux-prova.gguf'].map(x=>{const p=path.join(T,'nuovi',x);fs.mkdirSync(path.dirname(p),{recursive:true});fs.writeFileSync(p,'');return p;});
 const nuovo=(file,nome,tipo)=>({file,nome,tipo});const e={...base,programma_immagini:SD,modello_immagini:disegno,modelli:[...base.modelli,nuovo(terzo,'Terzo','testo'),nuovo(disegno,'Disegno','immagini')]};
 return {leggiC,salvaC,terzo,disegno,nuovo,base,e};}
corrente='motore';
await test('motore: avvia, cambia livello, riusa, si spegne',async()=>{
 const {LS,M,pid,vivo,porta,grande,piccolo,rotto}=await conMotore();
 M();assert.match((await c.t('stato')).x,/EQUILIBRIO[^]*a riposo/);assert.equal(fs.existsSync(path.join(G,'motore.json'))&&pid()||null,null);
 let r=await c.t('rispondi',{compito:'x'});assert.match(r.x,/sono grande/);const p1=pid();assert.ok(vivo(p1));
 const log=fs.readFileSync(path.join(G,'motore.log'),'utf8');for(const o of ['--host 127.0.0.1','--cors-origins localhost','--offline','-c 8192'])assert.ok(log.includes(o),o);
 if(process.platform==='win32'){const w=execFileSync('powershell',['-NoProfile','-Command',`(Get-Process -Id ${p1}).MaxWorkingSet.ToInt64()/1GB`],{encoding:'utf8'});assert.equal(Number(w.trim().replace(',','.')),4);}
 await c.t('rispondi',{compito:'x'});assert.equal(pid(),p1,'riavviato senza motivo');
 // Il modello principale cambia: il vecchio processo si chiude e ne parte un altro.
 M({modello_normale:piccolo});r=await c.t('rispondi',{compito:'x'});assert.match(r.x,/sono piccolo/);assert.ok(!vivo(p1));const p2=pid();assert.notEqual(p1,p2);
 // I livelli di uso del PC: modello, contesto e delega cambiano insieme.
 const argom=()=>fs.readFileSync(path.join(G,'motore.log'),'utf8');
 M({uso_pc:'bilanciato',contesto:16384});assert.match((await c.t('stato')).x,/Limiti: 16384 token in tutto, 2048 di risposta, uso del PC bilanciato/);
 r=await c.t('rispondi',{compito:'x'});assert.match(r.x,/sono grande/);assert.ok(argom().includes('-c 16384'));const pb=pid();
 M({uso_pc:'massimo',contesto:16384});assert.match((await c.t('stato')).x,/LIVELLO MASSIMO/);await c.t('rispondi',{compito:'x'});assert.equal(pid(),pb,'riavviato senza motivo');
 M({uso_pc:'leggero',contesto:16384});assert.match((await c.t('stato')).x,/LIVELLO LEGGERO[^]*Limiti: 8192 token in tutto, 2000 di risposta, uso del PC leggero/);
 r=await c.t('rispondi',{compito:'x'});assert.match(r.x,/sono piccolo/);assert.ok(argom().includes('-c 8192'));const p2b=pid();
 // Solo cloud: la sorveglianza lo spegne.
 assert.ok(!vivo(p2));M({modello_normale:piccolo,preferenza:'cloud'});for(let i=0;i<30&&vivo(p2b);i++)await new Promise(z=>setTimeout(z,500));assert.ok(!vivo(p2b));
 M({modello_normale:rotto});r=await c.t('rispondi',{compito:'x'});assert.match(r.x,/chiuso subito[^]*modello rotto/);
 // Un server avviato da altri si usa, ma non si ferma.
 const altro=spawn(LS,['-m',grande,'--port',String(porta),'-c','8192']);await new Promise(z=>setTimeout(z,1500));M({modello_normale:piccolo});r=await c.t('rispondi',{compito:'x'});assert.match(r.x,/sono grande/);M({preferenza:'cloud'});await new Promise(z=>setTimeout(z,6000));assert.ok(vivo(altro.pid));altro.kill();await new Promise(z=>setTimeout(z,300));
 // Chiudendo l'ultima sessione il modello si spegne; con un'altra aperta resta.
 M();const d=cliente();assert.match((await d.t('rispondi',{compito:'x'})).x,/sono grande/);const p3=pid();const fine=x=>new Promise(z=>{x.p.on('exit',z);x.p.stdin.end();});await fine(d);assert.ok(vivo(p3));
 await fine(c);assert.ok(!vivo(p3));c=cliente();
 // Taratura: una alla volta, si interrompe, e un contesto che non parte è solo un limite.
 const prova=(x,poi)=>new Promise(z=>{const p=spawn(BIN,['taratura',x],{env:ENV});let o='';for(const s of [p.stdout,p.stderr])s.on('data',d=>o+=d);p.on('close',()=>z(o));poi?.();});
 M({preferenza:'cloud'});assert.match(await prova('piccolo'),/Solo cloud/);M({ram_libera_min_gb:4000});assert.match(await prova('piccolo'),/abbastanza RAM/);
 M();const ferma=prova('grande',async()=>{await new Promise(z=>setTimeout(z,5000));assert.match((await c.t('rispondi',{compito:'x'})).x,/OCCUPATO/);fs.writeFileSync(path.join(G,'taratura.ferma'),'');});assert.match(await ferma,/annullata/);assert.ok(!fs.existsSync(path.join(G,'modelli-provati.json')));
 M();r=await prova('piccolo');console.log('  ',r.trim());assert.match(r,/contesto fino a 16384 token, 50 token/);assert.equal(JSON.parse(fs.readFileSync(path.join(G,'motore.json'))).processo,null);
 assert.equal(JSON.parse(fs.readFileSync(path.join(G,'modelli-provati.json')))[piccolo].contesto_massimo,16384);
 cfg();});
corrente='immagini';
await test('immagini: coda, uso diretto dalla plancia, spegnimento',async()=>{
 const {I,M,m,pid,vivo,piccolo}=await conMotore();let r;
 // Immagini: Qwen si spegne, l'immagine passa avanti ai testi, poi Qwen riparte da solo.
 M(I);assert.match((await c.t('stato')).x,/Immagini: modello locale pronto/);await c.t('rispondi',{compito:'x'});const p4=pid();assert.ok(vivo(p4));
 assert.match((await m('immagine','v.jpg')).x,/\.png/);assert.match((await m('immagine','v.png',{larghezza:500})).x,/multipli di 16/);
 await m('immagine','v.png',{altezza:512,seme:7});await m('testo','dopo.txt');await m('immagine','v2.png',{compito:'rotta'});
 let visto='';for(let k=0;k<100&&!fs.existsSync(f('dopo.txt'));k++){await new Promise(z=>setTimeout(z,200));const x=(await c.t('coda')).x;if(/v\.png, in corso: passo \d di 5/.test(x)){visto=x;assert.ok(!vivo(p4));}}
 assert.ok(visto);assert.equal(fs.readFileSync(f('v.png'),'utf8'),'una "volpe" è qui 1024x512 seme 7');assert.equal(fs.readFileSync(f('dopo.txt'),'utf8'),'sono grande\n');assert.ok(fs.statSync(f('v.png')).mtimeMs<fs.statSync(f('dopo.txt')).mtimeMs);
 r=await c.t('coda',{aspetta_secondi:5});assert.match(r.x,/v2\.png, FALLITO: Generazione non riuscita[^]*descrizione rotta/);for(const x of ['immagine.txt','immagine.png'])assert.ok(!fs.existsSync(path.join(G,x)));
 // Solo cloud la ferma a metà: resta in coda e riparte quando si può.
 await m('immagine','v3.png');M({...I,passi_immagini:50});await new Promise(z=>setTimeout(z,3000));M({...I,preferenza:'cloud'});await new Promise(z=>setTimeout(z,4000));assert.match((await c.t('coda')).x,/v3\.png, in attesa: /);M(I);for(let k=0;k<60&&!fs.existsSync(f('v3.png'));k++)await new Promise(z=>setTimeout(z,300));assert.ok(fs.existsSync(f('v3.png')));
 // Uso diretto dalla plancia: stesso turno, nessun testo salvato, Qwen spento alla fine.
 const {u,q,esito,chat,chiudi}=await conPlancia();
 assert.equal((await fetch(u.origin+'/api/immagine')).status,403);
 await assert.rejects(q('/api/immagine',{descrizione:'x',larghezza:512,altezza:512,modifica:true}),/Nessuna immagine/);
 let d1=await chat(['PRIVATO QUANTI']);assert.equal(d1.testo,'sono grande, 1 messaggi');assert.equal(d1.errore,null);assert.equal(d1.modello,'grande');
 d1=await chat(['PRIVATO','sono grande','QUANTI'],{modello:piccolo});assert.equal(d1.testo,'sono piccolo, 3 messaggi');assert.match((await c.t('rispondi',{compito:'x'})).x,/sono grande/);
 // La traduzione usa il modello già acceso, con le istruzioni a parte dal testo.
 await assert.rejects(q('/api/traduci',{testo:' '}),/Scrivi/);await q('/api/traduci',{testo:'PRIVATO QUANTI'});d1=await esito();assert.equal(d1.errore,null);assert.match(d1.testo,/^sono (grande|piccolo), 2 messaggi$/);
 await assert.rejects(chat([' ']),/Scrivi/);await assert.rejects(q('/api/immagine',{descrizione:'x',larghezza:500,altezza:512}),/multipli/);await assert.rejects(q('/api/immagine',{descrizione:'x',larghezza:2048,altezza:2048}),/troppo grande/);
 // Un'immagine di Claude in corso: la chat aspetta, poi passa davanti agli altri compiti.
 await m('immagine','w1.png');await new Promise(z=>setTimeout(z,1200));await m('immagine','w2.png');await q('/api/chat',{messaggi:[{mio:true,testo:'PRIVATO'}]});await assert.rejects(chat(['x']),/in corso/);let nota='';for(let k=0;k<20&&!nota;k++){nota=(await q('/api/diretto')).nota;await new Promise(z=>setTimeout(z,50));}assert.match(nota,/tocca a te/);
 d1=await esito();assert.equal(d1.testo,'sono grande',d1.errore);assert.ok(fs.existsSync(f('w1.png'))&&!fs.existsSync(f('w2.png')));for(let k=0;k<60&&!fs.existsSync(f('w2.png'));k++)await new Promise(z=>setTimeout(z,300));assert.ok(fs.existsSync(f('w2.png')));
 await q('/api/immagine',{descrizione:'PRIVATO lago',larghezza:512,altezza:512});await new Promise(z=>setTimeout(z,1500));const s1=await q('/api/stato');assert.match(s1.diretto.nota,/passo \d di 5/);assert.equal(s1.modello.in_uso,true);
 d1=await esito();assert.equal(d1.errore,null);assert.match(await q('/api/immagine'),/^PRIVATO lago 512x512/);assert.ok(!fs.existsSync(path.join(G,'immagini'))&&!fs.existsSync(path.join(G,'immagine.png')));
 await q('/api/immagine',{descrizione:'y',larghezza:512,altezza:512});await new Promise(z=>setTimeout(z,1200));await q('/api/ferma',{});d1=await esito();assert.match(d1.errore,/annullat/i);assert.match(await q('/api/immagine'),/^PRIVATO lago/);assert.ok(!fs.existsSync(path.join(G,'immagini')));
 for(const x of fs.readdirSync(G).filter(x=>fs.statSync(path.join(G,x)).isFile()))assert.ok(!fs.readFileSync(path.join(G,x),'utf8').includes('PRIVATO'),x);
 M({...I,preferenza:'cloud'});assert.match((await chat(['x'])).errore,/Solo cloud/);M(I);
 M(I);
 // Senza sessioni di Claude: la pagina basta, e chiudendola Qwen si spegne.
 const via=new Promise(z=>c.p.on('exit',z));c.p.stdin.end();await via;assert.equal((await chat(['x'])).testo,'sono grande');const p5=pid();assert.ok(vivo(p5));
 if(process.env.CI&&process.platform==='win32'){await q('/api/collegamento',{});assert.equal((await q('/api/stato')).collegamento,true);const l=execFileSync('powershell',['-NoProfile','-Command',"$l=(New-Object -ComObject WScript.Shell).CreateShortcut((Join-Path ([Environment]::GetFolderPath('Programs')) 'Guardiano.lnk'));$l.TargetPath+'|'+$l.Arguments"],{encoding:'utf8'}).trim();assert.equal(l.toLowerCase(),(fs.realpathSync.native(BIN)+'|apri').toLowerCase());}
 await chiudi();assert.ok(!vivo(p5));c=cliente();});
corrente='modelli';
await test('modelli: elenco, scelta, passi, modifica e misure grandi',async()=>{
 const k=await conMotore(),{SD,M,grande,piccolo}=k;M();const {q,esito,chat,chiudi}=await conPlancia();let r,d1;
 // Elenco dei modelli: la configurazione vecchia vale finché non si salva, poi resta una copia.
 const vecchia=fs.readFileSync(cfgF,'utf8'),copia=path.join(G,'config-prima-dell-elenco.json');assert.ok(!vecchia.includes('modelli')&&!fs.existsSync(copia));
 const {leggiC,salvaC,terzo,disegno,nuovo,base,e}=await conElenco(k,q);
 assert.deepEqual(base.modelli.map(x=>[x.nome,x.tipo]),[['grande','testo'],['piccolo','testo']]);assert.equal((await q('/api/stato')).azioni.immagine,false);
 assert.deepEqual((await q('/api/cerca',{percorso:path.join(T,'nuovi')})).trovati.map(x=>[x.nome,x.tipo]),[['flux-prova','immagini'],['terzo','testo']]);
 await assert.rejects(salvaC({...e,modello_normale:disegno}),/non è nell'elenco/);await assert.rejects(salvaC({...e,modelli:[...e.modelli,nuovo(path.join(T,'manca.gguf'),'x','testo')]}),/file esistente/);
 await salvaC(e);assert.equal(fs.readFileSync(copia,'utf8'),vecchia);assert.equal((await leggiC()).contesto,JSON.parse(vecchia).contesto??8192);assert.deepEqual((await q('/api/stato')).azioni,{chat:true,immagine:true});
 assert.match((await c.t('stato')).x,/puoi sceglierne uno con "modello": grande, principale; piccolo, leggero; Terzo\./);
 r=await c.t('rispondi',{compito:'x',modello:'terzo'});assert.match(r.x,/sono terzo[^]*, Terzo\]/);assert.match((await c.t('rispondi',{compito:'x',modello:'boh'})).x,/sconosciuto: boh\. Disponibili: grande, piccolo, Terzo/);
 d1=await chat(['x'],{modello:terzo});assert.equal(d1.modello,'Terzo');await q('/api/immagine',{descrizione:'x',larghezza:256,altezza:256,modello:disegno});d1=await esito();assert.equal(d1.errore,null);
 // La sequenza dei passi arriva a sd-cli e non può contenere altre opzioni.
 const conSequenza=s=>({...e,modelli:e.modelli.map(x=>x.file===disegno?{...x,passi:2,sequenza:s}:x)});for(const s of ['--llm','1.0, 0.5','a;b'])await assert.rejects(salvaC(conSequenza(s)),/sequenza/);
 await salvaC(conSequenza('1.0,0.5,0.0'));await q('/api/immagine',{descrizione:'x',larghezza:256,altezza:256});d1=await esito();assert.equal(d1.errore,null);assert.match(await q('/api/immagine'),/1\.0,0\.5,0\.0$/);
 const conta=await q('/api/token',{oggi:0,settimana:0});assert.ok(conta.immagini.oggi.create>=2&&conta.immagini.totale.secondi>0);assert.equal((await q('/api/stato')).registro.find(x=>x.strumento==='immagine').misura,'256x256');
 // Una modifica parte dall'ultima immagine, che poi viene sostituita. La visione serve solo in quel caso.
 await salvaC({...e,modelli:e.modelli.map(x=>x.file===disegno?{...x,passi:2,visione:grande}:x)});for(const [descrizione,modifica] of [['prima',false],['dopo',true]]){await q('/api/immagine',{descrizione,larghezza:256,altezza:256,modifica});d1=await esito();assert.equal(d1.errore,null);const x=await q('/api/immagine');if(modifica)assert.match(x,/^dopo 256x256 seme \d+ \[prima: prima 256x256 seme \d+\] con visione$/);else assert.match(x,/^prima 256x256 seme \d+$/);}
 await assert.rejects(q('/api/immagine',{descrizione:'x',larghezza:1536,altezza:1536,modifica:true}),/fino a 1024x1024/);
 // Sopra la misura normale il calcolo va diviso in parti.
 await q('/api/immagine',{descrizione:'grande',larghezza:2048,altezza:1152});d1=await esito();assert.equal(d1.errore,null);assert.match(await q('/api/immagine'),/^grande 2048x1152 seme \d+ a pezzi$/);
 assert.ok(!fs.readdirSync(G).some(x=>/^immagine/.test(x)));
 // Il ruolo fissato dall'utente vince sulla richiesta di Claude. Un file sparito non impedisce di cambiare il resto.
 await salvaC({...e,ruolo_locale:piccolo});assert.match((await c.t('rispondi',{compito:'x',modello:'terzo'})).x,/sono piccolo/);fs.rmSync(terzo);await salvaC({...e,modelli:e.modelli.map(x=>x.file===grande?{...x,nome:'Grande'}:x)});
 await salvaC({...e,modelli:e.modelli.filter(x=>x.tipo==='testo'&&x.file!==terzo),modello_immagini:''});assert.equal((await q('/api/stato')).azioni.immagine,false);assert.ok(fs.existsSync(disegno));
 await chiudi();});
corrente='storia';
await test('storia: scene, ripresa, rifacimento e modello già caldo',async()=>{
 const k=await conMotore(),{M,grande,pid,vivo}=k;M();let {q,esito,chiudi}=await conPlancia(),d1;const {salvaC,disegno,e}=await conElenco(k,q);
 await salvaC({...e,modelli:e.modelli.map(x=>x.file===disegno?{...x,passi:2,visione:grande}:x)});
 // Le istruzioni si cambiano dalla plancia, le regole fisse restano e un'altra versione riporta le predefinite.
 const guida=()=>q('/api/istruzioni'),salvaG=(nome,testo)=>q('/api/istruzioni',{nome,testo}),IS=path.join(G,'istruzioni.json');let g=await guida();
 assert.deepEqual(Object.keys(g).sort(),['storia','traduzione']);assert.ok(Object.values(g).every(x=>x.testo===x.predefinite));assert.match(g.storia.regole,/always adults/);assert.doesNotMatch(g.storia.testo,/always adults/);
 for(const [x,errore] of [[['boh','x'],/sconosciute/],[['storia','x'.repeat(8001)],/troppo lunghe/]])await assert.rejects(salvaG(...x),errore);
 const titolo=async()=>{await q('/api/storia',{testo:'x',immagini:3});for(let k=0;k<100&&!(await q('/api/storia')).storia;k++)await new Promise(z=>setTimeout(z,100));const s=(await q('/api/storia')).storia?.titolo;await q('/api/ferma',{});await esito();return s;},traduci=async()=>{await q('/api/traduci',{testo:'x'});return (await esito()).testo;};
 await salvaG('storia','ISTRUZIONI MIE');g=await salvaG('traduzione',' ISTRUZIONI MIE ');assert.equal(g.traduzione.testo,'ISTRUZIONI MIE');assert.equal(await titolo(),'Mie con regole');assert.match(await traduci(),/istruzioni mie$/);
 g=await salvaG('traduzione','');assert.equal(g.traduzione.testo,g.traduzione.predefinite);assert.equal(g.storia.testo,'ISTRUZIONI MIE');assert.doesNotMatch(await traduci(),/istruzioni mie/);
 fs.writeFileSync(IS,JSON.stringify({...JSON.parse(fs.readFileSync(IS,'utf8')),versione:'0.0.1'}));g=await guida();assert.equal(g.storia.testo,g.storia.predefinite);
 await chiudi();({q,esito,chiudi}=await conPlancia());
 // Una storia: una sceneggiatura, poi una scena alla volta che guarda la precedente. Fermata, riprende da dove era.
 const storia=()=>q('/api/storia'),pronte=async()=>(await storia()).storia.scene.filter(x=>x.pronta).length;
 assert.equal((await storia()).storia,null);for(const via of ['/api/prosegui','/api/scena'])await assert.rejects(q(via,{numero:1}),/Nessuna storia/);
 for(const [x,errore] of [[{testo:' ',immagini:4},/Scrivi/],[{testo:'x',immagini:2},/da 3 a 20/],[{testo:'x'.repeat(6001),immagini:4},/troppo lungo/]])await assert.rejects(q('/api/storia',x),errore);
 await q('/api/storia',{testo:'PRIVATO Ada va al mare',immagini:4});for(let k=0;k<200&&!((await storia()).storia&&await pronte()>=2);k++)await new Promise(z=>setTimeout(z,100));
 d1=await q('/api/diretto');assert.equal(d1.storia,true);assert.equal(d1.testo,'');assert.match(d1.nota,/immagine [234] di 4/);await q("/api/ferma",{});d1=await esito();assert.match(d1.errore,/annullat|fermato/i);const fatte=await pronte();assert.ok(fatte>=2&&fatte<4);await assert.rejects(q('/api/scena',{numero:4}),/non è ancora stata creata/);
 await q('/api/prosegui',{});d1=await esito();assert.equal(d1.errore,null);let st=(await storia()).storia;assert.deepEqual([st.titolo,st.solo_testo,st.scene.length,st.scene[3]],['Prova',false,4,{testo:'PRIVATO 4',secondi:4,pronta:true,cancellata:false,versione:0}]);
 assert.match(await q('/api/storia/1'),/^scena 1\n[^\[]*Ada: cappotto rosso[^\[]*1024x688 seme \d+$/);assert.match(await q('/api/storia/2'),/^scena 2\n[^\[]*reference image[^]*\[prima: scena 1\n/);
 await assert.rejects(q('/api/storia/5'),/non disponibile/);await assert.rejects(q('/api/prosegui',{}),/già completa/);assert.ok((await storia()).secondi_immagine>0);
 // Rifare una scena: da capo con un altro seme, o correggendo quella che c'è. Le altre non cambiano.
 for(const [x,errore] of [[{numero:9},/Numero non valido/],[{numero:0},/Numero non valido/],[{numero:1,correzione:'x'.repeat(2001)},/troppo lung/]])await assert.rejects(q('/api/scena',x),errore);
 const scena=async x=>{await q('/api/scena',x);const d=await esito();assert.equal(d.errore,null);assert.equal(d.storia,true);return q('/api/storia/'+x.numero);},versioni=async()=>(await storia()).storia.scene.map(x=>x.versione);
 const una=await q('/api/storia/1'),due=await q('/api/storia/2'),rifatta=await scena({numero:2});assert.match(rifatta,/^scena 2\n[^]*\[prima: scena 1\n/);assert.notEqual(rifatta,due);assert.equal(await q('/api/storia/1'),una);assert.deepEqual(await versioni(),[0,1,0,0]);
 // La prima non ha scene prima di sé: guarda quella dopo. La correzione parte dall'immagine stessa.
 assert.match(await scena({numero:1}),/^scena 1\n[^]*\[prima: scena 2\n/);assert.match(await scena({numero:3,correzione:'PRIVATO cappello verde'}),/^PRIVATO cappello verde\n[^\[]*1024x688 seme \d+[^\[]*\[prima: scena 3\n/);
 // Fermata a metà, resta quella di prima.
 await q('/api/scena',{numero:2,correzione:''});await new Promise(z=>setTimeout(z,300));await q('/api/ferma',{});d1=await esito();assert.match(d1.errore,/annullat|fermato/i);assert.equal(await q('/api/storia/2'),rifatta);assert.deepEqual(await versioni(),[1,1,1,0]);
 // Un modello che non accetta riferimenti racconta lo stesso, con le sole descrizioni.
 await q('/api/storia',{testo:'NORIF',immagini:3});d1=await esito();assert.equal(d1.errore,null);st=(await storia()).storia;assert.ok(st.solo_testo&&st.scene.every(x=>x.pronta));assert.ok(!(await q('/api/storia/3')).includes('[prima'));
 for(const x of fs.readdirSync(G).filter(x=>fs.statSync(path.join(G,x)).isFile()))assert.ok(!/^immagine/.test(x)&&!fs.readFileSync(path.join(G,x),'utf8').includes('PRIVATO'),x);
 // Mentre si scrive si carica il modello leggero, ma un'immagine lo interrompe. Poi traduce il modello già acceso.
 assert.ok(!pid());await q('/api/scalda',{});await q('/api/immagine',{descrizione:'x',larghezza:256,altezza:256});d1=await esito();assert.equal(d1.errore,null);assert.ok(!pid());
 await q('/api/scalda',{});for(let k=0;k<100&&!pid();k++)await new Promise(z=>setTimeout(z,100));const caldo=pid();assert.ok(vivo(caldo));
 await q('/api/traduci',{testo:'una volpe'});d1=await esito();assert.equal(d1.errore,null);assert.equal(d1.testo,'sono piccolo');assert.equal(pid(),caldo);
 await chiudi();});
corrente='pc';
await test('si ferma se un altro programma sta creando un\'immagine',async()=>{
 const {SD,M}=await conMotore(),testo=path.join(T,'altro.txt');fs.writeFileSync(testo,'x');M();
 const altro=spawn(SD,['--prompt-file',testo,'--steps','100','-o',path.join(T,'altro.png')]),{GUARDIANO_IGNORA_GENERATORI,...env}=ENV,d=cliente(env);await new Promise(z=>setTimeout(z,500));
 assert.match((await d.t('rispondi',{compito:'x'})).x,/Un altro programma sta creando/);const chiuso=new Promise(z=>altro.on('exit',z));altro.kill();await chiuso;d.p.stdin.end();cfg();});
if(process.platform==='win32')await soloGithub('firewall: blocca internet, non questo PC, e si accorge se il programma cambia','Modifica le regole del firewall di Windows.',async()=>{
 // Un finto llama-server.exe: Node con quel nome, che a richiesta prova a uscire su internet.
 const codice="require('http').createServer((q,r)=>{const s=require('net').connect(443,'github.com');const f=x=>{s.destroy();r.end(x)};s.setTimeout(5000,()=>f('chiuso'));s.on('connect',()=>f('aperto'));s.on('error',()=>f('chiuso'))}).listen(+process.argv[1],'127.0.0.1',()=>console.log('su'))";
 const porta=18091,D1=path.join(T,"l'IA uno"),D2=path.join(T,'due');for(const d of [D1,D2]){fs.mkdirSync(d);fs.copyFileSync(process.execPath,path.join(d,'llama-server.exe'));}
 const su=async d=>{const x=spawn(path.join(d,'llama-server.exe'),['-e',codice,String(porta)]);await new Promise(z=>x.stdout.once('data',z));return x;};
 const giu=x=>new Promise(z=>{x.on('exit',z);x.kill();}),// Un collegamento nuovo ogni volta: mentre PowerShell lavora, quello di prima scade.
  esce=()=>new Promise((z,no)=>http.get({host:'127.0.0.1',port:porta,agent:false},r=>{let o='';r.on('data',d=>o+=d);r.on('end',()=>z(o));}).on('error',no));
 const fw=(...a)=>{const r=spawnSync(BIN,['firewall',...a],{env:ENV,encoding:'utf8'});console.log('  ',a[0]||'verifica',':',(r.stdout+r.stderr).trim());return r.stdout;};
 cfg({indirizzo:'http://127.0.0.1:'+porta});assert.match(fw(),/sconosciuto/);let x=await su(D1);
 try{assert.match(fw(),/assente/);assert.equal(await esce(),'aperto');
 const aggiunta=fw('aggiungi');if(!/attiva/.test(aggiunta)){const s=spawnSync(BIN,['firewall','mostra'],{env:ENV,encoding:'utf8'}).stdout;const r=spawnSync('powershell',['-NoProfile','-NonInteractive','-Command',s],{encoding:'utf8'});console.log(s,r.status,r.stderr);}
 assert.match(aggiunta,/attiva/);assert.equal(await esce(),'chiuso');
 await giu(x);assert.match(fw(),/attiva/);x=await su(D2);assert.match(fw(),/da aggiornare/);assert.equal(await esce(),'aperto');
 assert.match(fw('aggiungi'),/attiva/);assert.equal(await esce(),'chiuso');}
 finally{assert.match(fw('togli'),/assente/);assert.equal(await esce(),'aperto');await giu(x);}
 cfg();});
if(process.platform==='win32')await soloGithub('icona: parte con Claude, apre la plancia con un clic, si spegne da sola','Clicca l\'icona e chiude la plancia: potrebbero essere quelle del Guardiano installato.',async()=>{cfg();
 const processi=()=>execFileSync('powershell',['-NoProfile','-Command',"Get-CimInstance Win32_Process -Filter \"Name='guardiano.exe'\" | ForEach-Object { \"$($_.ProcessId) $([int]($_.WorkingSetSize/1MB)) MB $($_.CommandLine)\" }"],{encoding:'utf8'}).split('\n').map(x=>x.trim()).filter(Boolean);
 const {GUARDIANO_SENZA_ICONA,...env}=ENV;const m=spawn(BIN,['mcp'],{env});await new Promise(z=>setTimeout(z,4000));
 let p=processi();console.log('  ',p.filter(x=>/ icona/.test(x)));assert.equal(p.filter(x=>/ icona --con-claude/.test(x)).length,1);assert.equal(p.filter(x=>/ plancia/.test(x)).length,0);
 const clic=spawnSync('powershell',['-NoProfile','-ExecutionPolicy','Bypass','-File',new URL('icona.ps1',import.meta.url).pathname.slice(1)],{encoding:'utf8'});assert.match(clic.stdout,/cliccata/,clic.stderr);
 await new Promise(z=>setTimeout(z,2000));p=processi().filter(x=>/ plancia/.test(x));assert.equal(p.length,1);process.kill(Number(p[0].split(' ')[0]));
 // Un'icona della stessa versione resta; una più vecchia, che non lascia il segno, cede il posto.
 const segno=path.join(G,'icona.versione'),pidIcona=()=>Number(processi().find(x=>/ icona/.test(x)).split(' ')[0]),prima=pidIcona(),altra=()=>spawn(BIN,['icona','--con-claude'],{env:ENV,stdio:'ignore'});
 assert.match(fs.readFileSync(segno,'utf8'),/^\d+\.\d+\.\d+$/);altra();await new Promise(z=>setTimeout(z,2000));assert.equal(pidIcona(),prima);
 fs.rmSync(segno);altra();await new Promise(z=>setTimeout(z,4000));assert.equal(processi().filter(x=>/ icona/.test(x)).length,1);assert.notEqual(pidIcona(),prima);assert.ok(fs.existsSync(segno));
 const chiusa=new Promise(z=>m.on('close',z));m.stdin.end();await chiusa;await new Promise(z=>setTimeout(z,9000));const icone=()=>processi().filter(x=>/ icona/.test(x)).length;
 // Resta finché è aperta un'altra sessione (c), poi si spegne.
 assert.equal(icone(),1);c.p.stdin.end();await new Promise(z=>setTimeout(z,9000));assert.equal(icone(),0);
 // Avviata a mano, dice se Windows l'ha accettata.
 const i=spawn(BIN,['icona'],{env:ENV});const riga=await new Promise(z=>i.stdout.once('data',d=>z(''+d)));console.log('  ',riga.trim());i.kill();assert.match(riga,/Icona/);});
console.log(n,'prove superate'+(saltate?`, ${saltate} da fare su GitHub`:'')); // Chiusa con garbo, la sessione spegne anche il suo modello finto.
if(c.p.exitCode===null)await new Promise(z=>{c.p.on('exit',z);c.p.stdin.end();}); srv.closeAllConnections(); srv.close(); fs.rmSync(T,{recursive:true,force:true,maxRetries:20,retryDelay:200});
