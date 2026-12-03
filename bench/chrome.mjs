// Loads each uri of a file in Google Chrome, cold (a new profile), and
// prints the same metrics as the bench mode of surfer (src/bench.rs).
// usage: node bench/chrome.mjs bench/urls.txt
import { spawn } from 'node:child_process';
import { mkdtempSync, readFileSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

const CHROME = '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome';
const METRICS = "(function(){var n=performance.getEntriesByType('navigation')[0]||{};" +
  "var r=performance.getEntriesByType('resource');" +
  "var b=r.reduce(function(a,e){return a+(e.transferSize||0)},0)+(n.transferSize||0);" +
  "var p=performance.getEntriesByName('first-contentful-paint')[0];" +
  "return JSON.stringify({load:Math.round(n.loadEventEnd||0),dcl:Math.round(n.domContentLoadedEventEnd||0)," +
  "fcp:Math.round(p?p.startTime:0)," +
  "req:r.length+1,kb:Math.round(b/1024)})})()";
const uris = readFileSync(process.argv[2], 'utf8').split('\n')
  .map(l => l.trim()).filter(l => l && !l.startsWith('#'));
const profile = mkdtempSync(join(tmpdir(), 'chrome-bench-'));
const port = 9300 + Math.floor(Math.random() * 500);
const chrome = spawn(CHROME, [`--remote-debugging-port=${port}`, `--user-data-dir=${profile}`,
  '--no-first-run', '--no-default-browser-check', '--disable-extensions',
  // With a window: headless Chrome gets bot checks on some sites.
  '--window-size=1400,900', 'about:blank'], { stdio: 'ignore' });
const sleep = ms => new Promise(r => setTimeout(r, ms));

let target;
for (let i = 0; i < 50 && !target; i++) {
  await sleep(200);
  try {
    const list = await (await fetch(`http://127.0.0.1:${port}/json/list`)).json();
    target = list.find(t => t.type === 'page');
  } catch {}
}
const ws = new WebSocket(target.webSocketDebuggerUrl);
await new Promise(r => ws.addEventListener('open', r, { once: true }));
let id = 0;
const waits = new Map();
const events = [];
ws.addEventListener('message', m => {
  const d = JSON.parse(m.data);
  if (d.id && waits.has(d.id)) { waits.get(d.id)(d.result); waits.delete(d.id); }
  else if (d.method) events.forEach(f => f(d));
});
const send = (method, params = {}) => new Promise(r => {
  const i = ++id; waits.set(i, r); ws.send(JSON.stringify({ id: i, method, params }));
});
await send('Page.enable');
for (const uri of uris) {
  let done;
  const loaded = new Promise(r => { done = r; });
  const f = d => { if (d.method === 'Page.loadEventFired') done(true); };
  events.push(f);
  await send('Page.navigate', { url: uri });
  const ok = await Promise.race([loaded, sleep(45000).then(() => false)]);
  events.splice(events.indexOf(f), 1);
  if (!ok) { console.log(`BENCH\t${uri}\t{"timeout":true}`); continue; }
  await sleep(1000);
  const r = await send('Runtime.evaluate', { expression: METRICS, returnByValue: true });
  console.log(`BENCH\t${uri}\t${r.result.value}`);
}
console.log('BENCH\tdone');
ws.close();
chrome.kill();
await sleep(500);
rmSync(profile, { recursive: true, force: true });
