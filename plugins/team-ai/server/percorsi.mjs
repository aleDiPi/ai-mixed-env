// Decide se un percorso sta dentro le cartelle scelte dall'utente.
import { realpathSync, existsSync } from 'node:fs';
import path from 'node:path';

const RISERVATI = /^(con|prn|aux|nul|com\d|lpt\d)(\..*)?$/i;

// Percorso reale anche se il file (o la sua cartella) non esiste ancora:
// risolve i collegamenti della parte che esiste e aggiunge il resto.
// ".native" espande anche i nomi brevi di Windows, come GIT~1 per .git.
function reale(p) {
  let base = path.resolve(p);
  const resto = [];
  while (!existsSync(base)) {
    const su = path.dirname(base);
    if (su === base) break;
    resto.unshift(path.basename(base));
    base = su;
  }
  return path.join(realpathSync.native(base), ...resto);
}

export function verificaPercorso(richiesto, cartelle, scopo) {
  if (!cartelle.length) {
    throw new Error(`Nessuna cartella consentita per ${scopo}. L'utente deve indicarla nel file di configurazione.`);
  }
  if (typeof richiesto !== 'string' || !path.isAbsolute(richiesto)) {
    throw new Error(`Serve un percorso completo, non relativo: ${richiesto}`);
  }
  const file = reale(richiesto);
  for (const c of cartelle) {
    if (!path.isAbsolute(c) || !existsSync(c)) continue;
    const radice = realpathSync.native(c);
    if (radice === path.parse(radice).root) continue; // un disco intero non è una scelta
    const rel = path.relative(radice, file);
    if (!rel || rel === '..' || rel.startsWith('..' + path.sep) || path.isAbsolute(rel)) continue;
    for (const parte of rel.split(path.sep)) {
      if (parte.startsWith('.')) throw new Error(`File e cartelle nascosti non sono consentiti: ${parte}`);
      if (/[:*?"<>|\0]/.test(parte) || /[. ]$/.test(parte) || RISERVATI.test(parte)) {
        throw new Error(`Nome non consentito: ${parte}`);
      }
    }
    return file;
  }
  throw new Error(`Fuori dalle cartelle consentite per ${scopo}: ${richiesto}`);
}
