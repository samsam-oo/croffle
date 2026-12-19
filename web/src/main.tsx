import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import "./tokens.css";
import App from "./App";
import { takePairingFragment } from "./features/connection";

const container = document.getElementById("root");
if (container === null) throw new Error("Missing #root element in index.html");

// Taken once, before the first render: the token leaves the address bar and
// history immediately and is redeemed at most once, also under StrictMode.
const pairingLink = takePairingFragment();

createRoot(container).render(
  <StrictMode>
    <App pairingLink={pairingLink} />
  </StrictMode>,
);
