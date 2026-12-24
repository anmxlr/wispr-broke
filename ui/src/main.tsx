import React from "react";
import ReactDOM from "react-dom/client";
import { MeetingPopup } from "./Meetings";
import { isTauri } from "@tauri-apps/api/core";
import { getCurrentWindow } from "@tauri-apps/api/window";
import App from "./App";
import "./styles.css";

ReactDOM.createRoot(document.getElementById("root")!).render(
  <React.StrictMode>
    {isTauri() && getCurrentWindow().label === "meeting-live" ? (
      <MeetingPopup />
    ) : (
      <App />
    )}
  </React.StrictMode>,
);
