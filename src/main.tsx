import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import "@fontsource-variable/space-grotesk";
import "@fontsource-variable/manrope";
import "./styles/tokens.css";
import "./styles/app.css";
import "./styles/provider.css";
import "./styles/voice.css";
import "./styles/guard.css";
import "./styles/privacy.css";
import App from "./App";
import { OrbPanel } from "./components/OrbPanel";
import { applyTheme, readStoredTheme } from "./lib/theme";

applyTheme(readStoredTheme());

const container = document.getElementById("root");
if (!container) {
  throw new Error("Ultron could not find the root element.");
}

const isOrbWindow = new URLSearchParams(window.location.search).get("view") === "orb";

createRoot(container).render(
  <StrictMode>{isOrbWindow ? <OrbPanel /> : <App />}</StrictMode>,
);
