import { Link, Route, Routes, useLocation } from "react-router-dom";
import { Header } from "./components/Header";
import { MarketContext, useMarketStream } from "./hooks/useMarket";
import { useScrollToTopOnNavigate, useSmoothScroll } from "./hooks/useSmoothScroll";
import { useTheme } from "./hooks/useTheme";
import { WatchlistContext, useWatchlistState } from "./hooks/useWatchlist";
import { Overview } from "./pages/Overview";
import { Portfolio } from "./pages/Portfolio";
import { Stock } from "./pages/Stock";

export function App() {
  const market = useMarketStream();
  const watchlist = useWatchlistState();
  const { theme, toggle } = useTheme();
  const location = useLocation();
  useSmoothScroll();
  useScrollToTopOnNavigate();

  return (
    <MarketContext.Provider value={market}>
      <WatchlistContext.Provider value={watchlist}>
      <div className="backdrop" aria-hidden="true" />
      <Header theme={theme} onToggleTheme={toggle} />
      {watchlist.error && (
        <div className="container">
          <div className="card notice" role="alert">
            <strong>Couldn't update the watchlist.</strong> <span className="muted">{watchlist.error}</span>
          </div>
        </div>
      )}
      {/* Keyed on the path so each page plays its enter transition. */}
      <div key={location.pathname} className="page-transition">
        <Routes location={location}>
          <Route path="/" element={<Overview />} />
          <Route path="/portfolio" element={<Portfolio />} />
          <Route path="/stock/:symbol" element={<Stock theme={theme} />} />
          <Route path="*" element={
            <main className="container page">
              <h1>Page not found</h1>
              <Link to="/" className="back">← Back to the market</Link>
            </main>
          } />
        </Routes>
      </div>
      <footer className="container footer muted">
        Market data © <a href="https://mse.co.mw" target="_blank" rel="noopener noreferrer" className="footer-link">Malawi Stock Exchange</a>,
        for personal, non-commercial use. Provided as is, may be delayed. Not investment advice.
        Market Miner is not affiliated with the Malawi Stock Exchange.
      </footer>
      </WatchlistContext.Provider>
    </MarketContext.Provider>
  );
}
