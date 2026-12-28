#!/usr/bin/env node
// Server MCP (stdio) tra Claude e un modello locale servito da llama.cpp.
// Un compito alla volta, arresto automatico dei loop, salvataggio su file
// solo nelle cartelle scelte dall'utente. Nessuna dipendenza esterna.
import { readFileSync, writeFileSync, mkdirSync, openSync, closeSync, unlinkSync, existsSync, statSync } from 'node:fs';
import { createInterface } from 'node:readline';
import os from 'node:os';
import path from 'node:path';
import { trovaLoop } from './loop.mjs';
import { verificaPercorso } from './percorsi.mjs';

const FILE_CONFIG = process.env.MODELLO_LOCALE_CONFIG || path.join(os.homedir(), '.modello-locale.json');
const FILE_LUCCHETTO = path.join(os.tmpdir(), 'modello-locale.lock');
const CARATTERI_PER_TOKEN = 3; // stima prudente

const PREDEFINITI = {
  indirizzo: 'http://127.0.0.1:8080',
  cartelle_scrittura: [],
  cartelle_lettura: [],
  contesto: 8192,
  max_token: 2000,
  secondi_massimi: 300,
  secondi_senza_risposta: 90,
};

function leggiConfig() {
  if (!existsSync(FILE_CONFIG)) return null;
  const c = { ...PREDEFINITI, ...JSON.parse(readFileSync(FILE_CONFIG, 'utf8').replace(/^\uFEFF/, '')) };
  const host = new URL(c.indirizzo).hostname;
  if (!['127.0.0.1', 'localhost', '[::1]'].includes(host)) {
    throw new Error(`L'indirizzo deve essere su questo PC, non ${host}.`);
  }
  for (const k of ['cartelle_scrittura', 'cartelle_lettura']) {
    if (!Array.isArray(c[k])) throw new Error(`${k} deve essere un elenco.`);
  }
  return c;
}

// --- Un compito alla volta, anche tra sessioni di Claude diverse ---

function vivo(pid) {
  try { process.kill(pid, 0); return true; } catch (e) { return e.code === 'EPERM'; }
}

function prendiLucchetto() {
  for (let i = 0; i < 2; i++) {
    try {
      const fd = openSync(FILE_LUCCHETTO, 'wx');
      writeFileSync(fd, String(process.pid));
      closeSync(fd);
      return true;
    } catch (e) {
      if (e.code !== 'EEXIST') throw e;
      let pid = 0;
      let eta = 0;
      try {
        pid = Number(readFileSync(FILE_LUCCHETTO, 'utf8'));
        eta = Date.now() - statSync(FILE_LUCCHETTO).mtimeMs;
      } catch { continue; }
      if (pid ? vivo(pid) : eta < 5000) return false;
      try { unlinkSync(FILE_LUCCHETTO); } catch { /* già tolto da un altro */ }
    }
  }
  return false;
}

function lasciaLucchetto() {
  try {
    if (Number(readFileSync(FILE_LUCCHETTO, 'utf8')) === process.pid) unlinkSync(FILE_LUCCHETTO);
  } catch { /* niente da togliere */ }
}

// --- Generazione ---

async function genera(cfg, a, avanzamento, annulla) {
  const messaggi = [];
  if (a.ruolo) messaggi.push({ role: 'system', content: a.ruolo });
  let richiesta = '';
  for (const f of a.file_contesto || []) {
    const p = verificaPercorso(f, cfg.cartelle_lettura, 'la lettura');
    if (statSync(p).size > 200_000) throw new Error(`File troppo grande per il modello locale: ${f}`);
    richiesta += `=== ${path.basename(p)} ===\n${readFileSync(p, 'utf8')}\n\n`;
  }
  if (a.contesto) richiesta += `${a.contesto}\n\n`;
  richiesta += a.compito;
  messaggi.push({ role: 'user', content: richiesta });

  const maxToken = Math.max(1, Math.min(a.max_token || cfg.max_token, cfg.contesto));
  const stima = Math.ceil((richiesta.length + (a.ruolo || '').length) / CARATTERI_PER_TOKEN);
  if (stima + maxToken > cfg.contesto) {
    throw new Error(`Troppo lungo: circa ${stima} token di richiesta più ${maxToken} di risposta, su ${cfg.contesto} disponibili. Dividi il compito.`);
  }

  const stop = new AbortController();
  let motivo = null;
  const ferma = (m) => { if (!motivo) { motivo = m; stop.abort(); } };
  const suAnnulla = () => ferma({ tipo: 'annullato', testo: 'richiesta annullata' });
  if (annulla.aborted) suAnnulla();
  annulla.addEventListener('abort', suAnnulla);
  const totale = setTimeout(() => ferma({ tipo: 'tempo', testo: `superati ${cfg.secondi_massimi} secondi` }), cfg.secondi_massimi * 1000);
  let silenzio;
  const vivoAncora = () => {
    clearTimeout(silenzio);
    silenzio = setTimeout(() => ferma({ tipo: 'silenzio', testo: `nessun testo per ${cfg.secondi_senza_risposta} secondi` }), cfg.secondi_senza_risposta * 1000);
  };
  vivoAncora();

  const inizio = Date.now();
  let testo = '';
  let ragionamento = '';
  let fine = null;
  let completo = false;
  let pezzi = 0;
  let uso = null;
  try {
    const r = await fetch(new URL('/v1/chat/completions', cfg.indirizzo), {
      method: 'POST',
      headers: { 'content-type': 'application/json' },
      redirect: 'error',
      signal: stop.signal,
      body: JSON.stringify({
        ...(cfg.modello ? { model: cfg.modello } : {}),
        messages: messaggi,
        max_tokens: maxToken,
        temperature: a.temperatura ?? 0.2,
        stream: true,
        stream_options: { include_usage: true },
        chat_template_kwargs: { enable_thinking: a.ragiona === true },
      }),
    });
    if (!r.ok) throw new Error(`Il modello locale ha risposto con errore ${r.status}: ${(await r.text()).slice(0, 300)}`);
    const dec = new TextDecoder();
    let resto = '';
    for await (const blocco of r.body) {
      resto += dec.decode(blocco, { stream: true });
      const righe = resto.split('\n');
      resto = righe.pop();
      for (const riga of righe) {
        if (!riga.startsWith('data:')) continue;
        const dati = riga.slice(5).trim();
        if (dati === '[DONE]') { completo = true; continue; }
        const j = JSON.parse(dati);
        if (j.error) throw new Error(`Errore del modello locale: ${j.error.message || JSON.stringify(j.error)}`);
        if (j.usage) uso = j.usage;
        const s = j.choices?.[0];
        if (!s) continue;
        if (s.finish_reason) fine = s.finish_reason;
        const nuovo = s.delta?.content || '';
        const pensato = s.delta?.reasoning_content || '';
        if (!nuovo && !pensato) continue;
        vivoAncora();
        testo += nuovo;
        ragionamento += pensato;
        if (++pezzi % 20 === 0) {
          const l = trovaLoop(nuovo ? testo : ragionamento);
          if (l) ferma({ tipo: 'loop', testo: l });
          if (pezzi % 100 === 0) avanzamento(pezzi);
        }
      }
      if (motivo) break;
    }
  } catch (e) {
    if (!motivo) {
      if (e.cause?.code === 'ECONNREFUSED') throw new Error('Il modello locale è spento o non raggiungibile.');
      throw e;
    }
  } finally {
    clearTimeout(totale);
    clearTimeout(silenzio);
    annulla.removeEventListener('abort', suAnnulla);
    stop.abort();
  }

  if (!motivo) {
    const l = trovaLoop(testo);
    if (l) motivo = { tipo: 'loop', testo: l };
    else if (fine === 'length') motivo = { tipo: 'tagliato', testo: `raggiunto il limite di ${maxToken} token` };
    else if (!fine && !completo) motivo = { tipo: 'interrotto', testo: 'la risposta si è interrotta a metà' };
    else if (!testo.trim()) motivo = { tipo: 'vuoto', testo: 'nessun testo nella risposta' };
  }
  const secondi = ((Date.now() - inizio) / 1000).toFixed(1);
  return { testo, motivo, riepilogo: `${uso?.completion_tokens ?? `circa ${pezzi}`} token in ${secondi} s` };
}

function esitoNegativo(r) {
  const coda = r.testo.slice(-300);
  return `FERMATO (${r.motivo.tipo}): ${r.motivo.testo}. ${r.riepilogo}. Non è stato salvato nulla.\n`
    + `Non chiedere di continuare: riparti con un compito più piccolo, oppure passalo a Sonnet dopo due tentativi.`
    + (coda ? `\nUltimi caratteri:\n${coda}` : '');
}

// Se la risposta contiene un solo blocco di codice, tiene solo quello.
function soloCodice(t) {
  const righe = t.replace(/\r\n/g, '\n').trim().split('\n');
  const segni = righe.flatMap((r, i) => (/^```/.test(r) ? [i] : []));
  if (segni.length === 0) return righe.join('\n') + '\n';
  if (segni.length === 2) return righe.slice(segni[0] + 1, segni[1]).join('\n') + '\n';
  return null;
}

// --- Strumenti ---

const COMUNI = {
  compito: { type: 'string', description: 'Un solo compito, con vincoli e formato della risposta' },
  contesto: { type: 'string', description: 'Interfaccia, tipi, test: tutto ciò che serve, completo' },
  ruolo: { type: 'string', description: 'Una frase, con linguaggio e versione' },
  file_contesto: { type: 'array', items: { type: 'string' }, description: 'Percorsi completi letti direttamente dal programma, solo da cartelle consentite' },
  max_token: { type: 'integer', minimum: 1 },
  temperatura: { type: 'number', minimum: 0, maximum: 1.5 },
  ragiona: { type: 'boolean', description: 'Attiva il ragionamento: più lento, predefinito no' },
};

const STATO = {
  name: 'stato',
  description: 'Dice se il modello locale è pronto, quale modello è attivo e quali cartelle può usare.',
  inputSchema: { type: 'object', properties: {} },
};
const RISPONDI = {
  name: 'rispondi',
  description: 'Affida un compito al modello locale e restituisce il testo. Per risposte brevi: riassunti, revisioni, conversioni.',
  inputSchema: { type: 'object', properties: COMUNI, required: ['compito'] },
};
const GENERA = {
  name: 'genera_su_file',
  description: 'Affida al modello locale la scrittura di un file e lo salva in una cartella consentita, senza restituirne il contenuto. Leggi il file prima di eseguirlo.',
  inputSchema: {
    type: 'object',
    properties: {
      ...COMUNI,
      file: { type: 'string', description: 'Percorso completo del file da creare' },
      sovrascrivi: { type: 'boolean', description: 'Predefinito no' },
    },
    required: ['compito', 'file'],
  },
};

async function chiediStato(cfg) {
  const prendi = async (p) => {
    const r = await fetch(new URL(p, cfg.indirizzo), { signal: AbortSignal.timeout(4000), redirect: 'error' });
    if (!r.ok) throw new Error(`errore ${r.status}`);
    return r.json();
  };
  const righe = [];
  try {
    const m = await prendi('/v1/models');
    righe.push(`Pronto. Modello: ${m.data?.map((x) => x.id).join(', ') || 'sconosciuto'}`);
    try {
      const n = (await prendi('/props')).default_generation_settings?.n_ctx;
      if (n) righe.push(`Contesto del server: ${n} token${n < cfg.contesto ? ` (ATTENZIONE: la configurazione ne prevede ${cfg.contesto})` : ''}`);
    } catch { /* informazione facoltativa */ }
  } catch (e) {
    righe.push(`NON DISPONIBILE (${e.cause?.code || e.message}). Affida il lavoro a Sonnet o fallo tu.`);
  }
  righe.push(`Limiti: ${cfg.contesto} token in tutto, ${cfg.max_token} di risposta, ${cfg.secondi_massimi} s.`);
  righe.push(`Può scrivere in: ${cfg.cartelle_scrittura.join('; ') || 'nessuna cartella'}`);
  righe.push(`Può leggere da: ${cfg.cartelle_lettura.join('; ') || 'nessuna cartella'}`);
  return righe.join('\n');
}

async function chiama(nome, a, avanzamento, annulla) {
  const cfg = leggiConfig();
  if (!cfg) return { testo: `NON DISPONIBILE: manca il file ${FILE_CONFIG}. Affida il lavoro a Sonnet o fallo tu.`, errore: nome !== 'stato' };
  if (nome === 'stato') return { testo: await chiediStato(cfg) };
  if (nome !== 'rispondi' && nome !== 'genera_su_file') throw new Error(`Strumento sconosciuto: ${nome}`);
  if (typeof a.compito !== 'string' || !a.compito.trim()) throw new Error('Manca il compito.');

  let file;
  if (nome === 'genera_su_file') {
    file = verificaPercorso(a.file, cfg.cartelle_scrittura, 'la scrittura');
    if (existsSync(file) && !a.sovrascrivi) throw new Error(`Il file esiste già: ${file}`);
  }
  if (!prendiLucchetto()) {
    return { testo: 'OCCUPATO: il modello locale sta già lavorando a un altro compito. Riprova dopo o affida il lavoro a Sonnet.', errore: true };
  }
  try {
    const r = await genera(cfg, a, avanzamento, annulla);
    if (r.motivo) return { testo: esitoNegativo(r), errore: true };
    if (!file) return { testo: `${r.testo.trim()}\n\n[modello locale: ${r.riepilogo}]` };
    const codice = soloCodice(r.testo);
    if (codice === null) {
      return { testo: `NON SALVATO: la risposta contiene più blocchi di codice. Chiedi un solo file, senza spiegazioni. ${r.riepilogo}.`, errore: true };
    }
    // Ricontrolla dopo la generazione: nel frattempo le cartelle possono essere cambiate.
    mkdirSync(path.dirname(file), { recursive: true });
    const finale = verificaPercorso(file, cfg.cartelle_scrittura, 'la scrittura');
    writeFileSync(finale, codice, { flag: a.sovrascrivi ? 'w' : 'wx' });
    return { testo: `Salvato ${finale}: ${codice.split('\n').length - 1} righe, ${r.riepilogo}. È una bozza: leggila prima di eseguirla, poi prova i test.` };
  } finally {
    lasciaLucchetto();
  }
}

// --- Protocollo MCP: un messaggio JSON per riga ---

const invia = (m) => process.stdout.write(JSON.stringify({ jsonrpc: '2.0', ...m }) + '\n');
const inCorso = new Map();

async function gestisci(m) {
  const { id, method, params } = m;
  if (method === 'notifications/cancelled') { inCorso.get(params?.requestId)?.abort(); return; }
  if (id === undefined) return;
  if (method === 'initialize') {
    invia({ id, result: { protocolVersion: params?.protocolVersion || '2025-06-18', capabilities: { tools: {} }, serverInfo: { name: 'modello-locale', version: '0.1.0' } } });
  } else if (method === 'ping') {
    invia({ id, result: {} });
  } else if (method === 'tools/list') {
    // Senza configurazione (per esempio in cloud) resta solo "stato", che spiega il perché.
    invia({ id, result: { tools: existsSync(FILE_CONFIG) ? [STATO, RISPONDI, GENERA] : [STATO] } });
  } else if (method === 'tools/call') {
    const annulla = new AbortController();
    inCorso.set(id, annulla);
    const token = params?._meta?.progressToken;
    const avanzamento = (n) => { if (token !== undefined) invia({ method: 'notifications/progress', params: { progressToken: token, progress: n } }); };
    try {
      const r = await chiama(params?.name, params?.arguments || {}, avanzamento, annulla.signal);
      if (!annulla.signal.aborted) invia({ id, result: { content: [{ type: 'text', text: r.testo }], isError: !!r.errore } });
    } catch (e) {
      if (!annulla.signal.aborted) invia({ id, result: { content: [{ type: 'text', text: `ERRORE: ${e.message}` }], isError: true } });
    } finally {
      inCorso.delete(id);
    }
  } else {
    invia({ id, error: { code: -32601, message: `Metodo sconosciuto: ${method}` } });
  }
}

const righe = createInterface({ input: process.stdin });
righe.on('line', (l) => {
  if (!l.trim()) return;
  let m;
  try { m = JSON.parse(l); } catch { invia({ id: null, error: { code: -32700, message: 'JSON non valido' } }); return; }
  gestisci(m);
});
// Claude ha chiuso la sessione: ferma la generazione e libera il modello.
righe.on('close', () => { for (const a of inCorso.values()) a.abort(); setTimeout(() => process.exit(0), 200); });
process.on('exit', lasciaLucchetto);
for (const s of ['SIGINT', 'SIGTERM']) process.on(s, () => process.exit(0));
