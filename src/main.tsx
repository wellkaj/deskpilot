import React from "react";
import ReactDOM from "react-dom/client";
import App from "./App";
import { FloatDashboard } from "./modules/dashboard/FloatDashboard";
import { DesktopIsland } from "./modules/deskorganizer/DesktopIsland";
import "./index.css";

const params = new URLSearchParams(window.location.search);
const isFloat = params.has("float");
const isIsland = params.has("island");
if (isFloat || isIsland) document.documentElement.classList.add("float-mode");

ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
  <React.StrictMode>
    {isIsland ? <DesktopIsland /> : isFloat ? <FloatDashboard /> : <App />}
  </React.StrictMode>,
);
