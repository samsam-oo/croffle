import AppKit
import UserNotifications

@MainActor private var notifications: PushNotifications?
@MainActor private let gateway = GatewayClient()

/// Called before AppKit finishes launching. A plain executable (cargo run)
/// has no application identity for UNUserNotificationCenter.
func install_notifications(window: MainWindow) -> Bool {
  MainActor.assumeIsolated {
    guard Bundle.main.bundleURL.pathExtension == "app" else { return false }
    // A response sent from the alert must not bring the app to the front.
    notifications = PushNotifications(onOpen: { show in
      if show { window.wake() } else { window.signal() }
    })
    return PushNotifications.supportsPush
  }
}

/// The bridge owns the completion until this task finishes, even if the
/// originating session has already gone away. Never forward platform errors.
func notification_operation(
  operation: NotificationOperation, payload: RustString,
  complete: @escaping (NotificationResult, RustString) -> Void
) {
  Task { @MainActor in
    do {
      guard let notifications else { throw Unavailable() }
      let (result, value) = try await notifications.perform(operation, payload: payload)
      complete(result, RustString(value))
    } catch {
      complete(.Unavailable, RustString(""))
    }
  }
}

extension PushNotifications {
  fileprivate func perform(
    _ operation: NotificationOperation, payload: RustString
  ) async throws -> (NotificationResult, String) {
    switch operation {
    case .Permission(let ask):
      return (try await authorized(ask: ask) ? .Done : .Denied, "")
    case .Unread(let count):
      try await setUnreadCount(count)
      return (.Done, "")
    case .Token(let ask):
      let result = try await token(ask: ask)
      guard let token = result.token, let environment = result.environment else {
        return (.Denied, "")
      }
      return (environment == "sandbox" ? .Sandbox : .Production, token)
    case .ExpectProof:
      return (.Text, try expectProof())
    case .Proof:
      return (.Text, try await proof())
    case .Gateway:
      let request = try JSONDecoder().decode(
        GatewayRequest.self, from: Data(payload.toString().utf8))
      let answer = try await gateway.send(request)
      return (.Response(UInt16(answer.status)), answer.body)
    case .Unregister:
      unregister()
      return (.Done, "")
    case .PreviewKey:
      let args = try JSONDecoder().decode(
        PreviewKeyArgs.self, from: Data(payload.toString().utf8))
      guard let key = try args.key() else { return (.Done, "") }
      return (.Text, key)
    case .ClearPreview:
      try clearPreview()
      return (.Done, "")
    case .TakeOpen:
      return (.Text, String(decoding: try JSONEncoder().encode(takeOpen()), as: UTF8.self))
    case .Present:
      let alert = try JSONDecoder().decode(
        PreviewAlert.self, from: Data(payload.toString().utf8))
      guard alert.valid else { throw Unavailable() }
      return (try await present(alert), "")
    }
  }

  private func present(_ alert: PreviewAlert) async throws -> NotificationResult {
    guard try await authorized(ask: false) else { return .Denied }
    let content = UNMutableNotificationContent()
    content.title = "Croffle"
    if alert.kind == "answer_needed" {
      content.body =
        alert.approval == true
        ? localized("Approval needed.", "승인이 필요해요.")
        : localized("Answer needed.", "답변이 필요해요.")
    } else {
      content.body = localized("Reply finished.", "답장이 완료됐어요.")
    }
    alert.show(in: content)
    content.userInfo = ["binding": alert.binding, "session_id": alert.sessionID]
    if let question = alert.question { content.userInfo["request_id"] = question.requestID }
    content.sound = .default
    let request = UNNotificationRequest(
      identifier: "croffle.local." + UUID().uuidString, content: content, trigger: nil)
    try await UNUserNotificationCenter.current().add(request)
    return .Done
  }
}
