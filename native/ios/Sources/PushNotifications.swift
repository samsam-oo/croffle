import Foundation
import ObjectiveC
import Security
import UserNotifications

#if os(macOS)
  import AppKit
  typealias NativeApplication = NSApplication
  typealias NativeDelegate = NSApplicationDelegate
#else
  import UIKit
  typealias NativeApplication = UIApplication
  typealias NativeDelegate = UIApplicationDelegate
#endif

struct PushTokenArgs: Decodable {
  let ask: Bool
}

/// Both are nil without permission.
struct PushToken: Encodable {
  var token: String?
  var environment: String?
}

/// Both fields come from Rust; the page cannot supply the origin.
struct PreviewKeyArgs: Decodable {
  let binding: String
  let origin: String

  func key() throws -> String? {
    try PreviewCrypto.key(binding: binding, origin: origin)
  }
}

struct ExpectedProof: Encodable {
  let nonce: String
}

struct ReceivedProof: Encodable {
  let proof: String
}

struct GatewayRequest: Decodable {
  let method: String
  let url: String
  let bearer: String?
  let body: String?
}

struct GatewayResponse: Encodable {
  let status: Int
  let body: String
}

/// The system did not do its part, or not in time.
struct Unavailable: Error {}

/// The gateway's question to this phone, sent as a push: whoever returns
/// `proof` holds the phone.
private struct Challenge: Sendable {
  let nonce: String
  let proof: String

  init?(_ info: [AnyHashable: Any]) {
    guard info["kind"] as? String == "registration",
      let nonce = info["nonce"] as? String,
      let proof = info["proof"] as? String
    else { return nil }
    self.nonce = nonce
    self.proof = proof
  }
}

/// Decode on the delivery queue. Neither the system response nor its
/// untyped userInfo dictionary may cross to the main actor.
private enum Selection: Sendable {
  case challenge(Challenge)
  case open(String, NotificationTarget)

  init?(_ response: UNNotificationResponse) {
    let request = response.notification.request
    let info = request.content.userInfo
    if let challenge = Challenge(info) {
      self = .challenge(challenge)
      return
    }

    let route: NotificationRoute
    if request.trigger is UNPushNotificationTrigger {
      // Even after the service extension ran, authenticate the original
      // envelope again. Never trust plaintext routing fields in a push.
      guard let alert = PreviewCrypto.open(info) else { return nil }
      route = NotificationRoute(
        binding: alert.binding, sessionID: alert.sessionID,
        category: alert.isShown(in: request.content)
          ? NotificationCategory(rawValue: request.content.categoryIdentifier) : nil,
        requestID: alert.question?.requestID)
    } else {
      #if os(macOS)
        guard request.trigger == nil, request.identifier.hasPrefix("croffle.local."),
          info["aps"] == nil, let binding = info["binding"] as? String,
          let sessionID = info["session_id"] as? String
        else { return nil }
        route = NotificationRoute(
          binding: binding, sessionID: sessionID,
          category: NotificationCategory(rawValue: request.content.categoryIdentifier),
          requestID: info["request_id"] as? String)
      #else
        return nil
      #endif
    }
    guard
      let target = route.target(
        action: response.actionIdentifier,
        text: (response as? UNTextInputNotificationResponse)?.userText)
    else { return nil }
    self = .open(request.identifier, target)
  }
}

/// Permission, push token, and the gateway's challenges. What to do with them
/// is decided in the shell's Rust code.
@MainActor
final class PushNotifications: NSObject, UNUserNotificationCenterDelegate {
  private static let tokenTimeout: UInt64 = 15
  private static let proofTimeout: UInt64 = 20

  private let tokens = Pending<String>()
  private let proofs = Pending<String>()
  /// The nonce of the only challenge to be answered now.
  private var expectedNonce: String?
  // On iOS the plugin is installed before UIApplicationMain creates the app.
  private var application: NativeApplication { .shared }
  private var pending = TargetQueue()
  /// Something is ready for `takeOpen`. Gets whether the user wants to see
  /// the chat, not only to respond from the alert.
  var onOpen: ((_ show: Bool) -> Void)?
  /// Retain Tauri's delegate when asking the system to look up its methods again.
  private var appDelegate: NativeDelegate?
  /// A permission prompt can outlast the setting or server that requested it.
  private var generation = 0
  private var pageUnread: UInt32?

  init(onOpen: ((_ show: Bool) -> Void)? = nil) {
    self.onOpen = onOpen
    super.init()
    UNUserNotificationCenter.current().delegate = self
    #if os(iOS)
      receiveSceneResponse()
    #else
      NotificationCategory.register()
    #endif
    NotificationCenter.default.addObserver(
      self, selector: #selector(collectDelivered),
      name: NativeApplication.didBecomeActiveNotification, object: nil)
  }

  func authorized(ask: Bool) async throws -> Bool {
    let current = generation
    let center = UNUserNotificationCenter.current()
    var status = await center.notificationSettings().authorizationStatus
    guard current == generation else { throw Unavailable() }
    if status == .notDetermined && ask {
      _ = try await center.requestAuthorization(options: [.alert, .sound, .badge])
      status = await center.notificationSettings().authorizationStatus
    }
    guard current == generation else { throw Unavailable() }
    return Self.allowed(status)
  }

  private static func allowed(_ status: UNAuthorizationStatus) -> Bool {
    #if os(iOS)
      if status == .ephemeral { return true }
    #endif
    return status == .authorized || status == .provisional
  }

  /// The shell checks the device opt-in. Badge permission is independent
  /// of alerts; never request it here, including after a settings change.
  func setUnreadCount(_ count: UInt32) async throws {
    let current = generation
    let center = UNUserNotificationCenter.current()
    let settings = await center.notificationSettings()
    guard current == generation else { throw Unavailable() }
    let allowed = Self.allowed(settings.authorizationStatus) && settings.badgeSetting == .enabled
    let value = allowed ? count : 0
    pageUnread = value
    PreviewCrypto.updateBadge(.page(value))
    if #available(iOS 16, macOS 13, *) {
      try await center.setBadgeCount(Int(value))
    } else {
      legacyBadge(value)
    }
  }

  private func legacyBadge(_ count: UInt32) {
    #if os(macOS)
      application.dockTile.badgeLabel = count == 0 ? nil : String(count)
    #else
      if application.applicationIconBadgeNumber != Int(count) {
        application.applicationIconBadgeNumber = Int(count)
      }
    #endif
  }

  /// Ask for the current token on every sync, as Apple recommends.
  func token(ask: Bool) async throws -> PushToken {
    guard try await authorized(ask: ask) else { return PushToken() }
    let environment = try Self.environment()
    if appDelegate == nil { receivePushTokens() }
    tokens.reset()
    application.registerForRemoteNotifications()
    let token = try await tokens.next(within: Self.tokenTimeout)
    return PushToken(token: token, environment: environment)
  }

  /// Returns a new random nonce; from now on only its proof is kept.
  func expectProof() throws -> String {
    var bytes = [UInt8](repeating: 0, count: 32)
    guard SecRandomCopyBytes(kSecRandomDefault, bytes.count, &bytes) == errSecSuccess else {
      throw Unavailable()
    }
    let nonce = Self.hex(bytes)
    proofs.reset()
    expectedNonce = nonce
    return nonce
  }

  func proof() async throws -> String {
    // It may have come while the app was not in front.
    collectDelivered()
    return try await proofs.next(within: Self.proofTimeout)
  }

  func unregister() {
    generation += 1
    expectedNonce = nil
    tokens.reset()
    proofs.reset()
    application.unregisterForRemoteNotifications()
  }

  func clearPreview() throws {
    generation += 1
    pageUnread = nil
    pending.clear()
    let cleared = PreviewCrypto.clear()
    let center = UNUserNotificationCenter.current()
    center.removeAllDeliveredNotifications()
    if #available(iOS 16, macOS 13, *) {
      center.setBadgeCount(0, withCompletionHandler: nil)
    } else {
      legacyBadge(0)
    }
    guard cleared else { throw Unavailable() }
  }

  /// One at a time, until nil.
  func takeOpen() -> NotificationTarget? {
    pending.take()
  }

  // MARK: Challenges

  private func receive(_ challenge: Challenge) {
    guard challenge.nonce == expectedNonce else { return }
    expectedNonce = nil
    proofs.finish(.success(challenge.proof))
  }

  /// Takes the challenges out of Notification Center, where they land when
  /// the app is not in front.
  @objc private func collectDelivered() {
    Task {
      let center = UNUserNotificationCenter.current()
      var challenges: [String] = []
      for notification in await center.deliveredNotifications() {
        guard let challenge = Challenge(notification.request.content.userInfo) else { continue }
        challenges.append(notification.request.identifier)
        receive(challenge)
      }
      if !challenges.isEmpty {
        center.removeDeliveredNotifications(withIdentifiers: challenges)
      }
    }
  }

  /// On a Mac, show the local alert for a live event even when focused.
  /// Never present a second banner for a remote push or show a challenge.
  nonisolated func userNotificationCenter(
    _ center: UNUserNotificationCenter, willPresent notification: UNNotification,
    withCompletionHandler completionHandler: @escaping (UNNotificationPresentationOptions) -> Void
  ) {
    if let challenge = Challenge(notification.request.content.userInfo) {
      DispatchQueue.main.async { self.receive(challenge) }
    }
    // A late push can run the extension even for a foreground app. We
    // suppress its badge below; don't carry its increment into the next one.
    if notification.request.trigger is UNPushNotificationTrigger,
      notification.request.content.badge != nil
    {
      DispatchQueue.main.async {
        if let count = self.pageUnread { PreviewCrypto.updateBadge(.page(count)) }
      }
    }
    #if os(macOS)
      if notification.request.trigger == nil {
        completionHandler([.banner, .list, .sound])
        return
      }
    #endif
    completionHandler([])
  }

  /// The user tapped a notification or, on a Mac, responded in it. Either has
  /// already started the app.
  nonisolated func userNotificationCenter(
    _ center: UNUserNotificationCenter, didReceive response: UNNotificationResponse,
    withCompletionHandler completionHandler: @escaping () -> Void
  ) {
    guard let selection = Selection(response) else {
      completionHandler()
      return
    }
    DispatchQueue.main.async {
      self.receive(selection)
      completionHandler()
    }
  }

  private func receive(_ selection: Selection) {
    switch selection {
    case .challenge(let challenge):
      receive(challenge)
    case .open(let identifier, let target):
      if pending.add(target, from: identifier) { onOpen?(target.response == nil) }
    }
  }

  #if os(iOS)
    /// With the scene lifecycle, a cold launch can deliver the tap only in
    /// connectionOptions. Tao installs its scene delegate dynamically and
    /// forwards URLs but not responses. Observe the response while preserving
    /// the original method, including its window setup.
    private func receiveSceneResponse() {
      let selector = #selector(UISceneDelegate.scene(_:willConnectTo:options:))
      guard let type = NSClassFromString("TaoSceneDelegate"),
        let method = class_getInstanceMethod(type, selector)
      else { return }
      typealias Connect = @convention(c) (
        AnyObject, Selector, UIScene, UISceneSession, UIScene.ConnectionOptions
      ) -> Void
      let connect = unsafeBitCast(method_getImplementation(method), to: Connect.self)
      let observe: @convention(block) (
        AnyObject, UIScene, UISceneSession, UIScene.ConnectionOptions
      ) -> Void = { [weak self] delegate, scene, session, options in
        if let response = options.notificationResponse, let selection = Selection(response) {
          self?.receive(selection)
        }
        connect(delegate, selector, scene, session, options)
      }
      method_setImplementation(method, imp_implementationWithBlock(observe))
    }
  #endif

  // MARK: Push token

  /// Apple reports the push token to the app delegate only. Tauri's (from the
  /// `tao` crate) has no methods for it and no hook for plugins, so they are
  /// added to its class here. If it ever gets its own, those stay in place.
  private func receivePushTokens() {
    guard let delegate = application.delegate, let type = object_getClass(delegate) else { return }
    appDelegate = delegate
    let registered: @convention(block) (AnyObject, NativeApplication, NSData) -> Void = {
      [weak self] _, _, token in
      let text = Self.hex(token as Data)
      DispatchQueue.main.async { self?.tokens.finish(.success(text)) }
    }
    let failed: @convention(block) (AnyObject, NativeApplication, NSError) -> Void = {
      [weak self] _, _, _ in
      DispatchQueue.main.async { self?.tokens.finish(.failure(Unavailable())) }
    }
    class_addMethod(
      type,
      #selector(
        NativeDelegate.application(_:didRegisterForRemoteNotificationsWithDeviceToken:)),
      imp_implementationWithBlock(registered), "v@:@@")
    class_addMethod(
      type,
      #selector(
        NativeDelegate.application(_:didFailToRegisterForRemoteNotificationsWithError:)),
      imp_implementationWithBlock(failed), "v@:@@")
    #if os(macOS)
      // AppKit also delivers remote notifications directly to the app
      // delegate, including while another app is active.
      let received: @convention(block) (AnyObject, NSApplication, NSDictionary) -> Void = {
        [weak self] _, _, info in
        guard let payload = info as? [AnyHashable: Any], let challenge = Challenge(payload) else {
          return
        }
        DispatchQueue.main.async { self?.receive(challenge) }
      }
      class_addMethod(
        type, #selector(NSApplicationDelegate.application(_:didReceiveRemoteNotification:)),
        imp_implementationWithBlock(received), "v@:@@")
    #endif
    // The system looks up which methods a delegate has when it is set.
    application.delegate = nil
    application.delegate = delegate
  }

  #if os(macOS)
    static var supportsPush: Bool { (try? environment()) != nil }
  #endif

  /// Which push service issues this app's tokens. Only a development build
  /// uses the sandbox, and its embedded provisioning profile says so; an app
  /// from the App Store or TestFlight has no such profile.
  private static func environment() throws -> String {
    #if os(macOS)
      // Read the actual code signature, not a build-mode guess. A build
      // without this entitlement can still deliver local alerts.
      guard let task = SecTaskCreateFromSelf(nil),
        let value = SecTaskCopyValueForEntitlement(
          task, "com.apple.developer.aps-environment" as CFString, nil) as? String,
        value == "development" || value == "production"
      else { throw Unavailable() }
      return value == "development" ? "sandbox" : "production"
    #elseif targetEnvironment(simulator)
      return "sandbox"
    #else
      guard let url = Bundle.main.url(forResource: "embedded", withExtension: "mobileprovision"),
        let file = try? Data(contentsOf: url),
        // A property list inside a signed envelope.
        let start = file.range(of: Data("<?xml".utf8)),
        let end = file.range(of: Data("</plist>".utf8), in: start.lowerBound..<file.endIndex),
        let list = try? PropertyListSerialization.propertyList(
          from: file.subdata(in: start.lowerBound..<end.upperBound), format: nil),
        let entitlements = (list as? [String: Any])?["Entitlements"] as? [String: Any]
      else { return "production" }
      return entitlements["aps-environment"] as? String == "development" ? "sandbox" : "production"
    #endif
  }

  private nonisolated static func hex<Bytes: Sequence>(_ bytes: Bytes) -> String
  where Bytes.Element == UInt8 {
    bytes.map { String(format: "%02x", $0) }.joined()
  }
}

/// One value that arrives on its own time, before or after somebody waits.
@MainActor
private final class Pending<Value> {
  private var value: Value?
  private var waiter: CheckedContinuation<Value, Error>?

  /// Forgets an earlier value and lets an earlier waiter fail.
  func reset() {
    value = nil
    waiter?.resume(throwing: Unavailable())
    waiter = nil
  }

  func finish(_ result: Result<Value, Error>) {
    if let waiter = waiter {
      self.waiter = nil
      waiter.resume(with: result)
    } else {
      value = try? result.get()
    }
  }

  func next(within seconds: UInt64) async throws -> Value {
    if let value = value {
      self.value = nil
      return value
    }
    reset()
    let timeout = Task {
      try await Task.sleep(nanoseconds: seconds * 1_000_000_000)
      // Not cancelled, so the waiter is still this call's.
      try Task.checkCancellation()
      finish(.failure(Unavailable()))
    }
    defer { timeout.cancel() }
    return try await withCheckedThrowingContinuation { waiter = $0 }
  }
}

/// Requests to the notification gateway; the shell's Rust code names the URL.
/// Nothing is kept between them, and redirects are answers, not followed.
final class GatewayClient: NSObject, URLSessionTaskDelegate {
  private static let timeout: TimeInterval = 10
  /// In bytes. The longest answer carries a send token of up to 6147 and a
  /// revoke token of up to 259 characters.
  private static let maxBody = 16 * 1024

  private lazy var session: URLSession = {
    let configuration = URLSessionConfiguration.ephemeral
    configuration.timeoutIntervalForRequest = Self.timeout
    configuration.timeoutIntervalForResource = Self.timeout
    configuration.urlCache = nil
    configuration.urlCredentialStorage = nil
    configuration.httpCookieStorage = nil
    return URLSession(configuration: configuration, delegate: self, delegateQueue: nil)
  }()

  func send(_ request: GatewayRequest) async throws -> GatewayResponse {
    guard let url = URL(string: request.url), url.scheme == "https" else { throw Unavailable() }
    var http = URLRequest(url: url)
    http.httpMethod = request.method
    if let bearer = request.bearer {
      http.setValue("Bearer \(bearer)", forHTTPHeaderField: "Authorization")
    }
    if let body = request.body {
      http.setValue("application/json", forHTTPHeaderField: "Content-Type")
      http.httpBody = Data(body.utf8)
    }
    let (data, response) = try await session.data(for: http)
    guard let status = (response as? HTTPURLResponse)?.statusCode, data.count <= Self.maxBody else {
      throw Unavailable()
    }
    return GatewayResponse(status: status, body: String(decoding: data, as: UTF8.self))
  }

  func urlSession(
    _ session: URLSession, task: URLSessionTask,
    willPerformHTTPRedirection response: HTTPURLResponse, newRequest request: URLRequest,
    completionHandler: @escaping (URLRequest?) -> Void
  ) {
    completionHandler(nil)
  }
}
