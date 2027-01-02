-- The ledger of this instance's single user. Amounts are NUMERIC because they are typed in and
-- must read back exactly as entered.
CREATE TABLE trades (
    id          BIGSERIAL PRIMARY KEY,
    -- RESTRICT: tidying up securities must never silently wipe someone's trade history.
    security_id BIGINT        NOT NULL REFERENCES securities (id) ON DELETE RESTRICT,
    side        TEXT          NOT NULL CHECK (side IN ('buy', 'sell')),
    trade_date  DATE          NOT NULL,
    quantity    BIGINT        NOT NULL CHECK (quantity > 0),
    price       NUMERIC(16,4) NOT NULL CHECK (price > 0),
    fees        NUMERIC(16,2) NOT NULL DEFAULT 0 CHECK (fees >= 0),
    note        TEXT          CHECK (char_length(note) <= 500),
    created_at  TIMESTAMPTZ   NOT NULL DEFAULT now()
);

CREATE INDEX trades_ledger_idx ON trades (security_id, trade_date, id);

CREATE TABLE watchlist (
    security_id BIGINT      PRIMARY KEY REFERENCES securities (id) ON DELETE CASCADE,
    added_at    TIMESTAMPTZ NOT NULL DEFAULT now()
);
