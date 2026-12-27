import ApplicationServices
import CoreGraphics

/// Whether this app may record the screen. Records nothing. macOS asks the
/// user only with `ask`, and the first time only.
func screen_recording(ask: Bool) -> Bool {
  CGPreflightScreenCaptureAccess() || (ask && CGRequestScreenCaptureAccess())
}

/// Whether this app may control the computer. macOS asks the user only with
/// `ask`.
func accessibility(ask: Bool) -> Bool {
  if AXIsProcessTrusted() { return true }
  guard ask else { return false }
  // The value of kAXTrustedCheckOptionPrompt.
  return AXIsProcessTrustedWithOptions(["AXTrustedCheckOptionPrompt": true] as CFDictionary)
}
