# Current state

## Works
- Create, lock, unlock and automatic lock after the organization's sign-out time.
- Origination from lead to post-closing, servicing from boarding to payoff, tenant administration and the platform console.
- Every change is one command: permission check, business rule, one database transaction and an audit entry.
- Users: profiles, extra and custom roles, branch or own-loan visibility, approval limits, state licenses, cover while away, handing over work, list import and access reviews.
- Giving anyone authority over money, decisions or access waits for a second person once an organization is live.
- Loan flow designer: the organization's own stages and steps, by purpose, product, state and amount. Drafts are tried out, approved by a second person and published. Each loan keeps its version.
- Lending parameters: products, fees, pricing adjustments, required and custom documents, standard conditions, denial reasons and estimates.
- Approved rule changes wait for their effective date.
- One organization's records are never loaded while another organization's person is acting.

## Simulated
- Credit, identity, appraisal, title, e-sign, underwriting, pricing, payments and every other provider.
- Document reading. Only the file name is kept, and the fields are made up from the loan.
- Wires, recording and investor delivery.

## Not built yet
- Separate sign-ins. One passphrase opens the workspace and you switch between people inside it, so role checks protect against mistakes and not against someone who holds the passphrase.
- A shared server. The workspace is on one computer.
- Collection of Social Security numbers or dates of birth.
- Encrypted fields per tenant. One database key covers the workspace; credentials are sealed per tenant.
- The React screens and document reading from the earlier app.
- Enforcement of second factor, single sign-on and record retention. They are only recorded.
- Reordering or removing the built-in stages. The law sets most of that order, so this is on purpose.
- Signed installers, and the app updating itself. New versions are downloaded by hand.

## Before real borrower data
Counsel review of every rule and template, a security review, vendor contracts, real sign-in, backups with a tested restore, and code signing.
