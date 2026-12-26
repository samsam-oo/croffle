import UserNotifications

/// The same extension runs on iPhone and Mac. No network, async work or
/// pending completion: if this times out the system presents the original.
final class NotificationService: UNNotificationServiceExtension {
  override func didReceive(
    _ request: UNNotificationRequest,
    withContentHandler contentHandler: @escaping (UNNotificationContent) -> Void
  ) {
    let original = request.content
    guard let alert = PreviewCrypto.open(original.userInfo), alert.title != nil,
      let content = original.mutableCopy() as? UNMutableNotificationContent
    else {
      contentHandler(original)
      return
    }
    // Keep the sealed userInfo for the host to authenticate again on a tap
    // or response.
    alert.show(in: content)
    contentHandler(content)
  }
}
