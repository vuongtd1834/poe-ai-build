import React from "react";
import ReactDOM from "react-dom/client";
import { App } from "./app";
import { initI18n } from "./i18n/i18n-init";

initI18n();

ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
  <React.StrictMode>
    <App />
  </React.StrictMode>,
);
