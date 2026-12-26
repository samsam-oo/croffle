import UserNotifications

/// The same extension runs on iPhone and Mac. No network, async work or
/// pending completion: if this times out the system presents the original.
final class NotificationService: UNNotificationServiceExtension {
  override func didReceive(
    _ request: UNNotificationRequest,
    withContentHandler contentHandler: @escaping (UNNotificationContent) -> Void
  ) {
    let original = request.content
    guard original.userInfo["sealed"] != nil || original.badge != nil,
      let content = original.mutableCopy() as? UNMutableNotificationContent
    else {
      contentHandler(original)
      return
    }
    // Never take a badge from the relay. Keep the original sealed userInfo
    // for the host to authenticate again on a tap or response.
    content.badge = nil
    if original.userInfo["sealed"] != nil { PreviewCrypto.updateBadge(.push(content)) }
    contentHandler(content)
  }
}
