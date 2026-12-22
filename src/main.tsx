import React from "react";
import ReactDOM from "react-dom/client";
import App from "./App";
import { IslandPill } from "./modules/dashboard/IslandPill";
import { DesktopIsland } from "./modules/deskorganizer/DesktopIsland";
import "./index.css";

const params = new URLSearchParams(window.location.search);
const isIsland = params.has("island");
const isPill = params.has("pill");
if (isIsland || isPill) document.documentElement.classList.add("float-mode");

ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
  <React.StrictMode>
    {isPill ? (
      <IslandPill />
    ) : isIsland ? (
      <DesktopIsland />
    ) : (
      <App />
    )}
  </React.StrictMode>,
);
