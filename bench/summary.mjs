// Prints the median of each metric for each browser and site, from the
// file of bench/run.sh. The first uri of the uri file is the warm-up page.
// usage: node bench/summary.mjs results.tsv bench/urls.txt
import { readFileSync } from 'node:fs';

const uris = readFileSync(process.argv[3], 'utf8').split('\n')
  .map(l => l.trim()).filter(l => l && !l.startsWith('#')).slice(1);
const rows = readFileSync(process.argv[2], 'utf8').trim().split('\n').map(l => {
  const [browser, round, uri, json] = l.split('\t');
  return { browser, round, uri, m: JSON.parse(json) };
});
const browsers = [...new Set(rows.map(r => r.browser))];
const median = a => { const s = [...a].sort((x, y) => x - y); const n = s.length;
  return n ? (n % 2 ? s[(n - 1) / 2] : (s[n / 2 - 1] + s[n / 2]) / 2) : NaN; };
const pick = (b, u, k) => rows.filter(r => r.browser === b && r.uri === u && !r.m.timeout && !r.m.error)
  .map(r => r.m[k]).filter(v => typeof v === 'number' && v > 0);

for (const k of ['load', 'dcl', 'fcp', 'req', 'kb']) {
  console.log(`\n${k} (median)`);
  console.log(['site', ...browsers].map(s => s.padEnd(16)).join(''));
  const total = Object.fromEntries(browsers.map(b => [b, 0]));
  for (const u of uris) {
    const host = new URL(u).host.replace(/^www\./, '');
    const vals = browsers.map(b => median(pick(b, u, k)));
    vals.forEach((v, i) => { if (!isNaN(v)) total[browsers[i]] += v; });
    console.log([host, ...vals.map(v => isNaN(v) ? '-' : String(Math.round(v)))].map(s => s.padEnd(16)).join(''));
  }
  console.log(['total', ...browsers.map(b => String(Math.round(total[b])))].map(s => s.padEnd(16)).join(''));
}
const timeouts = rows.filter(r => r.m.timeout).map(r => `${r.browser} ${r.uri}`);
if (timeouts.length) console.log(`\ntimeouts: ${timeouts.join(', ')}`);
