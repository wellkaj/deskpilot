import React from "react";
import ReactDOM from "react-dom/client";
import App from "./App";
import { FloatDashboard } from "./modules/dashboard/FloatDashboard";
import "./index.css";

const isFloat = new URLSearchParams(window.location.search).has("float");
if (isFloat) document.documentElement.classList.add("float-mode");

ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
  <React.StrictMode>
    {isFloat ? <FloatDashboard /> : <App />}
  </React.StrictMode>,
);
