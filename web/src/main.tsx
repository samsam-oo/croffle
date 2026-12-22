import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import "./tokens.css";
import App from "./App";
import {
  takeConnectFragment,
  takePairingFragment,
} from "./features/connection";
import { restoreTheme } from "./features/theme/useTheme";
import { showVisibleArea } from "./viewport";

const container = document.getElementById("root");
if (container === null) throw new Error("Missing #root element in index.html");

// Before anything renders, here and in the design preview, so a saved dark
// theme never shows a light frame first.
restoreTheme();

// Also before rendering, so the shell and dialogs hold the visible viewport
// (the iOS keyboard, browser bars) from the first frame, for the page's
// lifetime.
showVisibleArea();

const root = createRoot(container);

// Dev only (removed from production builds): the design preview on fixture
// data. `#design-preview` is the width switch, `#design-preview-app` the app
// shell inside its frame, which never reaches an engine.
if (
  import.meta.env.DEV &&
  (window.location.hash === "#design-preview" ||
    window.location.hash === "#design-preview-app")
) {
  const frame = window.location.hash === "#design-preview-app";
  void Promise.all([
    import("./preview/DesignPreview"),
    frame ? import("./preview/api") : null,
  ]).then(([{ DesignPreview, DesignPreviewApp }, api]) => {
    // Before the first render, so the shell's requests get fixture answers.
    api?.installFixtureApi();
    root.render(
      <StrictMode>
        {frame ? <DesignPreviewApp /> : <DesignPreview />}
      </StrictMode>,
    );
  });
} else {
  // Taken once, before the first render: the token leaves the address bar and
  // history immediately and is redeemed at most once, also under StrictMode.
  const pairingLink = takePairingFragment();
  const connectRequest = takeConnectFragment();

  root.render(
    <StrictMode>
      <App pairingLink={pairingLink} connectRequest={connectRequest} />
    </StrictMode>,
  );
}
