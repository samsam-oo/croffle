import CryptoKit
import Foundation
import Security
import UserNotifications

/// The app's own words, in the language of the system for this app. The
/// notification extension has only this file, and no choice from the page.
func localized(_ english: String, _ korean: String) -> String {
  let language = Locale.preferredLanguages.first ?? ""
  return language == "ko" || language.hasPrefix("ko-") ? korean : english
}

struct PreviewAlert: Decodable {
  /// In place of a chat: the approvals and questions that linked channels
  /// wait for.
  private static let channelApprovals = "0"
  static let inbox = "inbox"

  /// Present only for a question the engine lets the user answer from the
  /// alert alone.
  struct Question: Decodable {
    let requestID: String
    let mode: String

    private enum CodingKeys: String, CodingKey {
      case mode
      case requestID = "request_id"
    }
  }

  let kind: String
  let sessionID: String
  let binding: String
  let title: String?
  let body: String?
  let scheduled: Bool?
  let question: Question?
  /// A request to approve or deny in the app, never in the alert.
  let approval: Bool?

  private enum CodingKeys: String, CodingKey {
    case kind, binding, title, body, scheduled, question, approval
    case sessionID = "session_id"
  }

  var valid: Bool {
    guard kind == "reply_finished" || kind == "answer_needed",
      PreviewCrypto.hex(binding, length: 32)
    else { return false }
    if sessionID == Self.inbox {
      guard kind == "answer_needed", approval != true, question == nil else { return false }
    } else {
      guard let number = Int64(sessionID), String(number) == sessionID,
        number > 0
          || (sessionID == Self.channelApprovals && kind == "answer_needed" && question == nil)
      else { return false }
    }
    if kind == "answer_needed" {
      guard scheduled != true, approval != true || question == nil,
        question.map({ PreviewCrypto.hex($0.requestID, length: 32) }) ?? true
      else { return false }
    } else if question != nil || approval == true {
      return false
    }
    // With previews off we still authenticate the route, but not half a preview.
    guard let title, let body else { return title == nil && body == nil }
    return Self.visible(title, limit: 96) && Self.visible(body, limit: 120)
  }

  /// Without a preview, never offer to answer what the user cannot see.
  func show(in content: UNMutableNotificationContent) {
    if sessionID == Self.inbox {
      content.title = title ?? "Croffle"
      content.body = body ?? localized("Review your Inbox.", "받은 알림을 확인해 주세요.")
      content.subtitle = ""
      content.categoryIdentifier = ""
      return
    }
    guard let title, let body else { return }
    content.title = title
    content.body = body
    #if os(macOS)
      let label: (String, String)?
      if kind == "answer_needed" {
        label = approval == true ? ("Approval needed", "승인 필요") : ("Answer needed", "답변 필요")
      } else {
        label = scheduled == true ? ("Scheduled", "예약") : nil
      }
      content.subtitle = ""
      // The engine's fallback for unsafe text has the label as its body.
      if let (english, korean) = label, body != english, body != korean {
        // Written in the language chosen in the app, maybe not the system's.
        let separator = " · "
        let sent = [english, korean].first { title.hasSuffix(separator + $0) }
        content.title = sent ?? localized(english, korean)
        content.subtitle =
          sent.map { String(title.dropLast(separator.count + $0.count)) } ?? title
      }
      content.categoryIdentifier = category.rawValue
    #endif
  }

  /// Whether the user saw exactly this alert. An intact envelope does not
  /// prove that the extension ran: a relay chooses the text around it.
  func isShown(in content: UNNotificationContent) -> Bool {
    let expected = UNMutableNotificationContent()
    show(in: expected)
    return title != nil && content.title == expected.title && content.body == expected.body
      && content.subtitle == expected.subtitle
      && content.categoryIdentifier == expected.categoryIdentifier
  }

  private var category: NotificationCategory {
    guard kind == "answer_needed" else { return .reply }
    if approval == true { return .review }
    switch question?.mode {
    case "text": return .answer
    case "boolean": return .decide
    default: return .open
    }
  }

  private static func visible(_ text: String, limit: Int) -> Bool {
    let scalars = text.unicodeScalars
    return !scalars.isEmpty && scalars.count <= limit && scalars.allSatisfy { scalar in
      let properties = scalar.properties
      switch properties.generalCategory {
      case .control, .format, .lineSeparator, .paragraphSeparator: return false
      default: return !properties.isDefaultIgnorableCodePoint
      }
    }
  }
}

enum NotificationAction: String, CaseIterable {
  case reply, answer, yes, no, open
}

/// What an alert offers besides a click. Only the Mac registers these.
enum NotificationCategory: String, CaseIterable, Sendable {
  case reply = "croffle.reply"
  case answer = "croffle.answer"
  case decide = "croffle.decide"
  case open = "croffle.open"
  /// An approval: decided only where all of it can be read.
  case review = "croffle.review"

  #if os(macOS)
    /// Also covers alerts the extension shows while the app is closed: the
    /// system remembers the categories of the last launch, and its language.
    static func register() {
      let categories = allCases.map {
        UNNotificationCategory(
          identifier: $0.rawValue, actions: $0.actions, intentIdentifiers: [], options: [])
      }
      UNUserNotificationCenter.current().setNotificationCategories(Set(categories))
    }

    var actions: [UNNotificationAction] {
      switch self {
      case .reply:
        return [
          Self.input(
            .reply, title: localized("Reply", "답장"), placeholder: localized("Message", "메시지"))
        ]
      case .answer:
        return [
          Self.input(
            .answer, title: localized("Answer", "답변"),
            placeholder: localized("Your answer", "내 답변"))
        ]
      case .decide:
        return [
          Self.button(.yes, title: localized("Yes", "예")),
          Self.button(.no, title: localized("No", "아니요")),
        ]
      case .open:
        return [
          Self.button(.open, title: localized("Open Chat", "채팅 열기"), options: [.foreground])
        ]
      case .review:
        return [Self.button(.open, title: localized("Review", "확인"), options: [.foreground])]
      }
    }

    private static func input(
      _ action: NotificationAction, title: String, placeholder: String
    ) -> UNNotificationAction {
      UNTextInputNotificationAction(
        identifier: action.rawValue, title: title, options: [.authenticationRequired],
        textInputButtonTitle: localized("Send", "보내기"), textInputPlaceholder: placeholder)
    }

    private static func button(
      _ action: NotificationAction, title: String,
      options: UNNotificationActionOptions = [.authenticationRequired]
    ) -> UNNotificationAction {
      UNNotificationAction(identifier: action.rawValue, title: title, options: options)
    }
  #endif
}

/// What the user typed or chose in the alert itself.
struct NotificationResponse: Encodable, Equatable, Sendable {
  let type: String
  var requestID: String?
  var text: String?
  var value: Bool?

  private enum CodingKeys: String, CodingKey {
    case type, text, value
    case requestID = "request_id"
  }
}

/// Only a route and the user's own response survive an alert. Never carry its
/// title or body into the webview.
struct NotificationTarget: Encodable, Equatable, Sendable {
  let binding: String
  let sessionID: String
  var response: NotificationResponse?

  private enum CodingKeys: String, CodingKey {
    case binding, response
    case sessionID = "session_id"
  }
}

/// The trusted side of a delivered alert. `category` is nil unless the alert
/// is known to have offered it.
struct NotificationRoute {
  let binding: String
  let sessionID: String
  let category: NotificationCategory?
  let requestID: String?

  /// Nil for an action this alert did not offer, or an empty text.
  func target(action: String, text: String?) -> NotificationTarget? {
    var target = NotificationTarget(binding: binding, sessionID: sessionID)
    if action == UNNotificationDefaultActionIdentifier { return target }
    guard sessionID != PreviewAlert.inbox else { return nil }
    let typed = text.flatMap { text in
      text.contains(where: { !$0.isWhitespace }) ? text : nil
    }
    switch (category, NotificationAction(rawValue: action)) {
    case (.open?, .open?), (.review?, .open?):
      return target
    case (.reply?, .reply?):
      guard let typed else { return nil }
      target.response = NotificationResponse(type: "reply", text: typed)
    case (.answer?, .answer?):
      guard let requestID, let typed else { return nil }
      target.response = NotificationResponse(type: "answer", requestID: requestID, text: typed)
    case (.decide?, let action?) where action == .yes || action == .no:
      guard let requestID else { return nil }
      target.response = NotificationResponse(
        type: "answer", requestID: requestID, value: action == .yes)
    default:
      return nil
    }
    return target
  }
}

/// Waits for the page, in memory only. Every response is handed over once and
/// in order; of plain taps only the latest matters.
struct TargetQueue {
  private var targets: [NotificationTarget] = []
  private var lastOpened: String?

  /// Returns whether there is something new to take.
  mutating func add(_ target: NotificationTarget, from identifier: String) -> Bool {
    if target.response == nil {
      // A scene connection and the notification delegate can report the
      // same tap.
      guard identifier != lastOpened else { return false }
      lastOpened = identifier
      targets.removeAll { $0.response == nil }
    }
    targets.append(target)
    return true
  }

  mutating func take() -> NotificationTarget? {
    targets.isEmpty ? nil : targets.removeFirst()
  }

  mutating func clear() {
    targets.removeAll()
  }
}

/// Belongs to the preview key, not to a chat or a server name. A live total
/// replaces the estimate but keeps a short replay window, even at zero.
private struct BadgeState: Codable {
  private(set) var count: UInt32 = 0
  private var recent: [String] = []
  private var revision = UUID()

  mutating func replace(with count: UInt32) {
    self.count = count
    // Invalidate an extension that's still processing an earlier snapshot.
    revision = UUID()
  }

  mutating func receive(_ id: String) -> Bool {
    // The authenticated ID is already an opaque digest. Keep 128 bits.
    let fingerprint = String(id.prefix(32))
    guard !recent.contains(fingerprint) else { return false }
    if recent.count == 64 { recent.removeFirst() }
    recent.append(fingerprint)
    if count < .max { count += 1 }
    return true
  }
}

enum BadgeUpdate {
  case page(UInt32)
  case push(UNMutableNotificationContent)

  /// Show an authenticated preview even when the badge can't be saved.
  /// Only a newly accepted reply may change the badge on a delivered alert.
  fileprivate func apply(record: Data, previous: Data?, save: (Data) -> Bool) {
    var state = previous.flatMap { try? JSONDecoder().decode(BadgeState.self, from: $0) }
      ?? BadgeState()
    switch self {
    case .page(let count):
      state.replace(with: count)
    case .push(let content):
      let info = content.userInfo
      guard let alert = PreviewCrypto.open(info, record: record) else { return }
      alert.show(in: content)
      guard alert.kind == "reply_finished", let id = info["id"] as? String,
        state.receive(id)
      else { return }
    }
    guard let data = try? JSONEncoder().encode(state), save(data) else { return }
    if case .push(let content) = self { content.badge = NSNumber(value: state.count) }
  }
}

#if os(macOS)
  /// Where the Mac keeps the preview record: a file only this user can open,
  /// in the container that the signed app shares with its extension. Only the
  /// app writes the key. Both can update the badge attribute. Never the Keychain.
  struct PreviewFile {
    struct Failure: Error {}

    static let folder = "Notification Preview"
    static let name = "preview.v1"
    static let draft = "preview.v1.new"

    let container: URL

    /// Nil unless the code signature has the team's own app group. Any other
    /// build must not even look at the container: the system would ask the
    /// user about it.
    static var shared: PreviewFile? {
      guard let task = SecTaskCreateFromSelf(nil),
        let team = SecTaskCopyValueForEntitlement(
          task, "com.apple.developer.team-identifier" as CFString, nil) as? String,
        !team.isEmpty,
        let groups = SecTaskCopyValueForEntitlement(
          task, "com.apple.security.application-groups" as CFString, nil) as? [String]
      else { return nil }
      let group = team + ".app.croffle.client.notifications"
      guard groups.contains(group),
        let container = FileManager.default.containerURL(
          forSecurityApplicationGroupIdentifier: group)
      else { return nil }
      return PreviewFile(container: container)
    }

    /// Nil if there is no record. A record that others could read or replace
    /// is an error, not a record.
    func read() throws -> Data? {
      try withRecord { _, record in record }
    }

    /// An attribute on the private file goes away with its key, even if an
    /// old extension still has that file open during replacement.
    func updateBadge(_ update: BadgeUpdate) {
      _ = try? withRecord { file, record in
        let name = "app.croffle.client.badge.v1"
        // The descriptor is closed immediately after this operation.
        let locked = flock(file, LOCK_EX) == 0
        var bytes = Data(count: 4096)
        let length = bytes.withUnsafeMutableBytes {
          fgetxattr(file, name, $0.baseAddress, $0.count, 0, 0)
        }
        let previous = length < 0 ? nil : bytes.prefix(length)
        update.apply(record: record, previous: previous) { data in
          locked && data.withUnsafeBytes {
            fsetxattr(file, name, $0.baseAddress, $0.count, 0, 0) == 0
          } && Self.isPrivate(file, type: S_IFREG)
        }
      }
    }

    private func withRecord<T>(_ use: (Int32, Data) -> T) throws -> T? {
      guard let folder = try openFolder() else { return nil }
      defer { close(folder) }
      guard Self.isPrivate(folder, type: S_IFDIR) else { throw Failure() }
      let file = openat(folder, Self.name, O_RDONLY | O_NOFOLLOW | O_NONBLOCK | O_CLOEXEC)
      if file < 0, errno == ENOENT { return nil }
      guard file >= 0 else { throw Failure() }
      defer { close(file) }
      guard Self.isPrivate(file, type: S_IFREG) else { throw Failure() }
      // One byte more than a record, to notice a longer file.
      var record = Data(count: 97)
      let count = record.withUnsafeMutableBytes { Darwin.read(file, $0.baseAddress, $0.count) }
      guard count == 96 else { throw Failure() }
      return use(file, record.prefix(96))
    }

    /// Readers see the previous record or all of this one.
    func write(_ record: Data) throws {
      try FileManager.default.createDirectory(
        at: container, withIntermediateDirectories: true, attributes: [.posixPermissions: 0o700])
      guard let folder = try openFolder(create: true) else { throw Failure() }
      defer { close(folder) }
      guard Self.isPrivate(folder, type: S_IFDIR), Self.delete(Self.draft, in: folder) else {
        throw Failure()
      }
      // The key belongs to this Mac only.
      var url = container.appendingPathComponent(Self.folder, isDirectory: true)
      var values = URLResourceValues()
      values.isExcludedFromBackup = true
      try url.setResourceValues(values)

      let flags = O_WRONLY | O_CREAT | O_EXCL | O_NOFOLLOW | O_CLOEXEC
      let file = openat(folder, Self.draft, flags, 0o600)
      guard file >= 0 else { throw Failure() }
      let count = record.withUnsafeBytes { Darwin.write(file, $0.baseAddress, $0.count) }
      let saved = count == record.count && fsync(file) == 0
      close(file)
      guard saved, renameat(folder, Self.draft, folder, Self.name) == 0 else {
        _ = Self.delete(Self.draft, in: folder)
        throw Failure()
      }
      guard fsync(folder) == 0 else { throw Failure() }
    }

    /// Removes a link itself, never what it points to.
    func clear() -> Bool {
      do {
        guard let folder = try openFolder() else { return true }
        defer { close(folder) }
        return Self.delete(Self.name, in: folder) && Self.delete(Self.draft, in: folder)
          && fsync(folder) == 0
      } catch {
        return false
      }
    }

    /// Nil if it does not exist. The caller closes it.
    private func openFolder(create: Bool = false) throws -> Int32? {
      let flags = O_RDONLY | O_DIRECTORY | O_NOFOLLOW | O_CLOEXEC
      let root = Darwin.open(container.path, flags)
      if root < 0, errno == ENOENT { return nil }
      guard root >= 0 else { throw Failure() }
      defer { close(root) }
      if create, mkdirat(root, Self.folder, 0o700) != 0, errno != EEXIST { throw Failure() }
      let folder = openat(root, Self.folder, flags)
      if folder < 0, errno == ENOENT { return nil }
      guard folder >= 0 else { throw Failure() }
      return folder
    }

    private static func isPrivate(_ file: Int32, type: mode_t) -> Bool {
      var info = stat()
      guard fstat(file, &info) == 0, info.st_uid == geteuid(),
        info.st_mode & S_IFMT == type, info.st_mode & 0o077 == 0
      else { return false }
      return type == S_IFDIR || info.st_nlink == 1
    }

    private static func delete(_ name: String, in folder: Int32) -> Bool {
      unlinkat(folder, name, 0) == 0 || errno == ENOENT
    }
  }
#endif

/// One device-only item, never a dictionary of old pairing keys. Its secret
/// data is binding (32 ASCII bytes), origin digest (32 bytes), AES key (32
/// bytes). Only the app writes it; neither process caches it across opens.
/// It is in the Keychain on iOS and in `PreviewFile` on the Mac.
enum PreviewCrypto {
  #if os(macOS)
    /// The origin comes from the shell, not from the web page. Even a server
    /// supplying the previous server's binding must not get its key.
    static func key(binding: String, origin: String) throws -> String? {
      // Without the shared container only generic alerts: never a key that
      // the extension cannot read.
      guard let file = PreviewFile.shared else { return nil }
      return try key(binding: binding, origin: origin, in: file)
    }

    static func key(binding: String, origin: String, in file: PreviewFile) throws -> String {
      guard var record = identity(binding: binding, origin: origin) else {
        throw PreviewFile.Failure()
      }
      let current = try file.read()
      if let current, current.starts(with: record) {
        return encodeKey(current)
      }
      // Remove a previous identity first, so a failed write cannot leave a
      // former engine's previews enabled on the new pairing.
      if current != nil, !file.clear() { throw PreviewFile.Failure() }
      let key = SymmetricKey(size: .bits256)
      key.withUnsafeBytes { record.append(contentsOf: $0) }
      try file.write(record)
      return encodeKey(record)
    }

    @discardableResult
    static func clear() -> Bool {
      PreviewFile.shared?.clear() ?? true
    }

    private static func stored() -> Data? {
      guard let file = PreviewFile.shared else { return nil }
      return try? file.read()
    }

    static func updateBadge(_ update: BadgeUpdate) {
      PreviewFile.shared?.updateBadge(update)
    }
  #else
    private struct KeychainError: Error {
      let status: OSStatus
    }

    private static var query: [String: Any]? {
      // Only the push packaging steps install this value. In particular never
      // fall back to an unshared key.
      guard let group = Bundle.main.object(forInfoDictionaryKey: "CrofflePreviewKeychainGroup")
        as? String, group.hasSuffix(".app.croffle.client.notifications"), !group.contains("$")
      else { return nil }
      return [
        kSecClass as String: kSecClassGenericPassword,
        kSecAttrService as String: "app.croffle.client.notifications",
        kSecAttrAccount as String: "preview.v1",
        kSecAttrAccessGroup as String: group,
      ]
    }

    private static func read(_ query: [String: Any]) throws -> (record: Data, badge: Data?)? {
      var search = query
      search[kSecReturnData as String] = true
      search[kSecReturnAttributes as String] = true
      var result: CFTypeRef?
      let status = SecItemCopyMatching(search as CFDictionary, &result)
      if status == errSecItemNotFound { return nil }
      guard status == errSecSuccess, let item = result as? [String: Any],
        let data = item[kSecValueData as String] as? Data, data.count == 96
      else { throw KeychainError(status: status) }
      return (data, item[kSecAttrGeneric as String] as? Data)
    }

    /// Keep the count on the existing shared, device-only item. An extension
    /// may update only the exact snapshot it authenticated, never add an item
    /// or overwrite a newer page total. Older items get the attribute on sync.
    static func updateBadge(_ update: BadgeUpdate) {
      guard var query, let item = try? read(query) else { return }
      update.apply(record: item.record, previous: item.badge) { data in
        if case .push = update {
          guard let previous = item.badge else { return false }
          query[kSecAttrGeneric as String] = previous
        }
        let changes = [kSecAttrGeneric as String: data]
        return SecItemUpdate(query as CFDictionary, changes as CFDictionary) == errSecSuccess
      }
    }

    /// The origin comes from the shell, not from the web page. Even a server
    /// supplying the previous server's binding must not get its key.
    static func key(binding: String, origin: String) throws -> String? {
      guard let query else { return nil }
      guard var record = identity(binding: binding, origin: origin) else {
        throw KeychainError(status: errSecParam)
      }
      let current: Data?
      do {
        current = try read(query)?.record
      } catch let error as KeychainError where error.status == errSecMissingEntitlement {
        return nil
      }
      if let current, current.starts(with: record) {
        return encodeKey(current)
      }
      // Remove a previous identity first, so a failed write cannot leave a
      // former engine's previews enabled on the new pairing.
      if current != nil, !clear() { throw KeychainError(status: errSecNotAvailable) }
      let key = SymmetricKey(size: .bits256)
      key.withUnsafeBytes { record.append(contentsOf: $0) }
      var item = query
      item[kSecAttrAccessible as String] = kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly
      item[kSecValueData as String] = record
      item[kSecAttrGeneric as String] = try JSONEncoder().encode(BadgeState())
      let status = SecItemAdd(item as CFDictionary, nil)
      if status == errSecMissingEntitlement { return nil }
      guard status == errSecSuccess else { throw KeychainError(status: status) }
      return encodeKey(record)
    }

    @discardableResult
    static func clear() -> Bool {
      guard let query else { return true }
      let status = SecItemDelete(query as CFDictionary)
      // As in key(), a build without Keychain Sharing is generic-only.
      return status == errSecSuccess || status == errSecItemNotFound
        || status == errSecMissingEntitlement
    }

    private static func stored() -> Data? {
      guard let query else { return nil }
      return try? read(query)?.record
    }
  #endif

  /// What a record starts with, before its key.
  private static func identity(binding: String, origin: String) -> Data? {
    guard hex(binding, length: 32), !origin.isEmpty else { return nil }
    var record = Data(binding.utf8)
    record.append(contentsOf: SHA256.hash(data: Data(origin.utf8)))
    return record
  }

  static func open(_ info: [AnyHashable: Any]) -> PreviewAlert? {
    guard info["sealed"] != nil, let record = stored() else { return nil }
    return open(info, record: record)
  }

  fileprivate static func open(_ info: [AnyHashable: Any], record: Data) -> PreviewAlert? {
    return open(
      info, binding: String(decoding: record.prefix(32), as: UTF8.self),
      key: SymmetricKey(data: record.suffix(32)))
  }

  static func open(_ info: [AnyHashable: Any], binding: String, key: SymmetricKey) -> PreviewAlert? {
    guard let kind = info["kind"] as? String, kind == "reply_finished" || kind == "answer_needed",
      let id = info["id"] as? String, hex(id, length: 64),
      let sealed = info["sealed"] as? String, sealed.utf8.count == 2089, sealed.hasPrefix("v1."),
      hex(binding, length: 32), key.bitCount == 256
    else { return nil }

    // 12-byte nonce || 1536-byte padded JSON || 16-byte tag. No padding
    // characters on the wire, no alternate encodings of the last two bits.
    var encoded = Data(sealed.utf8.dropFirst(3))
    guard let last = encoded.last, "AQgw".utf8.contains(last) else { return nil }
    for i in encoded.indices {
      switch encoded[i] {
      case 45: encoded[i] = 43  // - to +
      case 95: encoded[i] = 47  // _ to /
      case 48...57, 65...90, 97...122: break
      default: return nil
      }
    }
    encoded.append(contentsOf: "==".utf8)
    let aad = Data("croffle.notification.v1:\(kind):\(id)".utf8)
    guard let bytes = Data(base64Encoded: encoded), bytes.count == 1564,
      let box = try? AES.GCM.SealedBox(combined: bytes),
      let data = try? AES.GCM.open(box, using: key, authenticating: aad),
      let alert = try? JSONDecoder().decode(PreviewAlert.self, from: data),
      alert.kind == kind, alert.binding == binding, alert.valid
    else { return nil }
    return alert
  }

  private static func encodeKey(_ record: Data) -> String {
    record.suffix(32).map { String(format: "%02x", $0) }.joined()
  }

  fileprivate static func hex(_ text: String, length: Int) -> Bool {
    text.utf8.count == length
      && text.utf8.allSatisfy { (48...57).contains($0) || (97...102).contains($0) }
  }
}
