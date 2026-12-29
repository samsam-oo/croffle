import CoreGraphics

/// Seconds since this Mac's own keyboard, mouse or trackpad was last used, or
/// nil while the screen is locked or another user is in front. A counter that
/// needs no permission; it does not say what was pressed or where.
func seconds_since_input() -> Double? {
  guard let session = CGSessionCopyCurrentDictionary() as? [String: Any],
    session[kCGSessionOnConsoleKey] as? Bool == true,
    // Not documented. There only while the screen is locked.
    session["CGSSessionScreenIsLocked"] as? Bool != true,
    // kCGAnyInputEventType, which Swift has no name for.
    let anyInput = CGEventType(rawValue: ~0)
  else { return nil }
  // The hardware's state. The combined one also counts the input of programs,
  // so a bot at work on this Mac would look like its user.
  return CGEventSource.secondsSinceLastEventType(.hidSystemState, eventType: anyInput)
}
