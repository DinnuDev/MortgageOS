/* ---------- What the screens read. Every figure here was worked out by the Rust core; nothing is calculated twice. ---------- */
let S=null;                                     // the last snapshot from the core
const K0=o=>o.x;
const T=(id)=>id==null?S.tenants[0]||{status:'active',mods:[],states:[],products:[],holidays:[]}:S.tenants.find(t=>t.id===id);
const me=()=>({...S.me,t:S.personas.find(p=>p.id===S.actor)?.t});
const today=()=>S.today;
const user=id=>S.users.find(u=>u.id===id);
const q=k=>S[k];
const get=(k,id)=>S[k].find(x=>x.id===id)||null;
const can=p=>!p||S.can.includes(p);
const uid=p=>p+[...crypto.getRandomValues(new Uint8Array(8))].map(b=>b.toString(16).padStart(2,'0')).join('');

const STAGES=['Application','Processing','Underwriting','Conditional approval','Clear to close','Closing','Funded','Post-closing','Servicing'];
const ACCT={cash:'Clearing cash',prin:'Principal receivable',int:'Interest income',esc:'Escrow liability',sus:'Suspense',fee:'Late fee income',feer:'Fees receivable',xfer:'Transfer clearing'};
const NORMAL={cash:1,prin:1,int:-1,esc:-1,sus:-1,fee:-1,feer:1,xfer:1};
const VER=[['credit','Credit report','Credit'],['identity','Identity and SSN','Identity and fraud'],['employment','Employment','Employment, income and assets'],['assets','Assets and deposits','Employment, income and assets'],['transcript','Tax transcript','IRS transcript'],['flood','Flood determination','Flood']];
const DOCT={'Pay stub':{pages:1,issuer:'Specimen Employer Inc.'},'W-2':{pages:1,issuer:'Specimen Employer Inc.'},'Bank statement':{pages:2,issuer:'Specimen Bank'},'Purchase contract':{pages:2,issuer:'Sales contract'},'Photo ID':{pages:1,issuer:'Specimen State ID'},'Borrower authorization':{pages:1,issuer:'MortgageOS'},'Appraisal':{pages:2,issuer:'Specimen Valuations'},'Title commitment':{pages:2,issuer:'Specimen Title Agency'},'Payoff statement':{pages:1,issuer:'Specimen Servicer'},'Hazard insurance':{pages:1,issuer:'Specimen Insurance'},'Other':{pages:1,issuer:'Unclassified'}};
const FAMS=[['Credit','Mock Credit Gateway',['Tri-merge report','Credit supplement','Soft pull'],'Client credentials','Credit data, SSN'],['Identity and fraud','Mock Identity Check',['Identity match','Fraud signals','Sanctions screen'],'API key','Name, DOB, SSN, address'],['Employment, income and assets','Mock Income and Assets',['Employment check','Income check','Asset report'],'OAuth code + PKCE','Employer, income, accounts'],['IRS transcript','Mock Transcript Service',['Transcript request'],'Client credentials','Tax return data'],['Automated underwriting','Mock AUS',['Submit casefile','Get findings'],'mTLS certificate','Full application'],['Pricing and eligibility','Mock Pricing Engine',['Price','Lock','Extend'],'API key','Loan terms, credit score'],['Title and public records','Mock Title Network',['Title search','Commitment','Policy'],'Client credentials','Property, borrower name'],['Bankruptcy and court records','Mock Court Search',['Party search','Docket monitor'],'API key','Name, last four of SSN'],['Appraisal','Mock Appraisal Desk',['Order','Status','Report'],'Client credentials','Property, borrower contact'],['Flood','Mock Flood Service',['Determination','Life of loan'],'API key','Property address'],['Insurance','Mock Insurance Exchange',['Policy verification'],'API key','Property, policy'],['Property, tax and HOA','Mock Parcel Data',['Parcel lookup','Tax status','HOA documents'],'API key','Property address'],['E-sign','Mock E-sign',['Send package','Consent','Completion events'],'OAuth code + PKCE','Documents, email'],['Settlement','Mock Settlement Portal',['Order','Fee quote'],'Client credentials','Closing data'],['Payments','Mock ACH Processor',['Debit','Return events'],'mTLS certificate','Bank account'],['Print, mail and messaging','Mock Mail House',['Letter','Email','Text message'],'API key','Name, address, documents'],['Investor and warehouse','Mock Investor Delivery',['Deliver loan','Purchase advice'],'mTLS certificate','Loan data, documents']];
const MODS={originate:'Origination',process:'Processing and due diligence',close:'Closing and delivery',service:'Servicing',insight:'Reports and audit'};
const PROV=['Reserve tenant identifier','Create data namespace and row policies','Create encryption key reference','Create document namespace','Create roles and administrator','Turn on audit'];

// loans
const lid=l=>'loan-'+l.id;
const calc=l=>K0(l).calc,gates=l=>K0(l).gates,open=l=>l.stage>7||l.closed?[]:K0(l).gates.filter(g=>!g.ok);
const place=l=>K0(l).place||STAGES[l.stage];
const attn=l=>!l.closed&&K0(l).attn,why=l=>K0(l).why;
const activeHolds=l=>l.holds.filter(x=>!x.released);
const ldocs=l=>S.docs.filter(d=>d.loan===l.id);
const conflicts=l=>ldocs(l).flatMap(d=>d.fields.filter(f=>f.status==='conflict').map(f=>({d,f})));
const ver=(l,k)=>l.verifs[k]||{status:'none'};
const lcases=l=>S.cases.filter(c=>c.loan===l.id);
const REQ=l=>K0(l).required.map(type=>({type})),hasDoc=(l,ty)=>!K0(l).missing.includes(ty);
const lastDisc=(l,k)=>l.disc.filter(d=>d.kind===k).slice(-1)[0];
const earliestClose=l=>K0(l).earliest,rescindEnds=l=>K0(l).rescind,leDueOn=l=>K0(l).leDue;
const rp=k=>S.rules.find(r=>r.k===k)?.param??0;
// serviced accounts
const bal=(a,k)=>K0(a).bal[k],P0=a=>bal(a,'prin'),monthly=a=>K0(a).monthly,late=a=>K0(a).late,missed=a=>K0(a).missed,arrears=a=>K0(a).arrears,bucket=a=>K0(a).bucket,invariants=a=>K0(a).problems;
const escrowPlan=a=>K0(a).plan,lmOpts=a=>K0(a).lm,fcGate=a=>K0(a).fc,dueReq=c=>K0(c);
// organizations
const setup=t=>t.setup||[];
const nextOK=t=>t.step&&[t.step.ok,t.step.label,t.step.missing];
