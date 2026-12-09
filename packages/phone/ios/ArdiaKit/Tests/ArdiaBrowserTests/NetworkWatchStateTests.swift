import Testing
@testable import ArdiaBrowser

@Suite struct NetworkWatchStateTests {
  @Test func onlyAnObservedLossCanReconnect() {
    let cases: [(before: [Bool], updates: [Bool], events: [Bool])] = [
      ([], [true, true], []),
      ([], [false, false, true, true], [false, true]),
      ([true], [false, false, true, true], [false, true]),
      ([false], [true, true], [true]),
      ([true], [true, true], []),
      ([], [true, false, true, false, true], [false, true, false, true]),
    ]
    for item in cases {
      var state = NetworkWatchState()
      for online in item.before { _ = state.changed(online) }
      let watchId = state.watch()
      let events = item.updates.flatMap { state.changed($0) }
      #expect(events.map(\.online) == item.events)
      #expect(events.allSatisfy { $0.watchId == watchId })
    }
  }

  @Test func cancellationAndReplacementInvalidateOldEvents() throws {
    var state = NetworkWatchState()
    let first = state.watch()
    _ = state.changed(false)
    let queued = try #require(state.changed(true).first)
    state.unwatch(first)
    #expect(state.changed(false).isEmpty)
    let second = state.watch()
    #expect(second != first)
    let staleRemoved = state.unwatch(first)
    #expect(!staleRemoved)
    let reconnect = try #require(state.changed(true).first)
    #expect(queued.watchId == first)
    #expect(reconnect.watchId == second)
    #expect(state.changed(true).isEmpty)
    let replacement = state.watch()
    #expect(replacement != second)
    #expect(state.changed(true).isEmpty)
    state.unwatch()
    #expect(state.changed(false).isEmpty)
    #expect(state.changed(true).isEmpty)
    _ = state.watch()
    #expect(state.changed(true).isEmpty)
  }

  @Test func delayedLegacyObserversCannotReplaceOrStopAnExplicitWatch() throws {
    var state = NetworkWatchState()
    _ = state.watch(legacy: true)
    _ = state.changed(false)
    let watchId = state.watch()
    #expect(state.watch(legacy: true) == watchId)
    let legacyStopped = state.unwatch(legacy: true)
    #expect(!legacyStopped)
    #expect(try #require(state.changed(true).first).watchId == watchId)
    state.unwatch(watchId)
    _ = state.watch(legacy: true)
    #expect(state.changed(false).isEmpty)
    #expect(state.changed(true).isEmpty)
    var legacy = NetworkWatchState()
    _ = legacy.watch(legacy: true)
    #expect(legacy.changed(false).first?.online == false)
    #expect(legacy.changed(true).first?.online == true)
    let legacyOnlyStopped = legacy.unwatch(legacy: true)
    #expect(legacyOnlyStopped)
    #expect(legacy.changed(false).isEmpty)
  }

  @Test func overlappingWatchesKeepTheirOwnLossAndCancellation() {
    var state = NetworkWatchState()
    let first = state.watch()
    #expect(state.changed(false).map(\.watchId) == [first])
    let second = state.watch()
    let reconnect = state.changed(true)
    #expect(Set(reconnect.map(\.watchId)) == Set([first, second]))
    let third = state.watch()
    #expect(!reconnect.contains { $0.watchId == third })
    state.unwatch(first)
    #expect(Set(state.changed(false).map(\.watchId)) == Set([second, third]))
    state.unwatch(second)
    #expect(state.changed(true).map(\.watchId) == [third])
  }
}
