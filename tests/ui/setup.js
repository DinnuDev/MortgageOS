// An administrator designs people, roles, parameters and a loan flow; compliance approves; a new loan follows it.
const {chromium}=require(process.env.PLAYWRIGHT||'playwright');const URL=process.env.MOS_URL||'http://127.0.0.1:4870/',SHOT=process.env.SHOTS;
(async()=>{const b=await chromium.launch({executablePath:process.env.CHROME||undefined});const p=await b.newPage({viewport:{width:1360,height:900}});p.setDefaultTimeout(5000);let bad=0;const err=m=>{bad++;console.log('PROBLEM',m)};p.on('pageerror',e=>err(e.message));
await p.goto(URL);await p.waitForSelector('main h1');
const idle=async()=>{await p.waitForTimeout(15);await p.waitForFunction(()=>!working);await p.waitForTimeout(90)};
const J=(fn,a)=>p.evaluate(fn,a);const eq=(n,a,x)=>a===x?console.log('ok  ',n):err(`${n}: ${a} instead of ${x}`);
const as=async(id,h)=>{await J(([i,h])=>A.as({id:i}).then(()=>{render();location.hash=h}),[id,h]);await idle()};
const c=async(t,scope)=>{const d=await p.$('#modal[open]');await p.locator((scope||(d?'#modal ':'main '))+'button:visible',{hasText:t}).first().click();await idle();const e=await p.evaluate(()=>[...document.querySelectorAll('.err')].map(x=>x.textContent).join(''));if(e)err(t+': '+e)};
const f=(id,v)=>p.fill('#f-'+id,v),sel=(id,v)=>p.selectOption('#f-'+id,v);const shot=async n=>{if(SHOT)await p.screenshot({path:`${SHOT}/${n}.png`,fullPage:false})};
try{
await as('u-admin','roles');await c('New custom role');await f('title','Junior processor');await p.check('#t-perms-doc');await p.check('#t-perms-order');await shot('role');await c('Save role');
eq('custom role',await J(()=>T().custom[0].perms.length),2);
await as('u-admin','user-u-lo');await f('phone','(555) 555-0111');await sel('scope','branch');await f('limit','500,000');await c('Save profile');eq('limit',await J(()=>user('u-lo').limit),5e7);
await sel('state','TX');await f('no','TEST-9');await f('exp','2099-01-01');await c('Save license');eq('license',await J(()=>user('u-lo').lics.length),1);
await p.check('#t-extra-underwriter');await c('Save roles');eq('power waits',await J(()=>[user('u-lo').extra.length,T().asks.length].join()),'0,1');await shot('user');
await as('u-comp','users');await shot('users');await c('Refuse');eq('refused',await J(()=>T().asks.length),0);
await as('u-admin','parameters');await shot('parameters');await f('prefix','MO');await c('Save');
await p.fill('form[data-form=pPick][data-p*=docs] input','Gift letter');await c('Add','form[data-form=pPick][data-p*=docs] ');eq('own document type',await J(()=>T().params.docs[0]),'Gift letter');
await as('u-admin','products');await c('Add a product');await f('title','Jumbo 15-year');await f('term','180');await c('Save product');eq('product',await J(()=>T().products.length),6);await shot('products');
await as('u-admin','workflows');await c('Edit the flow');await c('Add a stage after this');await f('title','Branch review');await c('Save stage');
await p.locator('main section.plane',{hasText:'Branch review'}).locator('button',{hasText:'Add a step'}).click();await idle();await f('title','Branch manager reviews the file');await sel('role','lo');await f('min','250,000');await shot('step');await c('Save step');
await p.waitForTimeout(400);eq('the trial shows it',await p.locator('main ol li b',{hasText:'Branch review'}).count(),1);await shot('flow');
await c('Send for approval');await f('note','Larger loans get a branch review');await c('Send');
await as('u-comp','workflows');await c('Approve and publish');eq('published',await J(()=>T().flows.length),1);
await as('u-lo','applications');const id=await J(()=>run('submitApp',{draft:{...newDraft(),name:'Robin Fixture',email:'r@example.com',addr:'1 Demo Way',city:'Testville',state:'TX',zip:'00001',value:'400000',amount:'300000',score:'750',emp:'Specimen Co',inc:'9000',ass:'130000',card:'0',d1:'Yes',d2:'No',d3:'No',consent:'1'}}).then(()=>q('loans').at(-1).id));await idle();
eq('own prefix',id.slice(0,2),'MO');
for(const[n,a]of[['disc',{k:'LE'}],['discRecv',{k:'LE'}],['itp',{reason:'by phone'}]])await J(([n,a])=>run(n,a),[n,{id,...a}]);await as('u-lo','loan-'+id+'-overview');await c('Move to branch review');eq('in the new stage',await J(i=>place(get('loans',i)),id),'Branch review');
await c('Mark done');await f('reason','Reviewed the whole file');await c('Mark done');await shot('loan');await c('Move to processing');eq('and out of it',await J(i=>place(get('loans',i)),id),'Processing');
await c('Send back a stage');await f('reason','Wrong property type');await c('Send back');eq('back again',await J(i=>place(get('loans',i)),id),'Application');
await as('u-serv','delinquency');await c('Post late fees');await p.waitForTimeout(50);console.log('ok   ',await p.textContent('#toast span'));
await p.setViewportSize({width:390,height:820});for(const h of['workflows','parameters','user-u-lo','roles','products','users']){await as('u-admin',h);const o=await J(()=>{const m=document.querySelector('main');return m.scrollWidth-m.clientWidth});if(o>1)err(h+' is too wide on a phone by '+o)}
}catch(e){err('stopped: '+e.message.slice(0,500)+' at '+await J(()=>location.hash+' '+S?.actor));await p.screenshot({path:'/tmp/fail.png'})}
console.log(bad?bad+' problems':'setup passed');await b.close();process.exit(bad?1:0)})()
