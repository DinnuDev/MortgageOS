// Drives the installed app through its own window with tauri-driver: set up, work, close, reopen, unlock.
// Needs: tauri-driver running on port 4444, APP=/usr/bin/mortgageos, and an empty XDG_DATA_HOME for both.
const fs = require('fs'), path = require('path');
const DRIVER = process.env.DRIVER || 'http://127.0.0.1:4444', APP = process.env.APP || '/usr/bin/mortgageos';
const DATA = path.join(process.env.XDG_DATA_HOME, 'com.mortgageos.desktop');
let sid, bad = 0;
const check = (name, ok, extra = '') => { if (!ok) bad++; console.log(ok ? 'ok  ' : 'FAIL', name, extra); };
const wd = async (method, url, body) => {
  const r = await (await fetch(DRIVER + url, { method, headers: { 'content-type': 'application/json' }, body: body && JSON.stringify(body) })).json();
  if (r.value?.error) throw new Error(r.value.message || r.value.error);
  return r.value;
};
const js = (script, ...args) => wd('POST', `/session/${sid}/execute/sync`, { script, args });
const wait = async (expr, ms = 20000) => {
  for (const end = Date.now() + ms; Date.now() < end; await new Promise(r => setTimeout(r, 60))) if (await js('return !!(' + expr + ')')) return;
  throw new Error('timed out waiting for ' + expr);
};
const open = async () => { sid = (await wd('POST', '/session', { capabilities: { alwaysMatch: { 'tauri:options': { application: APP } } } })).sessionId; await wait("document.querySelector('main h1')"); };
const close = () => wd('DELETE', '/session/' + sid);
const el = async css => Object.values(await wd('POST', `/session/${sid}/element`, { using: 'css selector', value: css }))[0];
const type = async (css, text) => wd('POST', `/session/${sid}/element/${await el(css)}/value`, { text });
const click = async css => wd('POST', `/session/${sid}/element/${await el(css)}/click`, {});
const shot = async file => process.env.SHOTS && fs.writeFileSync(path.join(process.env.SHOTS, file), await wd('GET', `/session/${sid}/screenshot`), 'base64');
const PASS = 'installed test passphrase';
(async () => {
  await open();
  check('first start asks to set up', (await js("return document.querySelector('main h1').textContent")).startsWith('Set up'));
  if (process.env.START === 'clean') { await click('#g-c'); await type('#f-operator', 'Pat Demo'); }
  await type('#f-passphrase', PASS); await type('#f-again', PASS); await click('#gate-go');
  await wait("document.querySelector('#app') && !working");
  if (process.env.START === 'clean') {
    const got = await js("return [S.loans.length, S.tenants.length, me().name, document.querySelector('main h1').textContent, document.querySelector('main').innerText.slice(0, 160)]");
    check('empty workspace opens for its operator', got[0] === 0 && got[1] === 0 && got[2] === 'Pat Demo', JSON.stringify(got));
    await shot('installed-clean.png'); await close(); process.exit(bad ? 1 : 0);
  }
  check('sample workspace opens', await js('return S.loans.length > 0'));
  await js("window.__errs=[]; addEventListener('error', e => __errs.push(e.message)); addEventListener('unhandledrejection', e => __errs.push(String(e.reason))); addEventListener('securitypolicyviolation', e => __errs.push('CSP ' + e.violatedDirective + ' ' + e.blockedURI))");
  await js(`window.__done=0;(async()=>{window.__bad=[];
    const who={home:'u-proc',originate:'u-lo',process:'u-uw',close:'u-close',service:'u-serv',insight:'u-comp',admin:'u-admin',platform:'u-op'};
    const v=NAV.flatMap(a=>a.p.map(x=>[who[a.k],x[0]])).concat(LTABS.flatMap(x=>x[2]).map(t=>['u-uw','loan-AF1042-'+t[0]]));
    for(const[u,r]of v){if(S.actor!==u)await core('actAs',{id:u});location.hash=r;render();await new Promise(r=>setTimeout(r,20));
      const m=document.querySelector('main');if(!m.querySelector('h1')||m.scrollWidth>m.clientWidth+1||/undefined|NaN|\\[object/.test(m.innerText))__bad.push(u+' '+r)}
    window.__done=v.length})()`);
  await wait('window.__done', 60000);
  const pages = await js('return [__done, __bad, __errs]');
  check(`${pages[0]} pages draw without errors`, !pages[1].length && !pages[2].length, JSON.stringify(pages.slice(1)).slice(0, 600));
  await js("window.__o=null;window.__TAURI_INTERNALS__.invoke('plugin:opener|open_url',{url:'https://example.com/'}).then(()=>{window.__o='opened'},e=>{window.__o=String(e)})");
  await wait('window.__o'); check('links outside the rule sources are refused', /not allowed|forbidden/i.test(await js('return __o')), await js('return __o'));
  await js("window.__w=0;core('actAs',{id:'u-proc'}).then(()=>run('note',{id:'AF1042',x:'Kept after restart'})).then(e=>{window.__w=e||'saved';location.hash='loan-AF1042-overview'})");
  await wait('window.__w'); check('a note saves', await js('return __w') === 'saved', await js('return __w'));
  await new Promise(r => setTimeout(r, 400)); await shot('installed-loan.png');
  await close();

  const files = fs.readdirSync(DATA).filter(f => /db|vault/.test(f)), raw = Buffer.concat(files.map(f => fs.readFileSync(path.join(DATA, f))));
  check('files on disk are encrypted', files.length >= 2 && !raw.includes('SQLite format 3') && !raw.includes('Avery') && !raw.includes('Kept after restart'), files.join(', '));

  await open();
  check('a restart starts locked', await js("return S===null && document.querySelector('main h1').textContent.includes('locked')"));
  await type('#f-passphrase', 'wrong passphrase'); await click('#gate-go'); await wait("document.querySelector('.err')?.textContent");
  check('a wrong passphrase is refused', await js('return S===null'), await js("return document.querySelector('.err').textContent"));
  await js("document.querySelector('#f-passphrase').value=''"); await type('#f-passphrase', PASS); await click('#gate-go');
  await wait("document.querySelector('#app') && !working");
  await js("window.__v=null;core('actAs',{id:'u-proc'}).then(()=>core('openRecord',{kind:'loan',id:'AF1042'})).then(()=>{window.__v=JSON.stringify(S).includes('Kept after restart')?'yes':'no'})");
  await wait('window.__v'); check('the note is still there', await js('return __v') === 'yes');
  await js("window.__a=null;core('actAs',{id:'u-comp'}).then(()=>core('verifyAudit')).then(r=>{window.__a=JSON.stringify([r.ok,r.toast,r.value])})");
  await wait('window.__a'); check('the audit trail checks out', JSON.parse(await js('return __a'))[0], await js('return __a'));
  await shot('installed-home.png'); await close();
  console.log(bad ? bad + ' problems' : 'installed app passed'); process.exit(bad ? 1 : 0);
})().catch(async e => { console.log('STOPPED', e.message); await shot('installed-fail.png').catch(() => {}); await close().catch(() => {}); process.exit(1); });
