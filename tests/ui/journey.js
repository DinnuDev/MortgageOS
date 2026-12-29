// The whole product in a real browser against the Rust core: new organization, then one loan from application to payoff.
const {chromium}=require(process.env.PLAYWRIGHT||'playwright');const URL=process.env.MOS_URL||'http://127.0.0.1:4870/';
(async()=>{const b=await chromium.launch({executablePath:process.env.CHROME||undefined});const p=await b.newPage({viewport:{width:1360,height:850}});p.setDefaultTimeout(5000);let bad=0;const err=m=>{bad++;console.log('PROBLEM',m)};p.on('pageerror',e=>err(e.message));
await p.goto(URL);await p.waitForSelector('main h1');
const idle=async()=>{await p.waitForTimeout(15);await p.waitForFunction(()=>!working);await p.waitForTimeout(25)};
const J=(fn,a)=>p.evaluate(fn,a);
const as=async(id,h)=>{await J(([i,h])=>A.as({id:i}).then(()=>{render();location.hash=h}),[id,h]);await idle();const who=await J(()=>S.actor);if(who!==id)err('could not act as '+id)};
const jobs=async()=>{await p.waitForFunction(()=>S.jobs===0,null,{timeout:15000});await idle()};
const c=async(t,n=0)=>{const d=await p.$('#modal[open]');await p.locator((d?'#modal ':'main ')+'button:visible',{hasText:t}).nth(n).click();await idle()};
const f=(id,v)=>p.fill('#f-'+id,v);const reason=async(r='Checked the evidence on file')=>{await f('reason',r);await p.locator('#modal form .b').first().click();await idle();if(await p.$('#modal[open]'))err('dialog stayed open: '+await p.textContent('#modal .err').catch(()=>''))};
const step=n=>console.log('ok  ',n);const eq=(n,a,x)=>a===x?step(n):err(`${n}: ${a} instead of ${x}`);
try{
await as('u-op','tenants');await c('Create a tenant');await f('name','Test Harbor Mortgage LLC');await f('an','Ada Admin');await f('ae','ada@example.com');await c('Create tenant');await c('Submit for provisioning');await c('Provision workspace');await jobs();await c('Act as Ada');eq('new organization opens for its administrator',await J(()=>me().name),'Ada Admin');
const T1='testharbormo',adm='u-'+T1;
await as(adm,'organization');await f('nmls','DEMO-9');await f('addr','1 Test');await p.check('#st-TX');await c('Save');
await as(adm,'branches');await c('Add a branch');await f('addr','1 Test');await c('Add branch');
await as(adm,'users');for(const[n,r]of[['Lee Loan','lo'],['Cam Comp','compliance']]){await c('Invite someone');await f('name',n);await f('email',n[0]+'@example.com');await p.selectOption('#f-role',r);await c('Send invitation')}await c('Simulate acceptance');await c('Simulate acceptance');
await as(adm,'products');await c('Save');await as(adm,'readiness');await c('Start integration testing');
await as(adm,'integrations');await c('Connect',0);await c('Continue');await f('acct','d1');await c('Continue');await f('credential','SUPERSECRET99');await c('Save credential');await c('Run test');await jobs();await c('Activate sandbox');
eq('typed credential is gone from the page',await J(()=>(document.documentElement.innerHTML+JSON.stringify([S,ui])+JSON.stringify(localStorage)).includes('SUPERSECRET')),false);
await as(adm,'readiness');await c('Send to compliance');await as(adm,'templates');await c('Mark templates');await as(adm,'security');await c('Save');await as(adm,'retention');await c('Save and confirm');
const who=n=>J(n=>S.personas.find(u=>u.name===n).id,n),comp=await who('Cam Comp'),lo=await who('Lee Loan');await as(comp,'dashboard');await J(()=>run('rAll',{}));await idle();
await as(adm,'readiness');await c('Sign and request');await as('u-op','tenant-'+T1);await c('Approve go-live');eq('organization is live',await J(t=>T(t).status,T1),'active');
await as(lo,'dashboard');step('its first screen: '+await p.textContent('main h1'));
await as('u-op','isolation');await c('Run checks');step(await p.textContent('.note b'));
await as('u-lo','apply');await f('name','Taylor Mocksmith');await f('email','t@example.com');await c('Continue');await f('addr','9 Demo Way');await f('city','Testville');await f('zip','00001');await c('Continue');await f('value','400,000');await f('amount','320000');await f('score','750');await c('Continue');await f('emp','Specimen Co');await f('inc','9,000');await p.waitForTimeout(250);step('live estimate: '+(await p.textContent('aside.plane')).slice(17,75));await c('Continue');await f('ass','130000');await f('card','450');await c('Continue');for(const k of['d1Yes','d2No','d3No'])await p.check('#f-'+k);await c('Continue');await p.check('#f-consent');await c('Submit application');
const id=(await J(()=>location.hash)).split('-')[1];const L=(u,t)=>as(u,'loan-'+id+'-'+t),ln=k=>J(([i,k])=>k.split('.').reduce((o,x)=>o?.[x],get('loans',i)),[id,k]);const adv=async(u,to)=>{await L(u,'overview');await c('Move to');eq('stage',await J(i=>STAGES[get('loans',i).stage],id),to)};
await L('u-lo','disclosures');await c('Send Loan Estimate');await c('Simulate borrower receipt');await c('Record intent');await reason();await adv('u-lo','Processing');
await L('u-proc','documents');await c('Use the sample package');await jobs();step('document impact: '+await p.waitForSelector('.fld.on p.small').then(e=>e.textContent()));await c('Use this');
for(let i=0;i<8;i++){const d=await J(i=>S.docs.find(d=>d.loan===i&&d.fields.some(f=>f.status==='review'))?.id,id);if(!d)break;await J(([i,d])=>{A.docOpen({l:i,d});render()},[id,d]);await c('Confirm all')}
await L('u-proc','verification');for(let i=0;i<6;i++){await p.locator('main button.p:visible',{hasText:/^Order$/}).first().click();await idle()}await jobs();
await L('u-proc','title');await c('Order title');await c('Simulate commitment');await L('u-proc','property');await c('Order appraisal');await c('Simulate report');await adv('u-proc','Underwriting');
await L('u-uw','property');await c('Accept value');await L('u-uw','underwriting');await c('Run underwriting');await f('note','Meets program settings');await c('Record decision');await adv('u-uw','Conditional approval');
await L('u-proc','title');await c('Ask title agent');await as('u-part','partner');await f('ev','Release TEST-1');await c('Send to lender');await L('u-proc','title');await p.locator('main button.p',{hasText:/^Clear$/}).click();await idle();await reason();
await L('u-lo','pricing');await p.waitForTimeout(200);await c('Request this rate');await L('u-fund','pricing');await c('Confirm lock');eq('lock',await ln('lock.status'),'locked');
await L('u-proc','conditions');for(let i=0;i<4;i++){await c('Submit evidence');await reason()}await L('u-uw','conditions');for(let i=0;i<4;i++){await p.locator('main table button.p',{hasText:/^Clear$/}).first().click();await idle()}
await adv('u-uw','Clear to close');
await L('u-close','disclosures');await c('Send electronically');await c('Simulate borrower receipt');await L('u-close','closing');const er=await ln('x.earliest');
await f('date',await J(d=>add(d,-1),er));await p.check('#f-hazard');await c('Save plan');step('early date refused: '+await p.textContent('main .err'));eq('typed values survive a refusal',await p.isChecked('#f-hazard'),true);await f('date',er);await c('Save plan');await adv('u-close','Closing');
await L('u-close','closing');await c('Move sample date');await c('Record signing');await c('Confirm');await reason();await L('u-close','funding');await c('Record callback');await reason();
await c('Authorize');step('closer can’t authorize: '+(await p.textContent('#toast span')));
await L('u-fund','funding');await c('Authorize');await p.locator('main .gate button',{hasText:/^Record$/}).click();await idle();await adv('u-fund','Funded');
await L('u-close','recording');await c('Submit package');await c('Confirm recording');await adv('u-close','Post-closing');
await L('u-close','postclosing');await c('Mark received');await L('u-uw','postclosing');await c('Pass');await L('u-fund','postclosing');await c('Deliver to');await c('Record purchase');
await L('u-serv','servicing');await c('Board loan');await adv('u-fund','Servicing');
await as('u-serv','payments');const ac=await J(()=>S.accts.at(-1).id),n0=await J(()=>S.accts.at(-1).ledger.length);await p.selectOption('#f-acct',ac);await idle();await c('Use the monthly');await p.waitForTimeout(250);step('allocation: '+(await p.textContent('aside.plane')).slice(0,120));await c('Post payment');await c('Resend');eq('sending twice posts once',await J(()=>S.accts.at(-1).ledger.length),n0+1);
await as('u-serv','acct-'+ac+'-ledger');await c('Reverse',0);await reason();
await c('Payoff quote');await p.waitForTimeout(250);step('payoff total: '+(await p.textContent('#modal dd b')));await c('Post payoff received');await reason();
eq('account is empty and paid',await J(()=>{const a=S.accts.at(-1);return JSON.stringify([!!a.paid,P0(a),bal(a,'esc'),bal(a,'sus'),S.accts.flatMap(invariants).length])}),'[true,0,0,0,0]');
await as('u-comp','audit');await c('Check integrity');step(await p.textContent('#toast span'));
await J(()=>A.lock().then(render));eq('locking clears the data from the page',await J(()=>S===null&&!document.body.textContent.includes('Mocksmith')),true);
await f('passphrase','not the passphrase');await p.click('#gate-go');await idle();step('wrong passphrase: '+await p.textContent('.err'));await f('passphrase','sample passphrase');await p.click('#gate-go');await idle();await p.waitForSelector('#app');
await J(()=>{A.tour();render()});eq('walkthrough',await J(()=>tourDone()+' of '+TOUR.length+TOUR.filter(t=>!S.tour[t[0]]).map(t=>' '+t[0])),'14 of 14');
}catch(e){err('stopped: '+e.message.slice(0,500)+' at '+await J(()=>location.hash+' '+S?.actor));await p.screenshot({path:'/tmp/fail.png'})}
console.log(bad?bad+' problems':'journey passed');await b.close();process.exit(bad?1:0)})()
