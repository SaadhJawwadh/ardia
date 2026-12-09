public struct NetworkWatchState: Sendable {
  public struct Event: Sendable, Equatable {
    public let online: Bool
    public let watchId: String
  }

  public private(set) var online: Bool?
  private var generation: UInt64 = 0
  private var watches: [String: Bool] = [:]
  private var legacyWatchId: String?
  private var usesExplicitWatch = false

  public init() {}

  public var isWatching: Bool { !watches.isEmpty }

  public mutating func watch(legacy: Bool = false) -> String {
    if legacy && usesExplicitWatch { return String(generation) }
    usesExplicitWatch = usesExplicitWatch || !legacy
    if let legacyWatchId { watches.removeValue(forKey: legacyWatchId) }
    legacyWatchId = nil
    generation += 1
    let watchId = String(generation)
    watches[watchId] = online == false
    if legacy { legacyWatchId = watchId }
    return watchId
  }

  @discardableResult
  public mutating func unwatch(_ watchId: String? = nil, legacy: Bool = false) -> Bool {
    guard !legacy || !usesExplicitWatch else { return false }
    if let watchId { return watches.removeValue(forKey: watchId) != nil }
    watches.removeAll()
    legacyWatchId = nil
    return true
  }

  public mutating func changed(_ online: Bool) -> [Event] {
    let before = self.online
    self.online = online
    guard before != online else { return [] }
    let events = watches.compactMap { watchId, lostSinceWatch in
      !online || lostSinceWatch ? Event(online: online, watchId: watchId) : nil
    }
    for event in events { watches[event.watchId] = !online }
    return events
  }
}
