import { type FormEvent, useEffect, useState } from "react";
import { Link } from "react-router-dom";
import { api, type NewTrade, type Portfolio as PortfolioData, type Side, type Trade } from "../api";
import { ChangePill } from "../components/Change";
import { direction, formatAsOf, formatDate, formatNumber, formatPrice, formatSignedKwacha, malawiToday } from "../format";
import { useMarket } from "../hooks/useMarket";

const kwacha = (n: number) => `MK ${formatPrice(n)}`;
const message = (e: unknown) => (e instanceof Error ? e.message : String(e));

function Signed({ value, pct }: { value: number | null; pct?: number | null }) {
  if (value === null) return <span className="muted">—</span>;
  return (
    <span className="signed">
      <span className={`text-${direction(value)}`}>{formatSignedKwacha(value)}</span>
      {pct != null && <ChangePill pct={pct} />}
    </span>
  );
}

export function Portfolio() {
  const { data } = useMarket();
  const [portfolio, setPortfolio] = useState<PortfolioData | null>(null);
  const [trades, setTrades] = useState<Trade[]>([]);
  const [error, setError] = useState<string | null>(null);
  const [version, setVersion] = useState(0);
  const reload = () => setVersion((v) => v + 1);

  useEffect(() => {
    const controller = new AbortController();
    Promise.all([api.portfolio(controller.signal), api.trades(controller.signal)])
      .then(([p, t]) => {
        setPortfolio(p);
        setTrades(t);
        setError(null);
      })
      .catch((e: unknown) => {
        if (!controller.signal.aborted) setError(message(e));
      });
    return () => controller.abort();
  }, [data?.as_of, version]);

  const remove = async (trade: Trade) => {
    if (!window.confirm(`Delete the ${trade.side} of ${formatNumber(trade.quantity)} ${trade.symbol} on ${formatDate(trade.trade_date)}?`)) return;
    try {
      await api.deleteTrade(trade.id);
      reload();
    } catch (e) {
      setError(message(e));
    }
  };

  const totals = portfolio?.totals;
  const tradeable = [...new Set([...(data?.quotes.map((q) => q.symbol) ?? []), ...(portfolio?.holdings.map((h) => h.symbol) ?? [])])].sort();
  return (
    <main className="container page">
      <Link to="/" className="back">← The market</Link>
      <section className="hero">
        <p className="eyebrow">Private to this instance</p>
        <h1>Portfolio</h1>
        <p className="hero-sub muted">
          {portfolio?.as_of ? <>Valued at prices as at <strong>{formatAsOf(portfolio.as_of)}</strong>.</> : "Record your trades to track holdings and gains."}
        </p>
      </section>

      {error && (
        <div className="card notice" role="alert">
          <strong>Something went wrong.</strong> <span className="muted">{error}</span>
        </div>
      )}

      {totals && portfolio.holdings.length + portfolio.closed.length > 0 && (
        <section className="stats" aria-label="Portfolio totals">
          <div className="card stat"><span className="stat-label">Market value</span><span className="stat-value">{kwacha(totals.market_value)}</span><span className="muted">Cost {kwacha(totals.cost)}</span></div>
          <div className="card stat"><span className="stat-label">Unrealised</span><span className="stat-value"><Signed value={totals.unrealised} /></span>{totals.unrealised_pct != null && <ChangePill pct={totals.unrealised_pct} />}</div>
          <div className="card stat"><span className="stat-label">Today</span><span className="stat-value"><Signed value={totals.day_change} /></span>{totals.day_change_pct != null && <ChangePill pct={totals.day_change_pct} />}</div>
          <div className="card stat"><span className="stat-label">Realised</span><span className="stat-value"><Signed value={totals.realised} /></span><span className="muted">Fees paid {kwacha(totals.fees)}</span></div>
        </section>
      )}

      {portfolio && portfolio.holdings.length > 0 && (
        <section className="card table-card" aria-label="Holdings">
          <div className="table-toolbar"><h2 className="section-title">Holdings</h2></div>
          <div className="table-scroll">
            <table className="board">
              <thead>
                <tr>
                  <th>Symbol</th><th className="num">Shares</th><th className="num">Avg cost</th><th className="num">Price</th>
                  <th className="num">Value</th><th className="num">Unrealised</th><th className="num">Today</th><th className="num">Weight</th>
                </tr>
              </thead>
              <tbody>
                {portfolio.holdings.map((h) => (
                  <tr key={h.symbol}>
                    <td><Link to={`/stock/${h.symbol}`} className="symbol">{h.symbol}</Link></td>
                    <td className="num">{formatNumber(h.quantity)}</td>
                    <td className="num">{formatPrice(h.avg_cost)}</td>
                    <td className="num strong" title={h.price_as_of && h.price_as_of !== portfolio.as_of ? `Last price, as at ${formatAsOf(h.price_as_of)}` : undefined}>
                      {h.price === null ? <span className="muted">—</span> : formatPrice(h.price)}
                    </td>
                    <td className="num">{h.market_value === null ? <span className="muted">—</span> : kwacha(h.market_value)}</td>
                    <td className="num"><Signed value={h.unrealised} pct={h.unrealised_pct} /></td>
                    <td className="num"><Signed value={h.day_change} /></td>
                    <td className="num">{h.weight_pct === null ? "—" : `${formatPrice(h.weight_pct)}%`}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        </section>
      )}

      {portfolio && portfolio.closed.length > 0 && (
        <section className="card notice" aria-label="Closed positions">
          <h2 className="card-title">Closed positions</h2>
          <ul className="closed-list">
            {portfolio.closed.map((c) => (
              <li key={c.symbol}><span className="symbol">{c.symbol}</span> <Signed value={c.realised} /></li>
            ))}
          </ul>
        </section>
      )}

      <TradeForm symbols={tradeable} onSaved={reload} />

      {trades.length > 0 && (
        <section className="card table-card" aria-label="Trades">
          <div className="table-toolbar"><h2 className="section-title">Trades</h2></div>
          <div className="table-scroll">
            <table className="board">
              <thead>
                <tr>
                  <th>Date</th><th>Symbol</th><th>Side</th><th className="num">Shares</th><th className="num">Price</th>
                  <th className="num">Fees</th><th>Note</th><th><span className="visually-hidden">Actions</span></th>
                </tr>
              </thead>
              <tbody>
                {trades.map((t) => (
                  <tr key={t.id}>
                    <td>{formatDate(t.trade_date)}</td>
                    <td className="symbol">{t.symbol}</td>
                    <td className={t.side === "buy" ? "text-up" : "text-down"}>{t.side === "buy" ? "Buy" : "Sell"}</td>
                    <td className="num">{formatNumber(t.quantity)}</td>
                    <td className="num">{formatPrice(t.price)}</td>
                    <td className="num">{formatPrice(t.fees)}</td>
                    <td className="muted">{t.note}</td>
                    <td className="num">
                      <button type="button" className="btn-ghost btn-small" onClick={() => remove(t)}
                        aria-label={`Delete ${t.side} of ${formatNumber(t.quantity)} ${t.symbol} on ${formatDate(t.trade_date)}`}>Delete</button>
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        </section>
      )}
    </main>
  );
}

function TradeForm({ symbols, onSaved }: { symbols: string[]; onSaved: () => void }) {
  const today = malawiToday();
  const [side, setSide] = useState<Side>("buy");
  const [symbol, setSymbol] = useState("");
  const [date, setDate] = useState(today);
  const [quantity, setQuantity] = useState("");
  const [price, setPrice] = useState("");
  const [fees, setFees] = useState("");
  const [note, setNote] = useState("");
  const [error, setError] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);

  const submit = async (e: FormEvent) => {
    e.preventDefault();
    const trade: NewTrade = {
      symbol,
      side,
      trade_date: date,
      quantity: Number(quantity),
      price: Number(price),
      fees: fees === "" ? 0 : Number(fees),
      note: note.trim() || null,
    };
    if (!Number.isInteger(trade.quantity) || trade.quantity <= 0) {
      setError("Shares must be a whole number above zero.");
      return;
    }
    setSaving(true);
    setError(null);
    try {
      await api.addTrade(trade);
      setQuantity("");
      setPrice("");
      setFees("");
      setNote("");
      onSaved();
    } catch (err) {
      setError(message(err));
    } finally {
      setSaving(false);
    }
  };

  return (
    <form className="card trade-form" onSubmit={submit} aria-label="Record a trade">
      <h2 className="section-title">Record a trade</h2>
      <div className="side-toggle" role="group" aria-label="Side">
        {(["buy", "sell"] as const).map((s) => (
          <button key={s} type="button" aria-pressed={side === s} className={side === s ? "active" : ""} onClick={() => setSide(s)}>
            {s === "buy" ? "Buy" : "Sell"}
          </button>
        ))}
      </div>
      <label>Symbol
        <select value={symbol} onChange={(e) => setSymbol(e.target.value)} required>
          <option value="" disabled>Choose</option>
          {symbols.map((s) => <option key={s} value={s}>{s}</option>)}
        </select>
      </label>
      <label>Date
        <input type="date" value={date} max={today} onChange={(e) => setDate(e.target.value)} required />
      </label>
      <label>Shares
        <input type="number" inputMode="numeric" min="1" step="1" value={quantity} onChange={(e) => setQuantity(e.target.value)} required />
      </label>
      <label>Price (MK)
        <input type="number" inputMode="decimal" min="0.0001" step="any" value={price} onChange={(e) => setPrice(e.target.value)} required />
      </label>
      <label>Fees (MK)
        <input type="number" inputMode="decimal" min="0" step="any" value={fees} onChange={(e) => setFees(e.target.value)} placeholder="0" />
      </label>
      <label className="trade-note">Note
        <input type="text" maxLength={500} value={note} onChange={(e) => setNote(e.target.value)} />
      </label>
      {error && <p className="form-error" role="alert">{error}</p>}
      <button type="submit" className="btn-ghost" disabled={saving}>{saving ? "Saving…" : `Record ${side}`}</button>
    </form>
  );
}
