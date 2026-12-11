import React from "react";
import ReactDOM from "react-dom/client";
import App from "./App";
import { SplashHost } from "./views/Splash";
import { I18nProvider } from "./i18n";
import { ThemeProvider } from "./theme";
import { initBackStack } from "./lib/backStack";
import { installGlobalErrorHandlers } from "./lib/errorReport";
import { isMobile } from "./lib/platform";
// Inter, bundled as a local variable-weight woff2 rather than pulled from a
// CDN: this is an offline desktop app, and a webfont that fails to load would
// silently fall back to whatever Windows happens to have. The variable file is
// one request covering every weight the UI uses.
import "./styles/fonts.css";
import "./styles.css";
import "./styles/status-chips.css";
import "./styles/mobile.css";

if (isMobile) {
  document.documentElement.dataset.platform = "mobile";
}

installGlobalErrorHandlers();
initBackStack();

ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
  <React.StrictMode>
    <I18nProvider>
      <ThemeProvider>
        <App />
        <SplashHost />
      </ThemeProvider>
    </I18nProvider>
  </React.StrictMode>,
);
