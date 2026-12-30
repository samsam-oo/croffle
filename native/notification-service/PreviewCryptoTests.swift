import CryptoKit
import Foundation
import UserNotifications

@main
private enum PreviewCryptoTests {
  private static let key = SymmetricKey(data: Data(UInt8(0)..<32))
  private static let binding = String(repeating: "b", count: 32)
  private static let id = String(repeating: "a", count: 64)
  private static let requestID = String(repeating: "d", count: 32)
  private static let click = UNNotificationDefaultActionIdentifier

  static func main() throws {
    let fixture = try String(contentsOfFile: CommandLine.arguments[1], encoding: .ascii)
      .trimmingCharacters(in: .newlines)
    sharedEngineVector(fixture)
    rejectTampering(fixture)
    try routingWithoutPreview()
    try presentation()
    try rejectInvalidQuestions()
    try onlyShownAlertsOfferActions()
    offeredActionsAreTheOnlyOnesAccepted()
    try responses()
    queueKeepsEveryResponse()
    unsignedBuildHasNoKey(fixture)
    try keyFile()
  }

  /// As in an ad hoc app: generic alerts, no error and no container access.
  private static func unsignedBuildHasNoKey(_ fixture: String) {
    precondition(PreviewFile.shared == nil && PreviewCrypto.clear())
    let key = try? PreviewCrypto.key(binding: binding, origin: "https://a.example")
    precondition(key == nil)
    let info = ["kind": "reply_finished", "id": id, "sealed": fixture]
    precondition(PreviewCrypto.open(info) == nil)
  }

  private static func keyFile() throws {
    let files = FileManager.default
    let root = files.temporaryDirectory.appendingPathComponent(UUID().uuidString)
    try files.createDirectory(at: root, withIntermediateDirectories: false)
    defer { try? files.removeItem(at: root) }
    // As before the first use, the container itself is missing.
    let file = PreviewFile(container: root.appendingPathComponent("group"))
    let folder = file.container.appendingPathComponent(PreviewFile.folder)
    let path = folder.appendingPathComponent(PreviewFile.name).path
    let draft = folder.appendingPathComponent(PreviewFile.draft).path
    func key(_ binding: String, _ origin: String) throws -> String {
      try PreviewCrypto.key(binding: binding, origin: origin, in: file)
    }
    func mode(_ path: String) throws -> Int? {
      try files.attributesOfItem(atPath: path)[.posixPermissions] as? Int
    }
    func refused() -> Bool {
      do {
        _ = try file.read()
        return false
      } catch {
        return true
      }
    }

    let missing = try file.read()
    precondition(missing == nil && file.clear())
    try badges(in: file)
    let first = try key(binding, "https://a.example")
    let again = try key(binding, "https://a.example")
    precondition(first.utf8.count == 64 && again == first)
    let modes = [try mode(folder.path), try mode(path)]
    precondition(modes == [0o700, 0o600])

    // Another server or pairing never gets the previous key.
    let server = try key(binding, "https://b.example")
    let pairing = try key(String(repeating: "c", count: 32), "https://b.example")
    precondition(Set([first, server, pairing]).count == 3)
    let record = try file.read()!
    precondition(record.count == 96 && record.starts(with: Data(repeating: 99, count: 32)))
    let invalid = try? key("../b", "https://b.example")
    precondition(invalid == nil)

    // What an interrupted write left does not block the next one.
    try Data([1]).write(to: URL(fileURLWithPath: draft))
    try file.write(record)
    let rewritten = try file.read()
    precondition(rewritten == record && !files.fileExists(atPath: draft))

    try files.setAttributes([.posixPermissions: 0o644], ofItemAtPath: path)
    precondition(refused())
    try files.setAttributes([.posixPermissions: 0o600], ofItemAtPath: path)
    let other = root.appendingPathComponent("other").path
    try files.linkItem(atPath: path, toPath: other)
    precondition(refused())
    precondition(file.clear() && files.fileExists(atPath: other))
    try files.createSymbolicLink(atPath: path, withDestinationPath: other)
    precondition(refused())
    precondition(file.clear() && files.fileExists(atPath: other))
    let cleared = try file.read()
    precondition(cleared == nil)

    // A record of the wrong size, then a link in place of the folder.
    for size in [95, 97] {
      try file.write(Data(count: size))
      precondition(refused())
    }
    precondition(file.clear())
    try files.moveItem(atPath: folder.path, toPath: root.appendingPathComponent("moved").path)
    try files.createSymbolicLink(
      atPath: folder.path, withDestinationPath: root.appendingPathComponent("moved").path)
    precondition(refused() && !file.clear())
    let linked = try? key(binding, "https://a.example")
    precondition(linked == nil)
  }

  private static func sharedEngineVector(_ fixture: String) {
    // Plaintext routing keys, even when present, must not win over sealed ones.
    let info = [
      "kind": "reply_finished", "id": id, "sealed": fixture,
      "session_id": "1", "binding": String(repeating: "c", count: 32),
    ]
    let alert = PreviewCrypto.open(info, binding: binding, key: key)
    precondition(alert?.sessionID == "9007199254740993" && alert?.binding == binding)
    precondition(alert?.title == "Sample" && alert?.body == "Hello, 세계!")
  }

  private static func rejectTampering(_ fixture: String) {
    var info = ["kind": "reply_finished", "id": id, "sealed": fixture]
    let other = String(repeating: "c", count: 32)
    precondition(PreviewCrypto.open(info, binding: other, key: key) == nil)
    let wrongKey = SymmetricKey(data: Data(repeating: 1, count: 32))
    precondition(PreviewCrypto.open(info, binding: binding, key: wrongKey) == nil)
    info["kind"] = "answer_needed"
    precondition(PreviewCrypto.open(info, binding: binding, key: key) == nil)
    info["kind"] = "reply_finished"
    info["id"] = String(repeating: "b", count: 64)
    precondition(PreviewCrypto.open(info, binding: binding, key: key) == nil)
    info["id"] = id
    for offset in [3, 40, 2080] {  // nonce, ciphertext, tag
      var bytes = Array(fixture.utf8)
      bytes[offset] = bytes[offset] == 65 ? 66 : 65
      info["sealed"] = String(decoding: bytes, as: UTF8.self)
      precondition(PreviewCrypto.open(info, binding: binding, key: key) == nil)
    }
    info["sealed"] = String(fixture.dropLast())
    precondition(PreviewCrypto.open(info, binding: binding, key: key) == nil)
  }

  /// Seals and opens an alert as a push would carry it.
  private static func open(_ kind: String, _ extra: [String: Any]) throws -> PreviewAlert? {
    let info = try envelope(kind, extra, id: id)
    return PreviewCrypto.open(info, binding: binding, key: key)
  }

  private static func envelope(
    _ kind: String, _ extra: [String: Any], id: String
  ) throws -> [String: String] {
    var fields: [String: Any] = ["session_id": "7", "binding": binding, "kind": kind]
    fields.merge(extra) { _, new in new }
    var data = try JSONSerialization.data(withJSONObject: fields)
    data.append(Data(repeating: 32, count: 1536 - data.count))
    let aad = Data("croffle.notification.v1:\(kind):\(id)".utf8)
    let box = try AES.GCM.seal(data, using: key, authenticating: aad)
    let encoded = box.combined!.base64EncodedString()
      .replacingOccurrences(of: "+", with: "-").replacingOccurrences(of: "/", with: "_")
      .replacingOccurrences(of: "=", with: "")
    return ["kind": kind, "id": id, "sealed": "v1." + encoded]
  }

  private static func badges(in file: PreviewFile) throws {
    var record = Data(binding.utf8)
    record.append(Data(count: 32))
    key.withUnsafeBytes { record.append(contentsOf: $0) }
    try file.write(record)
    func deliver(_ info: [String: String]) -> UNMutableNotificationContent {
      let content = UNMutableNotificationContent()
      content.userInfo = info
      file.updateBadge(.push(content))
      return content
    }
    let text = ["title": "Ada", "body": "Done"]
    let first = try envelope("reply_finished", text, id: id)
    let second = try envelope("reply_finished", text, id: String(repeating: "b", count: 64))
    let third = try envelope("reply_finished", text, id: String(repeating: "c", count: 64))
    let question = try envelope("answer_needed", text, id: id)
    let approval = try envelope("answer_needed", ["approval": true], id: id)
    file.updateBadge(.page(4))
    precondition(deliver(question).badge == nil && deliver(approval).badge == nil)
    var forged = question
    forged["kind"] = "reply_finished"
    precondition(deliver(forged).badge == nil)
    let shown = deliver(first)
    precondition(shown.badge == 5 && shown.categoryIdentifier == "croffle.reply")
    precondition(deliver(first).badge == nil && deliver(second).badge == 6)
    file.updateBadge(.page(0))
    precondition(deliver(first).badge == nil && deliver(third).badge == 1)

    // Removal and replacement can't import an earlier total or authorize
    // the old sender, even if the new server chose the same binding.
    precondition(file.clear() && deliver(first).badge == nil)
    record[95] ^= 1
    try file.write(record)
    precondition(deliver(first).badge == nil)
    record[95] ^= 1
    try file.write(record)
    precondition(deliver(first).badge == 1)
    file.updateBadge(.page(.max))
    precondition(deliver(second).badge == NSNumber(value: UInt32.max))
    precondition(file.clear())
  }

  private static func routingWithoutPreview() throws {
    func open(session: String, body: String? = nil) throws -> PreviewAlert? {
      var fields = ["session_id": session]
      fields["body"] = body
      if body != nil { fields["title"] = "Sample" }
      return try Self.open("answer_needed", fields)
    }
    let route = try open(session: "7")
    precondition(route?.sessionID == "7" && route?.title == nil && route?.body == nil)
    let invalid = try open(session: "../7")
    precondition(invalid == nil)
    let full = String(repeating: "한", count: 120)
    let preview = try open(session: "7", body: full)
    precondition(preview?.body == full)
    let oversized = try open(session: "7", body: full + "a")
    precondition(oversized == nil)
    let invisible = try open(session: "7", body: "left\u{202E}right")
    precondition(invisible == nil)
  }

  private static func question(_ mode: String) -> [String: Any] {
    ["request_id": requestID, "mode": mode]
  }

  private static func presentation() throws {
    func check(
      _ kind: String, _ extra: [String: Any], title: String, subtitle: String, category: String
    ) throws {
      var fields: [String: Any] = ["body": "Text"]
      fields.merge(extra) { _, new in new }
      let alert = try open(kind, fields)!
      let content = UNMutableNotificationContent()
      content.subtitle = "From the relay"
      alert.show(in: content)
      precondition(content.title == title && content.subtitle == subtitle)
      precondition(content.body == extra["body"] as? String ?? "Text")
      precondition(content.categoryIdentifier == category)
    }
    try check(
      "reply_finished", ["title": "Team · Ada"],
      title: "Team · Ada", subtitle: "", category: "croffle.reply")
    try check(
      "reply_finished", ["title": "Team · Ada · Scheduled", "scheduled": true],
      title: "Scheduled", subtitle: "Team · Ada", category: "croffle.reply")
    // Without the matching type it is part of a name.
    try check(
      "reply_finished", ["title": "Ada · Scheduled"],
      title: "Ada · Scheduled", subtitle: "", category: "croffle.reply")
    try check(
      "answer_needed", ["title": "Ada · Scheduled · Answer needed", "question": question("text")],
      title: "Answer needed", subtitle: "Ada · Scheduled", category: "croffle.answer")
    try check(
      "answer_needed",
      ["title": "A · Answer needed · Answer needed", "question": question("boolean")],
      title: "Answer needed", subtitle: "A · Answer needed", category: "croffle.decide")
    for mode in ["choice", "later", nil] {
      var fields: [String: Any] = ["title": "Ada · Answer needed"]
      if let mode { fields["question"] = question(mode) }
      try check(
        "answer_needed", fields,
        title: "Answer needed", subtitle: "Ada", category: "croffle.open")
    }
    for session in ["7", "0"] {
      try check(
        "answer_needed",
        ["title": "Ada · Approval needed", "session_id": session, "approval": true],
        title: "Approval needed", subtitle: "Ada", category: "croffle.review")
    }
    try check(
      "answer_needed", ["title": "Ada · Answer needed", "session_id": "0"],
      title: "Answer needed", subtitle: "Ada", category: "croffle.open")
    try check(
      "answer_needed", ["session_id": "inbox", "title": "Inbox"],
      title: "Inbox", subtitle: "", category: "")
    // The engine's language, whatever the system's is.
    try check(
      "reply_finished", ["title": "여행 · Ada · 예약", "scheduled": true],
      title: "예약", subtitle: "여행 · Ada", category: "croffle.reply")
    try check(
      "answer_needed", ["title": "여행 · Ada · 답변 필요", "question": question("text")],
      title: "답변 필요", subtitle: "여행 · Ada", category: "croffle.answer")
    try check(
      "answer_needed", ["title": "Ada · 승인 필요", "approval": true],
      title: "승인 필요", subtitle: "Ada", category: "croffle.review")
    // The engine's text when the real one looks like a credential.
    for label in ["Answer needed", "답변 필요"] {
      try check(
        "answer_needed", ["title": "Croffle", "body": label],
        title: "Croffle", subtitle: "", category: "croffle.open")
    }
  }

  private static func rejectInvalidQuestions() throws {
    func rejected(_ kind: String, _ extra: [String: Any]) throws -> Bool {
      var fields: [String: Any] = ["title": "Ada", "body": "Text"]
      fields.merge(extra) { _, new in new }
      return try open(kind, fields) == nil
    }
    let onReply = try rejected("reply_finished", ["question": question("text")])
    precondition(onReply)
    let scheduled = try rejected("answer_needed", ["scheduled": true])
    precondition(scheduled)
    let inboxReply = try rejected("reply_finished", ["session_id": "inbox"])
    precondition(inboxReply)
    let forbidden: [String: Any] = [
      "approval": true, "scheduled": true, "question": question("text"),
    ]
    for (key, value) in forbidden {
      let invalid = try rejected("answer_needed", ["session_id": "inbox", key: value])
      precondition(invalid)
    }
    let hiddenAnswer = try rejected(
      "answer_needed", ["session_id": "0", "question": question("text")])
    precondition(hiddenAnswer)
    let hiddenReply = try rejected("reply_finished", ["session_id": "0"])
    precondition(hiddenReply)
    let answerable = try rejected(
      "answer_needed", ["approval": true, "question": question("boolean")])
    precondition(answerable)
    let approvedReply = try rejected("reply_finished", ["session_id": "0", "approval": true])
    precondition(approvedReply)
    for id in ["", String(requestID.dropLast()), requestID.uppercased()] {
      let badID = try rejected("answer_needed", ["question": ["request_id": id, "mode": "text"]])
      precondition(badID)
    }
  }

  private static func onlyShownAlertsOfferActions() throws {
    let alert = try open(
      "answer_needed",
      ["title": "Ada · Answer needed", "body": "Go on?", "question": question("boolean")])!
    let content = UNMutableNotificationContent()
    alert.show(in: content)
    precondition(alert.isShown(in: content))
    let changes: [(UNMutableNotificationContent) -> Void] = [
      { $0.title = "Other" }, { $0.subtitle = "Other" }, { $0.body = "Other" },
      { $0.categoryIdentifier = "croffle.reply" }, { $0.categoryIdentifier = "" },
    ]
    for change in changes {
      let changed = content.mutableCopy() as! UNMutableNotificationContent
      change(changed)
      precondition(!alert.isShown(in: changed))
    }
    let routeOnly = try open("reply_finished", [:])!
    let generic = UNMutableNotificationContent()
    routeOnly.show(in: generic)
    precondition(generic.categoryIdentifier.isEmpty && !routeOnly.isShown(in: generic))
  }

  private static func route(
    _ category: NotificationCategory?, requestID: String? = PreviewCryptoTests.requestID
  ) -> NotificationRoute {
    NotificationRoute(binding: binding, sessionID: "7", category: category, requestID: requestID)
  }

  private static func offeredActionsAreTheOnlyOnesAccepted() {
    let all = NotificationAction.allCases.map(\.rawValue)
    for category in NotificationCategory.allCases {
      let inbox = NotificationRoute(
        binding: binding, sessionID: "inbox", category: category, requestID: requestID)
      precondition(
        inbox.target(action: click, text: nil)
          == NotificationTarget(binding: binding, sessionID: "inbox"))
      for action in all {
        precondition(inbox.target(action: action, text: "Text") == nil)
      }
      let offered = category.actions.map(\.identifier)
      precondition(!offered.isEmpty)
      for action in all {
        let accepted = route(category).target(action: action, text: "Text") != nil
        precondition(accepted == offered.contains(action))
      }
      for action in category.actions where action.identifier != "open" {
        precondition(action.options == [.authenticationRequired])
      }
    }
    // A generic or changed push: only an ordinary click.
    for action in all + [UNNotificationDismissActionIdentifier, ""] {
      precondition(route(nil).target(action: action, text: "Text") == nil)
    }
    precondition(
      route(nil).target(action: click, text: nil)
        == NotificationTarget(binding: binding, sessionID: "7"))
  }

  private static func responses() throws {
    func json(_ category: NotificationCategory, _ action: String, _ text: String?) throws
      -> NSDictionary
    {
      let target = route(category).target(action: action, text: text)
      return try JSONSerialization.jsonObject(with: JSONEncoder().encode(target)) as! NSDictionary
    }
    func expected(_ response: [String: Any]?) -> NSDictionary {
      var target: [String: Any] = ["binding": binding, "session_id": "7"]
      if let response { target["response"] = response }
      return target as NSDictionary
    }
    let text = " First\n\"둘째\" "
    let reply = try json(.reply, "reply", text)
    precondition(reply == expected(["type": "reply", "text": text]))
    let answer = try json(.answer, "answer", text)
    precondition(answer == expected(["type": "answer", "request_id": requestID, "text": text]))
    let yes = try json(.decide, "yes", nil)
    precondition(yes == expected(["type": "answer", "request_id": requestID, "value": true]))
    let no = try json(.decide, "no", nil)
    precondition(no == expected(["type": "answer", "request_id": requestID, "value": false]))
    let open = try json(.open, "open", nil)
    precondition(open == expected(nil))
    // A click never carries a response.
    let clicked = try json(.answer, click, text)
    precondition(clicked == expected(nil))

    for blank in [nil, "", " \n\t"] {
      precondition(route(.reply).target(action: "reply", text: blank) == nil)
      precondition(route(.answer).target(action: "answer", text: blank) == nil)
    }
    precondition(route(.answer, requestID: nil).target(action: "answer", text: "Text") == nil)
    precondition(route(.decide, requestID: nil).target(action: "yes", text: nil) == nil)
  }

  private static func queueKeepsEveryResponse() {
    func reply(_ text: String) -> NotificationTarget {
      route(.reply).target(action: "reply", text: text)!
    }
    func tap(_ session: String) -> NotificationTarget {
      NotificationTarget(binding: binding, sessionID: session)
    }
    var queue = TargetQueue()
    precondition(queue.add(reply("1"), from: "a"))
    precondition(queue.add(tap("1"), from: "b"))
    precondition(queue.add(reply("2"), from: "c"))
    precondition(!queue.add(tap("1"), from: "b"))
    precondition(queue.add(tap("2"), from: "d"))
    // The same words twice are two messages.
    precondition(queue.add(reply("2"), from: "e"))
    precondition(queue.take() == reply("1"))
    precondition(queue.take() == reply("2"))
    precondition(queue.take() == tap("2"))
    precondition(queue.take() == reply("2"))
    precondition(queue.take() == nil)
    precondition(queue.add(reply("3"), from: "f"))
    queue.clear()
    precondition(queue.take() == nil)
  }
}
