// The window of the downloaded episodes (`commands/local_player.rs`): a page of its own, so that it
// opens without loading the rest of the app.
import React from "react";
import ReactDOM from "react-dom/client";
import { I18nProvider } from "../i18n";
import { installGlobalErrorHandlers } from "../lib/errorReport";
import { Player } from "./Player";
import "../styles/fonts.css";
import "../styles.css";
import "../styles/player.css";

installGlobalErrorHandlers();

ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
  <React.StrictMode>
    <I18nProvider>
      <Player first={Number(new URLSearchParams(location.search).get("id"))} />
    </I18nProvider>
  </React.StrictMode>,
);
