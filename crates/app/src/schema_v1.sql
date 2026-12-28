CREATE TABLE meta(key TEXT PRIMARY KEY, value TEXT NOT NULL);
CREATE TABLE tenants(id TEXT PRIMARY KEY, body TEXT NOT NULL CHECK (json_valid(body)), version INTEGER NOT NULL DEFAULT 1);

CREATE TABLE ledger_entries(
  seq INTEGER PRIMARY KEY AUTOINCREMENT, tenant_id TEXT NOT NULL, account_id TEXT NOT NULL, id TEXT NOT NULL,
  eff TEXT NOT NULL, posted TEXT NOT NULL, actor TEXT NOT NULL, code TEXT NOT NULL, memo TEXT NOT NULL, src TEXT NOT NULL,
  key TEXT NOT NULL, periods INTEGER NOT NULL, reverses TEXT,
  UNIQUE (tenant_id, id), UNIQUE (tenant_id, account_id, key), UNIQUE (tenant_id, reverses),
  FOREIGN KEY (tenant_id, account_id) REFERENCES accts(tenant_id, id),
  FOREIGN KEY (tenant_id, reverses) REFERENCES ledger_entries(tenant_id, id));
CREATE TABLE ledger_lines(
  tenant_id TEXT NOT NULL, entry_id TEXT NOT NULL, idx INTEGER NOT NULL, gl TEXT NOT NULL,
  dr INTEGER NOT NULL CHECK (dr >= 0), cr INTEGER NOT NULL CHECK (cr >= 0),
  PRIMARY KEY (tenant_id, entry_id, idx), FOREIGN KEY (tenant_id, entry_id) REFERENCES ledger_entries(tenant_id, id));
CREATE TABLE audit_events(
  seq INTEGER PRIMARY KEY AUTOINCREMENT, tenant_id TEXT NOT NULL REFERENCES tenants(id), id TEXT NOT NULL,
  body TEXT NOT NULL, prev TEXT NOT NULL, hash TEXT NOT NULL, UNIQUE (tenant_id, id));

CREATE TRIGGER ledger_entries_no_update BEFORE UPDATE ON ledger_entries BEGIN SELECT RAISE(ABORT, 'ledger is append-only'); END;
CREATE TRIGGER ledger_entries_no_delete BEFORE DELETE ON ledger_entries BEGIN SELECT RAISE(ABORT, 'ledger is append-only'); END;
CREATE TRIGGER ledger_lines_no_update BEFORE UPDATE ON ledger_lines BEGIN SELECT RAISE(ABORT, 'ledger is append-only'); END;
CREATE TRIGGER ledger_lines_no_delete BEFORE DELETE ON ledger_lines BEGIN SELECT RAISE(ABORT, 'ledger is append-only'); END;
CREATE TRIGGER audit_no_update BEFORE UPDATE ON audit_events BEGIN SELECT RAISE(ABORT, 'audit is append-only'); END;
CREATE TRIGGER audit_no_delete BEFORE DELETE ON audit_events BEGIN SELECT RAISE(ABORT, 'audit is append-only'); END;
