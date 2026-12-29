/* ---------- Talks to the Rust core: commands in, one snapshot out. The core decides; this file only carries messages. ---------- */
const send=(op,args={})=>window.__TAURI__?window.__TAURI__.core.invoke('call',{op,args}):fetch('/invoke',{method:'POST',headers:{'content-type':'application/json'},body:JSON.stringify({op,args})}).then(r=>r.json());
const COMMANDS=new Set(['taskDone', 'take', 'newTask', 'readAll', 'newLead', 'prequal', 'leadLog', 'submitApp', 'advance', 'withdraw', 'hold', 'release', 'note', 'exported', 'msg', 'consent', 'app', 'inc', 'incUse', 'incAdd', 'debtO', 'lockReq', 'lockOk', 'lockExt', 'docReq', 'ingest', 'resolve', 'fedit', 'confAll', 'retype', 'order', 'manual', 'accept', 'apOrder', 'apRecv', 'apOk', 'rov', 'chk', 'chkRes', 'tOrder', 'tRecv', 'tReq', 'tAsk', 'tClear', 'tAdd', 'bkSearch', 'frHold', 'frClose', 'case', 'caseHold', 'caseSet', 'caseEv', 'aus', 'dec', 'cSub', 'cClr', 'cBack', 'cWaive', 'cAdd', 'disc', 'discRecv', 'itp', 'noRe', 'adv', 'clo', 'sign', 'cash', 'cb', 'fapp', 'ffund', 'recS', 'rec', 'trail', 'qc', 'dlv', 'dlp', 'board', 'pay', 'rev', 'adj', 'aNote', 'early', 'settle', 'disb', 'escNew', 'lmNew', 'lmDoc', 'lmLet', 'lmOffer', 'lmEnd', 'poc', 'trust', 'bkEnd', 'mil', 'fcGo', 'cr', 'crCls', 'crAck', 'crResp', 'crExt', 'quoteS', 'payGo', 'rel', 'pDisc', 'pItp', 'pUp', 'agent', 'tNext', 'org', 'br', 'inv', 'uAcc', 'uOff', 'urole', 'rperm', 'roleD', 'prod', 'rEd', 'rOk', 'rNo', 'rAll', 'stepDone', 'sendBack', 'lateRun', 'askOk', 'askNo', 'uRole', 'uEdit', 'uLic', 'uLicX', 'uAway', 'uMove', 'uImport', 'uReview', 'cRole', 'cRoleX', 'fNew', 'fDrop', 'fStage', 'fStageX', 'fStep', 'fStepX', 'fMove', 'fBuilt', 'fSend', 'fBack', 'fOk', 'prodPut', 'prodX', 'dReq', 'par', 'pFee', 'pAdj', 'pCond', 'pPick', 'parX', 'tplOk', 'tpl', 'hol', 'holX', 'hookX', 'secu', 'ret', 'expR', 'offR', 'connNew', 'cTest', 'cAct', 'cOff', 'cDel', 'rot', 'gOk', 'gNo', 'gEnd', 'tNew', 'tSub', 'tProv', 'tLive', 'tSt', 'tmod', 'g', 'inR', 'inc2', 'isoRun']);
let chain=Promise.resolve(),jobT=null,working=0;
/** One request at a time, in order, so a screen never acts on a snapshot older than its last command. */
const ask1=(op,args)=>{const r=chain.then(()=>send(op,args));chain=r.catch(()=>{});return r};
async function core(op,args){working++;document.documentElement.toggleAttribute('data-busy',true);let r;
 try{r=await ask1(op,args)}catch(e){r={ok:false,error:'The app core did not answer. Close and open MortgageOS again.'};console.error(e)}
 if(!--working)document.documentElement.toggleAttribute('data-busy',false);
 if(r.locked){S=null;gate='locked';ui.modal=null;ui.wiz={};ui.draft=null;ui.pay=null;ui.last=null;pvs.clear();render();return r}
 if(r.snapshot){S=r.snapshot;gate='';pvs.clear();watchJobs()}
 return r}
function watchJobs(){clearTimeout(jobT);if(S?.jobs>0)jobT=setTimeout(async()=>{const r=await core('runJobs');if(!S)return;for(const k in ui.doc)delete ui.doc[k].up;if(r.value?.toast)toast(r.value.toast);render()},1000)}
/** Run a command. Returns an error message, or nothing when it worked. */
async function run(name,args,after){const r=await core('execute',{name,args});if(!r.ok){if(r.locked)return;if(r.need){needRole(r.need);return''}return r.error}
 ui.modal=null;after?.(r);if(r.toast)toast(r.toast,name==='pay'&&can('pay')?h`<a class="b s" href="#acct-${args.acct}-ledger">Open ledger</a>`:'');
 if(r.go&&location.hash!=='#'+r.go)location.hash=r.go;}
/** Figures for something not submitted yet. Returns the last known answer and draws again when a new one arrives. */
const pvs=new Map();const pvLast={};
function pv(kind,args,slot=kind){const k=JSON.stringify([kind,args]);if(pvs.has(k)){const v=pvs.get(k);if(v)pvLast[slot]=v;return v||pvLast[slot]||null}
 pvs.set(k,null);clearTimeout(pv[slot]);pv[slot]=setTimeout(async()=>{const r=await ask1('preview',{kind,args}).catch(()=>null);if(r?.ok&&pvs.has(k)){pvs.set(k,r.value);render()}},60);return pvLast[slot]||null}
function needRole(need){const u=S.personas.find(x=>x.perms.includes(need));toast(h`${ROLES[me().role].n} can’t do this. It needs “${PERMS[need]||need}”.`,u?btn('Act as '+u.name.split(' ')[0],'as',{id:u.id,stay:1}):'')}
A.needRole=p=>needRole(p.need);

A.as=async p=>{const same=S.personas.find(x=>x.id===p.id)?.t===me().t,r=await core('actAs',{id:p.id});if(!r.ok)return toast(r.error);ui.modal=null;ui.open=false;ui.doc={};if(!(p.stay&&same)||['borrower','partner'].includes(me().role)){const x=homeOf();if(location.hash!=='#'+x)location.hash=x}};
A.reset=async()=>{const r=await core('reset');if(!r.ok)return toast(r.error);Object.assign(ui,{modal:null,tbl:{},doc:{},pay:null,last:null,draft:null});location.hash=homeOf()};
A.clock=p=>core('clock',{days:p.n});
A.clockTo=async p=>{const n=diff(today(),p.d);if(n>0)await core('clock',{days:n});toast('Sample date is now '+fdl(today())+'.')};
A.lock=async()=>{await send('lock');S=null;gate='locked';ui.modal=null;ui.wiz={};ui.draft=null;ui.pay=null;ui.last=null;pvs.clear()};
A.theme=()=>{const t=document.documentElement.dataset.theme,dark=t?t==='dark':matchMedia('(prefers-color-scheme:dark)').matches;setTheme(dark?'light':'dark')};
const setTheme=t=>{if(!t)return;document.documentElement.dataset.theme=t;try{localStorage.setItem('mos-theme',t)}catch{}};
try{setTheme(localStorage.getItem('mos-theme'))}catch{}

/* ----- commands that gather something from the screen first ----- */
A.newTask=()=>modal('newTask');A.newLead=()=>modal('newLead');A.inv=()=>modal('inv');A.tNew=()=>modal('tNew');A.rEd=p=>modal('rEd',p);A.trust=p=>modal('trust',p);
A.lockReq=p=>run('lockReq',{...p,...(ui.calc[p.id]||{days:30,pts:0})});
const ingest=(id,types,names)=>run('ingest',{id,types,names},()=>{(ui.doc[id]??={}).up=plural(types.length,'document')});
A.sample=p=>{const m=K0(Lg(p.id)).missing;return ingest(p.id,m.length?m:['Pay stub'],[])};
L.up=(files,p)=>{if(!files.length)return;const g=n=>{n=n.toLowerCase();return/w-?2/.test(n)?'W-2':/pay|stub/.test(n)?'Pay stub':/bank|statement/.test(n)?'Bank statement':/contract|purchase/.test(n)?'Purchase contract':/id|licen/.test(n)?'Photo ID':/insur/.test(n)?'Hazard insurance':'Other'};return ingest(p.id,[...files].map(f=>g(f.name)),[...files].map(f=>f.name))};
A.copyExp=p=>{navigator.clipboard?.writeText($('#exptxt').textContent).then(()=>toast('Copied.'),()=>toast('Copy was blocked. Select the text instead.'));return run('exported',{id:String(p.id)})};
L.pay=(v,p)=>{ui.pay[p.n]=v};
F.pay=async()=>{const p=ui.pay;if(!p.acct)return'Choose an account.';const e=await run('pay',p);if(e==null){ui.last={...p};ui.pay={...p,amt:'',key:uid('pay-')}}return e};
A.dup=()=>run('pay',ui.last);
A.quoteS=p=>run('quoteS',p);
F.prod=d=>run('prod',{items:(T().products.length?T().products:PRODUCT_START).map((p,i)=>({on:!!d['on'+i],ltv:d['ltv'+i],dti:d['dti'+i],fico:d['fico'+i],base:d['base'+i]}))});
F.wSec=async(d,p,f)=>{const w=ui.wiz,a={fam:w.f,acct:w.acct,branch:w.branch,scopes:d.scopes||[],exp:d.exp,credential:d.credential};const e=await run('connNew',a);a.credential=d.credential='';if(e==null){f.reset();ui.wiz={}}return e};
F.rot=async(d,p,f)=>{const a={...p,...d},e=await run('rot',a);a.credential=d.credential='';if(e==null)f.reset();return e};
F.ask=(d,p)=>{if(d.reason.trim().length<4)return'Give a short reason.';const a={...p.p,reason:d.reason.trim()};return A[p.act]?A[p.act](a):run(p.act,a)};
/** After these, the open document moves on to its next field. */
const AFTER={resolve:p=>{ui.doc[p.l]={d:p.d}},fedit:p=>{ui.doc[p.l]={d:p.d}},confAll:p=>{ui.doc[p.l]={}}};

/* ----- first run and unlocking ----- */
let gate='start',appVersion='';
const KEEP=h`<p class="small mute">Uninstalling MortgageOS can delete this workspace. To keep it, close the app and copy its data folder, <b>com.mortgageos.desktop</b>, somewhere safe first.</p>`;
const gateScreen=()=>{const f={new:()=>h`<h1>Set up MortgageOS</h1><p>Your workspace is one encrypted file on this computer. Only this passphrase opens it, and it can’t be recovered if you lose it.</p><form class="g" data-form="gNew"><fieldset class="w"><legend>Start with</legend><label class="c"><input type="radio" name="start" id="g-s" value="sample" checked><span>Sample lenders<small>Made-up loans, people and accounts to explore</small></span></label><label class="c"><input type="radio" name="start" id="g-c" value="clean"><span>An empty workspace<small>You start as the platform operator and create the first organization</small></span></label></fieldset>${field('Your name','operator',{w:1,hint:'Used for an empty workspace.'})}${field('Passphrase','passphrase',{type:'password',req:1,w:1,hint:'At least 10 characters.'})}${field('Passphrase again','again',{type:'password',req:1,w:1})}<div class="err" role="alert"></div><div class="acts"><button class="b p" id="gate-go">Create workspace</button></div></form><p class="small mute">Don’t enter real borrower data yet. Provider connections are mocks and the rules need your compliance owner’s approval.</p>${KEEP}`,
 locked:()=>h`<h1>MortgageOS is locked</h1><p>Enter your passphrase to open this workspace.</p><form class="g" data-form="gOpen">${field('Passphrase','passphrase',{type:'password',req:1,w:1})}<div class="err" role="alert"></div><div class="acts"><button class="b p" id="gate-go">Unlock</button></div></form>${KEEP}`,
 start:()=>h`<p>Opening</p>`,fail:()=>h`<h1>MortgageOS could not start</h1><p>The app core did not answer. Close and open the app again.</p>`}[gate];return h`<main class="lock"><div>${raw(LOGO.s.replace('<svg','<svg width="56" height="56"'))}${f()}${appVersion&&h`<p class="small mute">Version ${appVersion}</p>`}</div></main>`};
const opening=async(f,op,a)=>{const b=f.querySelector('#gate-go');b.disabled=true;b.textContent=op==='create'?'Creating, this takes a few seconds':'Opening';const r=await core(op,a);a.passphrase='';f.reset();if(!r.ok){b.disabled=false;b.textContent=op==='create'?'Create workspace':'Unlock';if(r.locked){gate='locked'}return r.error}parse();if(!location.hash)location.hash=homeOf();setTimeout(()=>$('main')?.focus())};
F.gNew=(d,p,f)=>d.passphrase!==d.again?'The two passphrases are different.':opening(f,'create',{start:d.start,operator:d.operator,passphrase:d.passphrase});
F.gOpen=(d,p,f)=>opening(f,'unlock',{passphrase:d.passphrase});
