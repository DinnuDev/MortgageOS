/* ---------- Core: safe templates, formatting, dates, state, rendering ---------- */
class Raw{constructor(s){this.s=s}toString(){return this.s}}
const raw=s=>new Raw(s);
const esc=s=>String(s).replace(/[&<>"']/g,c=>({'&':'&amp;','<':'&lt;','>':'&gt;','"':'&quot;',"'":'&#39;'}[c]));
const out=v=>v==null||v===false||v===true?'':v instanceof Raw?v.s:Array.isArray(v)?v.map(out).join(''):esc(v);
/** Tagged template. Every interpolated value is escaped unless it is itself markup. */
const h=(s,...v)=>raw(s.reduce((a,x,i)=>a+x+(i<v.length?out(v[i]):''),''));
const J=o=>JSON.stringify(o||{});

// Money is always integer cents.
const usd=c=>{const n=Math.abs(c),w=Math.floor(n/100),r=n%100;return(c<0?'−$':'$')+w.toLocaleString('en-US')+'.'+String(r).padStart(2,'0')};
const usd0=c=>(c<0?'−$':'$')+Math.round(Math.abs(c)/100).toLocaleString('en-US');
const usdk=c=>c>=1e8?'$'+(c/1e8).toFixed(2)+'M':'$'+Math.round(c/1e5)+'k';
const cents=s=>{const m=String(s??'').replace(/[$,\s]/g,'');if(!/^-?\d*(\.\d{0,2})?$/.test(m)||m===''||m==='-'||m==='.')return NaN;const neg=m[0]==='-',[a,b='']=m.replace('-','').split('.');return(neg?-1:1)*(Number(a||0)*100+Number(b.padEnd(2,'0')))};
const pct=(x,d=2)=>Number.isFinite(x)?x.toFixed(d)+'%':'—';
const low=s=>/^W-2/.test(s)?s:s[0].toLowerCase()+s.slice(1);
const plural=(n,w,p)=>`${n} ${n===1?w:p||w+'s'}`;

// Dates are local calendar days stored as YYYY-MM-DD. The demo clock can be moved forward.
const iso=d=>d.getFullYear()+'-'+String(d.getMonth()+1).padStart(2,'0')+'-'+String(d.getDate()).padStart(2,'0');
const pd=s=>{const[a,b,c]=s.slice(0,10).split('-').map(Number);return new Date(a,b-1,c)};
const add=(s,n)=>{const d=pd(s);d.setDate(d.getDate()+n);return iso(d)};
const diff=(a,b)=>Math.round((pd(b)-pd(a))/864e5);

const fd=s=>s?pd(s).toLocaleDateString('en-US',{month:'short',day:'numeric',year:pd(s).getFullYear()===pd(today()).getFullYear()?undefined:'numeric'}):'—';
const fdl=s=>s?pd(s).toLocaleDateString('en-US',{weekday:'short',month:'short',day:'numeric',year:'numeric'}):'—';

const ft=s=>s?fd(s)+(s.length>10?', '+new Date('2000-01-01T'+s.slice(11)).toLocaleTimeString('en-US',{hour:'numeric',minute:'2-digit'}):''):'—';
const due=s=>{const n=diff(today(),s);return n<0?st('bad',plural(-n,'day')+' late'):n===0?st('act','Due today'):n===1?'Tomorrow':fd(s)};

                                     // the whole persisted demo state

const ui={open:false,modal:null,tbl:{},tour:false,doc:{},wiz:{},calc:{},pay:null,draft:null,last:null};
const A={},F={},L={},P={},M={},LT={};          // actions, forms, live inputs, pages, modals, loan tabs

const uname=id=>user(id)?.name||id||'Unassigned';

/* ----- roles and permissions ----- */
const ROLES={
 operator:{n:'Platform operator',areas:['platform'],can:['platform']},
 admin:{n:'Tenant administrator',areas:['home','originate','process','close','service','insight','admin'],can:['admin','loan.create']},
 lo:{n:'Loan officer',areas:['home','originate','process','close'],can:['loan.create','loan.edit','lock','doc','disclose','advance','order']},
 processor:{n:'Processor',areas:['home','originate','process','close'],can:['loan.create','loan.edit','doc','order','cond.submit','hold.place','advance']},
 underwriter:{n:'Underwriter',areas:['home','originate','process','close'],can:['doc','decide','cond.submit','cond.clear','hold.place','advance','order']},
 compliance:{n:'Compliance and legal',areas:['home','originate','process','close','service','insight'],can:['hold.place','hold.release','legal','disclose','rule','complaint','fraud']},
 closer:{n:'Closer',areas:['home','process','close'],can:['closing','callback','cond.submit','advance','record','disclose','hold.place']},
 funder:{n:'Funding manager',areas:['home','originate','close','insight'],can:['fund','lock.confirm','record','deliver','advance','hold.place']},
 servicing:{n:'Servicing specialist',areas:['home','service'],can:['pay','escrow','lossmit','complaint','hold.place']},
 borrower:{n:'Borrower',areas:[],can:['borrower']},partner:{n:'Title agent',areas:[],can:['partner']}};
const PERMS={'loan.create':'Create applications','loan.edit':'Edit loan data',doc:'Review documents',order:'Order verifications and services',lock:'Request and extend locks','lock.confirm':'Confirm rate locks',disclose:'Send disclosures',advance:'Move a loan to the next stage','cond.submit':'Submit condition evidence','cond.clear':'Clear and waive conditions',decide:'Make underwriting decisions','hold.place':'Place holds','hold.release':'Release holds',legal:'Resolve legal matches',fraud:'Resolve fraud alerts',closing:'Run closing',callback:'Record wire callback',fund:'Authorize funding',record:'Submit and confirm recording',deliver:'Deliver to investors',pay:'Post and reverse payments',escrow:'Disburse and analyze escrow',lossmit:'Work loss mitigation cases',complaint:'Handle complaints and requests',rule:'Approve compliance rules',admin:'Administer the tenant'};

/* ----- small components ----- */
const IC={home:'M3 11 12 4l9 7M5 10v10h14V10M10 20v-6h4v6',originate:'M5 3h10l4 4v14H5zM15 3v4h4M8 12h8M8 16h5',process:'M4 5h16M4 12h10M4 19h7M17 15l2 2 3-4',close:'M4 20h16M6 16l9-9 3 3-9 9H6zM13 9l3 3',service:'M4 7h16v11H4zM4 11h16M8 15h3',insight:'M5 20V10M12 20V4M19 20v-7',admin:'M4 7h10M18 7h2M4 17h2M10 17h10M16 5v4M8 15v4',platform:'M4 4h7v7H4zM13 4h7v7h-7zM4 13h7v7H4zM13 13h7v7h-7z',search:'M11 4a7 7 0 1 0 0 14 7 7 0 0 0 0-14zM16 16l5 5',bell:'M6 17V11a6 6 0 0 1 12 0v6l2 2H4zM10 21h4',menu:'M4 7h16M4 12h16M4 17h16',lock:'M6 11h12v9H6zM9 11V8a3 3 0 0 1 6 0v3',x:'M6 6l12 12M18 6 6 18',theme:'M12 4a8 8 0 1 0 0 16zM12 4a8 8 0 0 1 0 16'};
const ic=k=>raw(`<svg class="i" viewBox="0 0 24 24" aria-hidden="true"><path d="${IC[k]}"/></svg>`);
const st=(k,t)=>h`<span class="st ${k}">${t}</span>`;
const tick=k=>h`<span class="tick ${k===true?'on':k||''}"></span>`;
function btn(label,act,p,o={}){
 if(o.need&&!can(o.need))return h`<button type="button" class="b no ${o.s?'s':''}" data-act="needRole" data-p="${J({need:o.need})}">${ic('lock')}${label}</button>`;
 return h`<button type="button" class="b ${o.k||''} ${o.s?'s':''}" data-act="${act}" data-p="${J(p)}" ${o.off?raw('disabled'):''} ${o.id?h`id="${o.id}"`:''}>${label}</button>`}
const link=(label,href,k='')=>h`<a class="b ${k}" href="#${href}">${label}</a>`;
const page=(title,sub,acts,...body)=>h`<div class="wrap"><div class="head"><div><h1>${title}</h1>${sub&&h`<p>${sub}</p>`}</div>${acts&&h`<div class="acts">${acts}</div>`}</div>${body}</div>`;
const sec=(title,body,o={})=>h`<section class="x ${o.c||''}"><header><h2>${title}</h2>${o.acts&&h`<div class="acts">${o.acts}</div>`}${o.note&&h`<p>${o.note}</p>`}</header>${body}</section>`;
const kv=rows=>h`<dl class="kv">${rows.filter(Boolean).map(([k,v])=>h`<dt>${k}</dt><dd>${v===''||v==null?'—':v}</dd>`)}</dl>`;
const figs=rows=>h`<dl class="figs">${rows.map(([k,v,s,hi])=>h`<div><dt>${k}</dt><dd class="${hi?'hi':''}">${v}</dd>${s&&h`<small>${s}</small>`}</div>`)}</dl>`;
const empty=(t,p,a)=>h`<div class="empty"><h3>${t}</h3><p>${p}</p>${a&&h`<div class="acts">${a}</div>`}</div>`;
const note=(b,body,acts,k='')=>h`<div class="note ${k}"><div><b>${b}</b>${body&&h`<div class="small">${body}</div>`}</div>${acts&&h`<div class="acts">${acts}</div>`}</div>`;
const field=(label,name,o={})=>{const id='f-'+name,v=o.v??'';const at=h`id="${id}" name="${name}" ${o.req?raw('required'):''} ${o.live?h`data-live="${o.live}" data-p="${J(o.p)}"`:''}`;
 const c=o.opts?h`<select ${at}>${o.opts.map(x=>{const[a,b]=Array.isArray(x)?x:[x,x];return h`<option value="${a}" ${String(a)===String(v)?raw('selected'):''}>${b}</option>`})}</select>`:o.area?h`<textarea ${at} placeholder="${o.ph||''}">${v}</textarea>`:h`<input ${at} type="${o.type||'text'}" value="${v}" placeholder="${o.ph||''}" autocomplete="off" ${o.mode?h`inputmode="${o.mode}"`:''} ${o.min!=null?h`min="${o.min}"`:''} ${o.max!=null?h`max="${o.max}"`:''} ${o.step?h`step="${o.step}"`:''}>`;
 return h`<label class="f ${o.w?'w':''}"><span>${label}</span>${c}${o.hint&&h`<small>${o.hint}</small>`}</label>`};
const check=(label,name,o={})=>h`<label class="c"><input type="checkbox" id="f-${name}" name="${name}" value="${o.value||'1'}" ${o.v?raw('checked'):''} ${o.live?h`data-live="${o.live}" data-p="${J(o.p)}"`:''}><span>${label}${o.hint&&h`<small>${o.hint}</small>`}</span></label>`;
const bars=(rows,f=x=>x)=>{const mx=Math.max(1,...rows.map(r=>r[1]));return h`<div>${rows.map(([l,v,hi,t])=>h`<div class="bar ${hi?'hi':''}" title="${l}: ${f(v)}"><span>${l}</span><i><u style="width:${(v/mx*100).toFixed(1)}%"></u></i><span>${t||f(v)}</span></div>`)}</div>`};
const steps=(names,i,act)=>h`<ol class="steps">${names.map((n,k)=>h`<li class="${k<i?'done':k===i?'on':''}" ${k===i?raw('aria-current="step"'):''}>${act?h`<button type="button" data-act="${act}" data-p="${J({i:k})}">${n}</button>`:n}</li>`)}</ol>`;
const tline=(rows,none='Nothing recorded yet.')=>rows.length?h`<ul class="tl">${rows.map(r=>h`<li><time>${r[0]}</time><div>${r[1]}${r[2]&&h`<small>${r[2]}</small>`}</div></li>`)}</ul>`:h`<p class="mute">${none}</p>`;

/** Searchable, filterable, sortable table. cols: {h,f,v?,n?} */
function list(key,o){const s=ui.tbl[key]??={q:'',f:0,s:null,d:1,n:40};let rows=o.rows;
 if(o.filters)rows=rows.filter(o.filters[s.f]?.[1]||(()=>true));
 if(s.q&&o.text)rows=rows.filter(r=>o.text(r).toLowerCase().includes(s.q.toLowerCase()));
 if(s.s!=null){const c=o.cols[s.s],g=c.v||(r=>out(c.f(r)).replace(/<[^>]+>/g,''));rows=[...rows].sort((a,b)=>{const x=g(a),y=g(b);return(x>y?1:x<y?-1:0)*s.d})}
 const all=rows.length;rows=rows.slice(0,s.n);
 return h`${(o.text||o.filters)&&o.rows.length>0&&h`<div class="tools">${o.text&&h`<input id="q-${key}" type="search" value="${s.q}" placeholder="${o.ph||'Search this list'}" aria-label="Search this list" data-live="tq" data-p="${J({key})}">`}${o.filters&&h`<div class="chips">${o.filters.map((x,i)=>h`<button type="button" class="chip ${s.f===i?'on':''}" aria-pressed="${s.f===i?'true':'false'}" data-act="tf" data-p="${J({key,i})}">${x[0]} ${o.rows.filter(x[1]).length}</button>`)}</div>`}</div>`}
 ${rows.length?h`<div class="scroll"><table class="stack"><thead><tr>${o.cols.map((c,i)=>h`<th class="${c.n?'n':''}" ${s.s===i?h`aria-sort="${s.d>0?'ascending':'descending'}"`:''}>${c.h?h`<button data-act="ts" data-p="${J({key,i})}">${c.h}${s.s===i?(s.d>0?' ↑':' ↓'):''}</button>`:''}</th>`)}</tr></thead><tbody>${rows.map(r=>h`<tr ${o.href?h`class="go" data-go="${o.href(r)}"`:''}>${o.cols.map((c,i)=>h`<td class="${c.n?'n':''}" data-l="${c.h}">${i===0&&o.href?h`<a href="#${o.href(r)}"><b>${c.f(r)}</b></a>`:h`<span>${c.f(r)}</span>`}${c.sub&&h`<small>${c.sub(r)}</small>`}</td>`)}</tr>`)}</tbody></table></div>${all>rows.length&&h`<div>${btn('Show more','tn',{key},{s:1})} <span class="mute">${rows.length} of ${all}</span></div>`}`:o.rows.length?h`<p class="mute">Nothing matches. Clear the search or choose another filter.</p>`:o.empty||h`<p class="mute">Nothing here yet.</p>`}`}
A.tf=p=>{Object.assign(ui.tbl[p.key],{f:p.i,n:40})};A.ts=p=>{const s=ui.tbl[p.key];s.d=s.s===p.i?-s.d:1;s.s=p.i};A.tn=p=>{ui.tbl[p.key].n+=80};L.tq=(v,p)=>{ui.tbl[p.key].q=v};

/* ----- rendering ----- */
const $=s=>document.querySelector(s);
let route=[];
function parse(){const x=(location.hash.slice(1)||'').split('-');route=x[0]?x:[homeOf()]}
const homeOf=()=>({operator:'tenants',borrower:'portal',partner:'partner'}[me().role]||(T().status==='active'?'dashboard':'readiness'));
let toastT;
function toast(text,act){const t=$('#toast');t.innerHTML=h`<span>${text}</span>${act||''}`.s;try{if(t.matches(':popover-open'))t.hidePopover();t.showPopover()}catch{}clearTimeout(toastT);toastT=setTimeout(()=>{try{t.hidePopover()}catch{}},act?8000:4200)}

/** A simulated provider reply. Survives reload: anything still pending is completed at boot. */

/** Text someone typed but hasn't sent yet survives a redraw caused by something else. */
const slot=e=>{const f=e.closest('form');return f&&e.name&&!e.dataset.live&&!e.readOnly?[f.dataset.form,f.dataset.p||'',e.name,e.type==='radio'||e.type==='checkbox'?e.value:''].join('|'):null};
const typed=()=>{const m=new Map();for(const e of document.querySelectorAll('#root form :is(input,textarea,select),#modal form :is(input,textarea,select)')){const k=slot(e);if(!k||e.type==='file')continue;if(e.type==='checkbox'||e.type==='radio'){if(e.checked!==e.defaultChecked)m.set(k,e.checked)}else if(e.tagName==='SELECT'){if(![...e.options].some(o=>o.defaultSelected&&o.selected)&&e.selectedIndex>0||[...e.options].some(o=>o.defaultSelected&&!o.selected))m.set(k,e.value)}else if(e.value!==e.defaultValue)m.set(k,e.value)}return m};
let sent=null;                                  // the form whose command just succeeded
function render(){
 if(!S||gate){if(!document.querySelector('.lock')||document.querySelector('.lock').dataset.g!==gate){const d=$('#modal');if(d.open)d.close();d.innerHTML='';if($('#pal').open)$('#pal').close();$('#root').innerHTML=gateScreen().s;$('.lock').dataset.g=gate;document.title='MortgageOS';$('.lock input[type=password]')?.focus()}return}
 const ae=document.activeElement,fid=ae?.id,sel=ae&&'selectionStart'in ae?[ae.selectionStart,ae.selectionEnd]:null,mainTop=$('main')?.scrollTop||0,old=$('#root').dataset.r;
 const key=route.join('-')+S.actor,keep=old===key?typed():new Map();if(sent){for(const k of[...keep.keys()])if(k.startsWith(sent+'|'))keep.delete(k);sent=null}
 $('#root').innerHTML=shell().s;
 $('#root').dataset.r=key;const m=$('main');if(m)m.scrollTop=old===key?mainTop:0;
 const d=$('#modal');if(ui.modal){d.innerHTML=h`<div class="in">${M[ui.modal.v](ui.modal.p||{})}</div>`.s;d.className=ui.modal.wide?'wide':'';if(!d.open)d.showModal()}else if(d.open){d.close();d.innerHTML=''}
 if(keep.size)for(const e of document.querySelectorAll('#root form :is(input,textarea,select),#modal form :is(input,textarea,select)')){const k=slot(e);if(k&&keep.has(k)){const v=keep.get(k);if(typeof v==='boolean')e.checked=v;else e.value=v}}
 if(fid){const e=document.getElementById(fid);if(e&&e!==document.activeElement){e.focus({preventScroll:true});if(sel&&sel[0]!=null)try{e.setSelectionRange(...sel)}catch{}}}
 document.title=(m?.querySelector('h1')?.textContent?m.querySelector('h1').textContent+' · ':'')+'MortgageOS';
 drawCharts()}
const modal=(v,p={},wide)=>{ui.modal={v,p,wide}};
const mhead=(t,s)=>h`<div class="mh"><div><h2>${t}</h2>${s&&h`<p>${s}</p>`}</div><button type="button" class="ib" data-act="closeModal" aria-label="Close">${ic('x')}</button></div>`;
A.closeModal=()=>{ui.modal=null};
/** Consequential commands ask for a reason, which goes into the audit trail. */
const ask=(title,text,act,p,label,o={})=>({title,text,act,p,label,...o});
A.ask=p=>modal('ask',p);
M.ask=p=>h`${mhead(p.title,p.text)}<form data-form="ask" data-p="${J(p)}" class="g">${field(p.reasonLabel||'Reason','reason',{area:1,req:1,w:1,hint:'Saved with the audit event.'})}<div class="err"></div><div class="acts"><button class="b ${p.danger?'d':'p'}">${p.label}</button>${btn('Cancel','closeModal')}</div></form>`;

const askBtn=(label,a,o={})=>btn(label,'ask',a,o);

const fail=(where,text)=>{const x=where?.querySelector?.('.err');if(x)x.textContent=text;else if(text)toast(text)};
document.addEventListener('click',async e=>{const b=e.target.closest('[data-act]');if(b){if(b.tagName==='A')return;e.preventDefault();if(working&&!A[b.dataset.act])return;const k=b.dataset.act,p=JSON.parse(b.dataset.p||'{}');if(!A[k]&&!COMMANDS.has(k))return console.error('No action',k);
  const r=await(A[k]?A[k](p,b):run(k,p,()=>AFTER[k]?.(p)));if(typeof r==='string'&&r)toast(r);render();return}
 const tr=e.target.closest('tr[data-go]');if(tr&&!e.target.closest('a,button,input,select')){location.hash=tr.dataset.go;return}
 if(e.target.closest('.sub a')){ui.open=false;$('#app')?.classList.remove('open')}});
document.addEventListener('submit',async e=>{e.preventDefault();const f=e.target,n=f.dataset.form;if(f.dataset.busy)return;const fd2=new FormData(f),d=Object.fromEntries(fd2);for(const k of new Set(fd2.keys()))if(f.querySelectorAll(`input[type=checkbox][name="${k}"]`).length>1)d[k]=fd2.getAll(k);const p=JSON.parse(f.dataset.p||'{}');
 f.dataset.busy=1;const r=await(F[n]?F[n](d,p,f):run(n,{...d,...p},()=>AFTER[n]?.(p)));delete f.dataset.busy;if(typeof r==='string'){fail(f,r);return}sent=[n,f.dataset.p||''].join('|');render()});
document.addEventListener('input',async e=>{const x=e.target;if(x.dataset.live){const k=x.dataset.live,v=x.type==='checkbox'?x.checked:x.value,p=JSON.parse(x.dataset.p||'{}');const r=await(L[k]?L[k](v,p,x):run(k,{...p,v}));if(typeof r==='string'&&r)toast(r);render()}});
document.addEventListener('change',async e=>{const x=e.target;if(x.dataset.file){const r=await L[x.dataset.file]([...x.files],JSON.parse(x.dataset.p||'{}'));if(typeof r==='string'&&r)toast(r);render()}});
