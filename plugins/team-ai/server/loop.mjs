// Riconosce un testo che si ripete mentre viene generato. Nessuna AI: solo confronti.

// La coda del testo è lo stesso blocco ripetuto? (blocchi da 1 a 600 caratteri)
function codaPeriodica(t) {
  const MIN_TOTALE = 400;
  const MIN_VOLTE = 6;
  const n = t.length;
  if (n < MIN_TOTALE) return null;
  for (let p = 1; p <= 600 && p * MIN_VOLTE <= n; p++) {
    let uguali = 0;
    for (let i = n - 1; i - p >= 0 && t[i] === t[i - p]; i--) uguali++;
    const totale = uguali + p;
    if (uguali > 0 && totale >= MIN_TOTALE && totale / p >= MIN_VOLTE) {
      const blocco = t.slice(n - p);
      // Righe di separazione e spazi sono lunghi ma innocui fino a un certo punto.
      if (!/[\p{L}\p{N}]/u.test(blocco) && totale < 1500) continue;
      return `lo stesso blocco di ${p} caratteri è ripetuto ${Math.floor(totale / p)} volte`;
    }
  }
  return null;
}

// Nelle ultime 500 parole, quante sequenze di 8 parole sono diverse tra loro?
// Coglie i giri lunghi, dove si ripetono interi paragrafi.
function pocheNovita(t) {
  const parole = t.slice(-8000).split(/\s+/).filter(Boolean).slice(-500);
  if (parole.length < 500) return null;
  const viste = new Set();
  const totale = parole.length - 7;
  for (let i = 0; i < totale; i++) viste.add(parole.slice(i, i + 8).join(' '));
  const quota = viste.size / totale;
  return quota < 0.3 ? `solo il ${Math.round(quota * 100)}% del testo recente è nuovo` : null;
}

export function trovaLoop(testo) {
  return codaPeriodica(testo.slice(-6000)) || pocheNovita(testo);
}
