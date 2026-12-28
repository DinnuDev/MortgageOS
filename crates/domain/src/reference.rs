//! Starting reference data. Sample values: a tenant's compliance owner must approve them.
use crate::model::*;
use rust_decimal_macros::dec;

pub const STAGES: [&str; 9] = [
    "Application",
    "Processing",
    "Underwriting",
    "Conditional approval",
    "Clear to close",
    "Closing",
    "Funded",
    "Post-closing",
    "Servicing",
];
pub const MODULES: [&str; 5] = ["originate", "process", "close", "service", "insight"];
/// key, name, provider family
pub const CHECKS: [(&str, &str, &str); 6] = [
    ("credit", "Credit report", "Credit"),
    ("identity", "Identity and SSN", "Identity and fraud"),
    ("employment", "Employment", "Employment, income and assets"),
    ("assets", "Assets and deposits", "Employment, income and assets"),
    ("transcript", "Tax transcript", "IRS transcript"),
    ("flood", "Flood determination", "Flood"),
];
/// family, mock provider, operations
pub const FAMILIES: [(&str, &str, &[&str]); 17] = [
    ("Credit", "Mock Credit Gateway", &["Tri-merge report", "Credit supplement", "Soft pull"]),
    ("Identity and fraud", "Mock Identity Check", &["Identity match", "Fraud signals", "Sanctions screen"]),
    ("Employment, income and assets", "Mock Income and Assets", &["Employment check", "Income check", "Asset report"]),
    ("IRS transcript", "Mock Transcript Service", &["Transcript request"]),
    ("Automated underwriting", "Mock AUS", &["Submit casefile", "Get findings"]),
    ("Pricing and eligibility", "Mock Pricing Engine", &["Price", "Lock", "Extend"]),
    ("Title and public records", "Mock Title Network", &["Title search", "Commitment", "Policy"]),
    ("Bankruptcy and court records", "Mock Court Search", &["Party search", "Docket monitor"]),
    ("Appraisal", "Mock Appraisal Desk", &["Order", "Status", "Report"]),
    ("Flood", "Mock Flood Service", &["Determination", "Life of loan"]),
    ("Insurance", "Mock Insurance Exchange", &["Policy verification"]),
    ("Property, tax and HOA", "Mock Parcel Data", &["Parcel lookup", "Tax status", "HOA documents"]),
    ("E-sign", "Mock E-sign", &["Send package", "Consent", "Completion events"]),
    ("Settlement", "Mock Settlement Portal", &["Order", "Fee quote"]),
    ("Payments", "Mock ACH Processor", &["Debit", "Return events"]),
    ("Print, mail and messaging", "Mock Mail House", &["Letter", "Email", "Text message"]),
    ("Investor and warehouse", "Mock Investor Delivery", &["Deliver loan", "Purchase advice"]),
];
pub const PROVISION_STEPS: usize = 6;

pub fn doc_pages(kind: &str) -> Option<u32> {
    Some(match kind {
        "Bank statement" | "Purchase contract" | "Appraisal" | "Title commitment" => 2,
        "Pay stub" | "W-2" | "Photo ID" | "Borrower authorization" | "Payoff statement" | "Hazard insurance" | "Other" => 1,
        _ => return None,
    })
}
pub fn doc_reqs() -> Vec<DocReq> {
    [("Pay stub", "all"), ("W-2", "all"), ("Bank statement", "all"), ("Photo ID", "all"), ("Purchase contract", "Purchase")]
        .map(|(k, a)| DocReq { kind: k.into(), applies: a.into() })
        .to_vec()
}
pub fn federal_holidays() -> Vec<Holiday> {
    [
        ("2026-12-25", "Christmas Day"),
        ("2027-01-01", "New Year’s Day"),
        ("2027-01-18", "Martin Luther King Jr. Day"),
        ("2027-02-15", "Washington’s Birthday"),
        ("2027-05-31", "Memorial Day"),
        ("2027-06-19", "Juneteenth"),
        ("2027-07-04", "Independence Day"),
        ("2027-09-06", "Labor Day"),
        ("2027-10-11", "Columbus Day"),
        ("2027-11-11", "Veterans Day"),
        ("2027-11-25", "Thanksgiving Day"),
        ("2027-12-25", "Christmas Day"),
    ]
    .iter()
    .map(|(d, n)| Holiday { d: d.parse().unwrap_or_default(), n: n.to_string(), legal: true, closed: true })
    .collect()
}
pub fn products() -> Vec<Product> {
    let p = |n: &str, ltv, dti, fico, term, base| Product { n: n.into(), on: true, ltv, dti, fico, term, base };
    vec![
        p("Conventional 30-year", dec!(95), dec!(45), 620, 360, dec!(6.5)),
        p("Conventional 15-year", dec!(90), dec!(45), 620, 180, dec!(5.875)),
        p("FHA 30-year", dec!(96.5), dec!(50), 580, 360, dec!(6.25)),
        p("VA 30-year", dec!(100), dec!(50), 600, 360, dec!(6.125)),
        p("Jumbo 30-year", dec!(80), dec!(40), 700, 360, dec!(6.75)),
    ]
}
pub fn rules() -> Vec<Rule> {
    let cfpb = "https://www.consumerfinance.gov/rules-policy/regulations/";
    let (open, spec) = ("business days (tenant open days)", "business days (all but Sundays and legal holidays)");
    [
        ("le.days", "Loan Estimate: deliver within", "business days (tenant open days) of application", 3, "12 CFR 1026.19(e)", "1026/19/"),
        ("cd.wait", "Closing Disclosure: received before consummation by", spec, 3, "12 CFR 1026.19(f)", "1026/19/"),
        ("mail", "Mailed disclosure: treated as received after", spec, 3, "12 CFR 1026.19(e), (f)", "1026/19/"),
        ("rescission", "Right to rescind lasts", spec, 3, "12 CFR 1026.23", "1026/23/"),
        ("adverse", "Adverse action notice: send within", "calendar days", 30, "12 CFR 1002.9", "1002/9/"),
        ("noe.ack", "Notice of error: acknowledge within", open, 5, "12 CFR 1024.35", "1024/35/"),
        ("noe.resp", "Notice of error: respond within", open, 30, "12 CFR 1024.35", "1024/35/"),
        ("rfi.ack", "Information request: acknowledge within", open, 5, "12 CFR 1024.36", "1024/36/"),
        ("rfi.resp", "Information request: respond within", open, 30, "12 CFR 1024.36", "1024/36/"),
        ("ei.live", "Early intervention: live contact attempt by", "days delinquent", 36, "12 CFR 1024.39", "1024/39/"),
        ("ei.write", "Early intervention: written notice by", "days delinquent", 45, "12 CFR 1024.39", "1024/39/"),
        ("fc.first", "Foreclosure: no first filing until more than", "days delinquent", 120, "12 CFR 1024.41", "1024/41/"),
        ("esc.cushion", "Escrow cushion: hold at most", "% of yearly disbursements", 16, "12 CFR 1024.17", "1024/17/"),
        ("cmp.resp", "General complaint: respond within", "calendar days", 15, "Tenant policy", ""),
        ("late.pct", "Late fee", "% of overdue principal and interest", 4, "Loan documents", ""),
        ("late.grace", "Late fee grace period", "calendar days", 15, "Loan documents", ""),
    ]
    .iter()
    .map(|&(k, n, unit, param, src, url)| Rule {
        id: k.replace('.', "_"),
        k: k.into(),
        n: n.into(),
        unit: unit.into(),
        param,
        src: src.into(),
        url: if url.is_empty() { String::new() } else { format!("{cfpb}{url}") },
        v: 1,
        owner: "Compliance and legal".into(),
        ..Default::default()
    })
    .collect()
}
pub fn workflows() -> Vec<Workflow> {
    [
        ("purchase", "Purchase loan", 4, "Purpose is purchase", 32),
        ("refi", "Refinance loan", 3, "Purpose is refinance", 28),
        ("cure", "Title curative", 2, "Curative exception opens", 10),
        ("bk", "Bankruptcy match review", 2, "Potential match arrives", 3),
        ("death", "Deceased borrower and successor", 1, "Death reported", 20),
        ("noe", "Error and information requests", 3, "Written request received", 30),
        ("lossmit", "Loss mitigation", 2, "Application received", 30),
    ]
    .iter()
    .map(|&(k, n, v, a, sla)| Workflow { k: k.into(), n: n.into(), v, on: true, applies: a.into(), sla })
    .collect()
}
pub fn templates() -> Vec<Template> {
    [
        ("Loan Estimate cover", "Disclosure", 3),
        ("Closing Disclosure cover", "Disclosure", 2),
        ("Adverse action notice", "Disclosure", 4),
        ("Intent to proceed request", "Borrower message", 2),
        ("Missing documents request", "Borrower message", 5),
        ("Payoff statement", "Servicing letter", 2),
        ("Error acknowledgment", "Servicing letter", 2),
        ("Loss mitigation acknowledgment", "Servicing letter", 1),
    ]
    .iter()
    .map(|&(n, k, v)| Template {
        n: n.into(),
        k: k.into(),
        v,
        body: format!(
            "Hello {{{{borrower_name}}}},\n\nThis is the {} for loan {{{{loan_number}}}}.\n\n{{{{tenant_name}}}}\n{{{{contact_phone}}}}",
            n.to_lowercase()
        ),
    })
    .collect()
}
