import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import "./tokens.css";
import App from "./App";
import {
  takeConnectFragment,
  takeNotificationFragment,
  takePairingFragment,
} from "./features/connection";
import { isQuickChatWindow } from "./features/quickChat/window";
import { prepareTheme } from "./features/theme/theme";
import { locale, prepareLocale } from "./i18n";
import { closeKeyboardByTouch } from "./ios";
import { trackTouchFocus } from "./touchFocus";
import { showVisibleArea } from "./viewport";
import { zoomByKeys } from "./zoom";

// Taken once, before anything waits or renders: the token leaves the address
// bar and history immediately and is redeemed at most once, also under
// StrictMode.
const quickWindow = isQuickChatWindow();
const pairingLink = quickWindow ? null : takePairingFragment();
const connectRequest = quickWindow ? null : takeConnectFragment();
const notificationLink = quickWindow ? null : takeNotificationFragment();

const container = document.getElementById("root");
if (container === null) throw new Error("Missing #root element in index.html");

// Before rendering, so the shell and dialogs hold the visible viewport
// (the iOS keyboard, browser bars) from the first frame, for the page's
// lifetime.
showVisibleArea();

// Observe the first tap or keystroke, including in dialogs outside #root.
trackTouchFocus();

// The iOS app's keyboard has no Done button; does nothing anywhere else.
closeKeyboardByTouch();

// The apps for computers have no zoom keys of their own.
zoomByKeys();

const root = createRoot(container);

async function start(): Promise<void> {
  // boot.ts named the language to start in, whose texts may not have loaded.
  document.documentElement.lang = locale();
  // Dev only (removed from production builds): the design preview on fixture
  // data. `#design-preview` is the width switch, `#design-preview-app` the
  // app shell inside its frame, which never reaches an engine.
  if (quickWindow) {
    // Keep this native-only root outside browser startup and its module-loading
    // smoke tests; ordinary tabs never need the secondary window's UI.
    const { QuickChatRoot } =
      await import("./features/quickChat/QuickChatRoot");
    root.render(
      <StrictMode>
        <QuickChatRoot />
      </StrictMode>,
    );
  } else if (
    import.meta.env.DEV &&
    (window.location.hash === "#design-preview" ||
      window.location.hash === "#design-preview-app")
  ) {
    const frame = window.location.hash === "#design-preview-app";
    const [{ DesignPreview, DesignPreviewApp }, api] = await Promise.all([
      import("./preview/DesignPreview"),
      frame ? import("./preview/api") : null,
    ]);
    // Before the first render, so the shell's requests get fixture answers.
    api?.installFixtureApi();
    root.render(
      <StrictMode>
        {frame ? <DesignPreviewApp /> : <DesignPreview />}
      </StrictMode>,
    );
  } else {
    root.render(
      <StrictMode>
        <App
          pairingLink={pairingLink}
          connectRequest={connectRequest}
          notificationLink={notificationLink}
        />
      </StrictMode>,
    );
  }
}

// Wait only here, after taking the fragments. Boot handles a failure to
// start just like a failure to download this module.
export const started = prepareTheme().then(prepareLocale).then(start);
