/* ---------- Start ---------- */
const setRoute=async()=>{if(!S)return;const was=route.join('-');parse();ui.modal=null;
 const kind={loan:'loans',case:'cases',acct:'accts',conn:'conns',lm:'lossmit',request:'complaints',lead:'leads',borrower:'loans'}[route[0]],now=route.join('-');
 render();if(was&&now!==was)$('main')?.focus({preventScroll:true});
 // A record that isn't in this person's snapshot is reported, so a crossed boundary is on record.
 if(kind&&now!==was&&route[1]&&!get(kind,route[1]))await core('openRecord',{kind,id:route[1]}).then(render)};
addEventListener('hashchange',setRoute);
$('#modal').addEventListener('cancel',e=>{e.preventDefault();ui.modal=null;render()});
$('#modal').addEventListener('click',e=>{if(e.target===$('#modal')){ui.modal=null;render()}});
palKeys();
const check1=async()=>{const r=await send('status').catch(()=>null);const s=r?.value?.state;appVersion=r?.value?.version||'';if(!s){gate='fail';render()}else if(s!=='open'&&S)A.lock().then(render);return s};
setInterval(()=>{if(S)check1()},30000);
check1().then(async s=>{if(s==='open'){await core('snapshot');setRoute()}else if(s){gate=s;render()}});
