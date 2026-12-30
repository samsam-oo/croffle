import Foundation
import SafariServices
import Tauri
import UIKit
import WebKit

private struct AppStoreArgs: Decodable {
  let id: String
}

private struct LinkArgs: Decodable {
  let kind: LinkKind
  let url: String
}

/// `Kind` in native/src/links.rs, which has checked the address.
private enum LinkKind: String, Decodable {
  case web
  case direct
  case app
}

/// Null follows the system.
private struct ThemeArgs: Decodable {
  let dark: Bool?
}

private struct HapticArgs: Decodable {
  let kind: Haptic
}

private struct UnreadArgs: Decodable {
  let count: UInt32
}

private struct KeyAnswer: Encodable {
  let key: String?
}

private struct OpenAnswer: Encodable {
  let target: NotificationTarget?
}

private enum Haptic: String, Decodable {
  case selection
  case lift
  case impact
  case success
}

/// The iOS side of the app shell. Called from the shell's Rust commands only;
/// the page cannot reach it directly.
///
/// Commands arrive on Tauri's IPC queue and do their work on the main queue,
/// in order. The shell awaits their answers without holding the main thread.
class CroffleIosPlugin: Plugin {
  /// Used on the main thread only.
  private var host: WebViewHost?
  /// Install before the first scene connects, not when its webview loads.
  private let push = MainActor.assumeIsolated { PushNotifications() }
  private let gateway = GatewayClient()

  /// Tauri calls this on the main thread, with the web view already in the
  /// view controller's view.
  @objc public override func load(webview: WKWebView) {
    MainActor.assumeIsolated {
      host = WebViewHost(webView: webview, viewController: manager.viewController)
      push.onOpen = { [weak webview] _ in
        webview?.evaluateJavaScript(
          "window.dispatchEvent(new Event('croffle-notification-open'))", completionHandler: nil)
      }
    }
  }

  @objc public func offerUpdate(_ invoke: Invoke) {
    guard let args = try? invoke.parseArgs(AppStoreArgs.self),
      let id = UInt64(args.id), id > 0,
      let listing = URL(string: "https://apps.apple.com/app/id\(id)")
    else {
      invoke.reject("invalid")
      return
    }
    DispatchQueue.main.async {
      guard let host = self.host else {
        invoke.reject("unavailable")
        return
      }
      // A dismissal or an unavailable App Store must not hold up the caller.
      host.offerUpdate(listing)
      invoke.resolve()
    }
  }

  @objc public func openLink(_ invoke: Invoke) {
    guard let args = try? invoke.parseArgs(LinkArgs.self), let url = URL(string: args.url) else {
      invoke.reject("invalid")
      return
    }
    DispatchQueue.main.async {
      // Like an update, neither a question nor an app holds up the caller.
      self.host?.open(url, as: args.kind)
      invoke.resolve()
    }
  }

  @objc public func setTheme(_ invoke: Invoke) {
    guard let args = try? invoke.parseArgs(ThemeArgs.self) else {
      invoke.reject("invalid")
      return
    }
    DispatchQueue.main.async { self.host?.show(dark: args.dark) }
    invoke.resolve()
  }

  @objc public func haptic(_ invoke: Invoke) {
    guard let args = try? invoke.parseArgs(HapticArgs.self) else {
      invoke.reject("invalid")
      return
    }
    // Answered only then, so that success means UIKit was asked to play it.
    DispatchQueue.main.async {
      if let host = self.host, host.play(args.kind) {
        invoke.resolve()
      } else {
        invoke.reject("not played")
      }
    }
  }

  @objc public func setUnreadCount(_ invoke: Invoke) {
    guard let args = try? invoke.parseArgs(UnreadArgs.self) else {
      invoke.reject("invalid")
      return
    }
    Task { @MainActor in
      do {
        try await push.setUnreadCount(args.count)
        invoke.resolve()
      } catch {
        invoke.reject("unavailable")
      }
    }
  }

  @objc public func pushToken(_ invoke: Invoke) {
    guard let args = try? invoke.parseArgs(PushTokenArgs.self) else {
      invoke.reject("invalid")
      return
    }
    answer(invoke) { try await $0.token(ask: args.ask) }
  }

  @objc public func expectProof(_ invoke: Invoke) {
    answer(invoke) { ExpectedProof(nonce: try $0.expectProof()) }
  }

  @objc public func proof(_ invoke: Invoke) {
    answer(invoke) { ReceivedProof(proof: try await $0.proof()) }
  }

  @objc public func unregisterPush(_ invoke: Invoke) {
    DispatchQueue.main.async {
      self.push.unregister()
      invoke.resolve()
    }
  }

  @objc public func previewKey(_ invoke: Invoke) {
    guard let args = try? invoke.parseArgs(PreviewKeyArgs.self) else {
      invoke.reject("invalid")
      return
    }
    // Keep key creation and deletion in IPC order on the same queue.
    DispatchQueue.main.async {
      do {
        invoke.resolve(KeyAnswer(key: try args.key()))
      } catch {
        invoke.reject("unavailable")
      }
    }
  }

  @objc public func clearPreview(_ invoke: Invoke) {
    DispatchQueue.main.async {
      do {
        try self.push.clearPreview()
        invoke.resolve()
      } catch {
        invoke.reject("unavailable")
      }
    }
  }

  @objc public func takeOpen(_ invoke: Invoke) {
    answer(invoke) { OpenAnswer(target: $0.takeOpen()) }
  }

  @objc public func gatewayRequest(_ invoke: Invoke) {
    guard let request = try? invoke.parseArgs(GatewayRequest.self) else {
      invoke.reject("invalid")
      return
    }
    Task {
      do {
        invoke.resolve(try await gateway.send(request))
      } catch {
        invoke.reject("unavailable")
      }
    }
  }

  /// Answers with the result of `work`; its error stays here.
  private func answer<Answer: Encodable>(
    _ invoke: Invoke, _ work: @escaping @MainActor (PushNotifications) async throws -> Answer
  ) {
    Task { @MainActor in
      do {
        invoke.resolve(try await work(push))
      } catch {
        invoke.reject("unavailable")
      }
    }
  }
}

/// Makes the web view behave like a native screen: its page holds still, and
/// everything around the page has the page's color and appearance.
@MainActor
private final class WebViewHost: NSObject, UIScrollViewDelegate {
  /// `--background` of the light and the dark theme in web/src/tokens.css:
  /// oklch(1 0 0) and oklch(0.194 0 0), in sRGB.
  private static let light = UIColor(red: 1, green: 1, blue: 1, alpha: 1)
  private static let dark = UIColor(red: 21 / 255, green: 21 / 255, blue: 21 / 255, alpha: 1)

  /// Shortest time between two haptics; one asked for sooner is dropped, not
  /// queued.
  private static let hapticInterval: DispatchTimeInterval = .milliseconds(100)

  private weak var webView: WKWebView?
  private weak var viewController: UIViewController?
  private var pendingListing: URL?
  /// Whether the system still looks for the app of a link.
  private var isLeaving = false
  /// The theme the user pinned. Without one the app follows the system. The
  /// web view takes it for the system's, and so do its pages.
  private var isDark: Bool?

  private let selection = UISelectionFeedbackGenerator()
  /// Hard and at full strength, to be felt by a finger that rests on the
  /// screen; the selection tick is too faint for that.
  private let lift = UIImpactFeedbackGenerator(style: .rigid)
  private let impact = UIImpactFeedbackGenerator(style: .light)
  private let notification = UINotificationFeedbackGenerator()
  private var lastHaptic: DispatchTime?

  init(webView: WKWebView, viewController: UIViewController?) {
    self.webView = webView
    self.viewController = viewController
    super.init()

    let scrollView = webView.scrollView
    scrollView.bounces = false
    scrollView.alwaysBounceVertical = false
    scrollView.alwaysBounceHorizontal = false
    scrollView.bouncesZoom = false
    scrollView.showsVerticalScrollIndicator = false
    scrollView.showsHorizontalScrollIndicator = false
    // The page keeps clear of the safe areas itself (viewport-fit=cover).
    scrollView.contentInsetAdjustmentBehavior = .never
    // The page closes the keyboard on a swipe itself, except where the swipe
    // scrolls a long draft or a popup; on drag, any would close it.
    scrollView.keyboardDismissMode = .interactive
    scrollView.delegate = self

    applyTheme()
    // While the app starts, the web view may not be in its window yet.
    NotificationCenter.default.addObserver(
      self, selector: #selector(didBecomeActive),
      name: UIApplication.didBecomeActiveNotification, object: nil)
  }

  @objc private func didBecomeActive() {
    applyTheme()
    if let listing = pendingListing {
      pendingListing = nil
      offerUpdate(listing)
    }
  }

  func offerUpdate(_ listing: URL) {
    // The engine can answer before the first window becomes active.
    if UIApplication.shared.applicationState == .inactive {
      pendingListing = listing
      return
    }
    guard let presenter = uncovered() else { return }

    let alert = UIAlertController(
      title: localized("Update Croffle?", "Croffle 앱을 업데이트할까요?"),
      message: localized(
        "This server needs a newer version of Croffle.",
        "이 서버를 쓰려면 더 새로운 버전의 Croffle 앱이 필요해요."),
      preferredStyle: .alert)
    alert.addAction(UIAlertAction(title: localized("Cancel", "취소"), style: .cancel))
    alert.addAction(
      UIAlertAction(title: localized("Open App Store", "App Store 열기"), style: .default) { _ in
        UIApplication.shared.open(listing)
      })
    presenter.present(alert, animated: true)
  }

  /// The page's own view controller while the app is in front and nothing is
  /// presented over it. It is the topmost one then.
  private func uncovered() -> UIViewController? {
    guard let controller = viewController,
      controller.viewIfLoaded?.window?.windowScene?.activationState == .foregroundActive,
      controller.presentedViewController == nil, !controller.isBeingDismissed
    else { return nil }
    return controller
  }

  /// Opens a link of the page. The second tap of two finds the page covered
  /// by what the first one opened, and does nothing.
  func open(_ url: URL, as kind: LinkKind) {
    guard !isLeaving, let presenter = uncovered() else { return }
    switch kind {
    case .web:
      // It takes nothing but http and https, as this kind does.
      let safari = SFSafariViewController(url: url)
      safari.overrideUserInterfaceStyle = presenter.overrideUserInterfaceStyle
      presenter.present(safari, animated: true)
    case .direct:
      leave(to: url)
    case .app:
      let address = url.absoluteString
      let shown = address.count > 200 ? String(address.prefix(200)) + "…" : address
      let warning = localized(
        "Cancel if you don’t trust where this link came from.",
        "링크의 출처를 믿을 수 없다면 취소해 주세요.")
      let alert = UIAlertController(
        title: localized("Open another app?", "다른 앱을 열까요?"),
        message: "\(shown)\n\n\(warning)",
        preferredStyle: .alert)
      alert.addAction(UIAlertAction(title: localized("Cancel", "취소"), style: .cancel))
      alert.addAction(
        UIAlertAction(title: localized("Open", "열기"), style: .default) { [weak self] _ in
          self?.leave(to: url)
        })
      presenter.present(alert, animated: true)
    }
  }

  /// Hands `url` to the app registered for it, and says so if there is none.
  private func leave(to url: URL) {
    isLeaving = true
    UIApplication.shared.open(url, options: [:]) { [weak self] opened in
      guard let self = self else { return }
      self.isLeaving = false
      guard !opened, let presenter = self.uncovered() else { return }
      let alert = UIAlertController(
        title: localized("Couldn’t open the link", "링크를 열지 못했어요"),
        message: localized(
          "No app on this device opened it.", "이 기기에는 이 링크를 여는 앱이 없어요."),
        preferredStyle: .alert)
      alert.addAction(UIAlertAction(title: localized("OK", "확인"), style: .default))
      presenter.present(alert, animated: true)
    }
  }

  func show(dark: Bool?) {
    isDark = dark
    applyTheme()
  }

  /// A color that changes with the system's appearance.
  private nonisolated static func adaptive(light: UIColor, dark: UIColor) -> UIColor {
    UIColor { $0.userInterfaceStyle == .dark ? dark : light }
  }

  /// Gives the screen around the page the page's background, and the status
  /// bar, the keyboard, and system dialogs its light or dark appearance.
  @objc private func applyTheme() {
    guard let webView = webView else { return }
    let style: UIUserInterfaceStyle
    let color: UIColor
    switch isDark {
    case true?:
      style = .dark
      color = Self.dark
    case false?:
      style = .light
      color = Self.light
    case nil:
      style = .unspecified
      color = Self.adaptive(light: Self.light, dark: Self.dark)
    }

    let window = webView.window
    window?.overrideUserInterfaceStyle = style
    viewController?.overrideUserInterfaceStyle = style

    window?.backgroundColor = color
    webView.superview?.backgroundColor = color
    webView.backgroundColor = color
    webView.underPageBackgroundColor = color
    webView.scrollView.backgroundColor = color
  }

  /// Asks UIKit to play `haptic` while the app is in front, and returns
  /// whether it did. The system's haptics setting still applies; UIKit does
  /// not tell whether the device then plays it.
  func play(_ haptic: Haptic) -> Bool {
    guard webView?.window?.windowScene?.activationState == .foregroundActive else { return false }
    let now = DispatchTime.now()
    if let lastHaptic, now < lastHaptic + Self.hapticInterval { return false }
    lastHaptic = now

    switch haptic {
    case .selection: selection.selectionChanged()
    case .lift: lift.impactOccurred(intensity: 1)
    case .impact: impact.impactOccurred()
    case .success: notification.notificationOccurred(.success)
    }
    return true
  }

  // MARK: UIScrollViewDelegate

  func scrollViewDidScroll(_ scrollView: UIScrollView) {
    holdStill(scrollView)
  }

  func scrollViewDidEndZooming(_ scrollView: UIScrollView, with view: UIView?, atScale scale: CGFloat) {
    holdStill(scrollView)
  }

  /// Undoes a pan of the whole page along each axis on which it fits the
  /// screen. The keyboard adds room to pan there, and WebKit pans to a focused
  /// field, but the page already lays itself out above the keyboard. While
  /// pinch-zoomed the page pans freely; lists inside it have scroll views of
  /// their own.
  private func holdStill(_ scrollView: UIScrollView) {
    guard !scrollView.isZooming, !scrollView.isZoomBouncing,
      scrollView.zoomScale <= scrollView.minimumZoomScale + 0.01
    else { return }
    var offset = scrollView.contentOffset
    // One point of tolerance for a rounded page size.
    if scrollView.contentSize.width <= scrollView.bounds.width + 1 { offset.x = 0 }
    if scrollView.contentSize.height <= scrollView.bounds.height + 1 { offset.y = 0 }
    if offset != scrollView.contentOffset { scrollView.contentOffset = offset }
  }
}

@_cdecl("init_plugin_croffle_ios")
public func initPlugin() -> Plugin {
  return CroffleIosPlugin()
}
