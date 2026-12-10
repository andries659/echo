import "@fontsource-variable/instrument-sans";
import "@fontsource-variable/bricolage-grotesque";
import "./styles/index.css";

import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import App from "./App";
import { trackViewport } from "./lib/viewport";

trackViewport();

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <App />
  </StrictMode>,
);
