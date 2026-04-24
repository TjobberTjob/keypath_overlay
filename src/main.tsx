import React from "react";
import ReactDOM from "react-dom/client";
import MainWindow from "./MainWindow.tsx";
import OverlayApp from "./OverlayApp.tsx";
import "./index.css";

// Which Tauri window are we rendering? tauri.conf.json hands each window
// `?w=main` or `?w=overlay` on its URL so React can pick the right shell.
const which = new URLSearchParams(window.location.search).get("w");
const Root = which === "overlay" ? OverlayApp : MainWindow;

// Marker class so index.css can apply overlay-only body sizing (max-content
// + hidden overflow) without affecting the dashboard window.
if (which === "overlay") {
  document.body.classList.add("overlay-window");
}

ReactDOM.createRoot(document.getElementById("root")!).render(
  <React.StrictMode>
    <Root />
  </React.StrictMode>,
);
