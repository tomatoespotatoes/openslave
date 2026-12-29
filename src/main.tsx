import React from "react";
import ReactDOM from "react-dom/client";
import App from "./App";
import "./styles/global.css";
import "./styles/app.css";

// Keep the theme attribute on <html> before first paint so there is no flash.
try {
  const saved = localStorage.getItem("openslave-theme");
  if (saved === "dark") document.documentElement.dataset.theme = "dark";
} catch {
  /* ignore */
}

ReactDOM.createRoot(document.getElementById("root")!).render(
  <React.StrictMode>
    <App />
  </React.StrictMode>,
);
