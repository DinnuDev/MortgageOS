# Decisions

1. **Rust decides, the screens show.** All rules run in `crates/domain` and `crates/app`. The screens receive finished figures, so the two can't disagree.
2. **One command enum.** Each action is a variant of `Cmd` with a required permission. Adding an action without a permission does not compile.
3. **One tenant in memory at a time.** `Data::load` takes a tenant and every query filters on it. The console uses `Data::load_control`, which never reads borrower or loan rows.
4. **SQLite with SQLCipher on the desktop.** The roadmap's PostgreSQL design is for the hosted version. Tables already carry the tenant in every key, so the move is a storage change.
5. **Append-only money and audit.** Ledger and audit rows can't be updated or deleted, enforced by database triggers. Audit events are chained by hash. A person with the passphrase and database tools could still rebuild the chain, so a hosted version needs an outside copy.
6. **Money is whole cents; rates are decimals.** No floating point in any calculation.
7. **Provider calls go through one function.** `Cx::call` picks the tenant's own connection, checks its scope and expiry, opens the credential and logs the call. Real adapters go behind it.
8. **Tauri 2.** Version 3 is still an alpha.
