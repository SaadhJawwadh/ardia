import ArdiaBrowser
import ExpoModulesCore
import Foundation
import Network
import os

final class PhoneNetwork: @unchecked Sendable {
  static let shared = PhoneNetwork()

  private let monitor = NWPathMonitor()
  private let queue = DispatchQueue(label: "ardia.phone.network")
  private let state = OSAllocatedUnfairLock<(watch: NetworkWatchState, listener: (@Sendable (NetworkWatchState.Event) -> Void)?)>(initialState: (NetworkWatchState(), nil))

  private init() {
    monitor.pathUpdateHandler = { [weak self] path in self?.changed(path.status == .satisfied) }
    monitor.start(queue: queue)
  }

  var isOnline: Bool {
    state.withLock { $0.watch.online } ?? (monitor.currentPath.status == .satisfied)
  }

  @discardableResult
  func watch(legacy: Bool = false, _ listener: @escaping @Sendable (NetworkWatchState.Event) -> Void) -> String {
    state.withLock {
      $0.listener = listener
      return $0.watch.watch(legacy: legacy)
    }
  }

  func unwatch(_ watchId: String? = nil, legacy: Bool = false) {
    state.withLock {
      $0.watch.unwatch(watchId, legacy: legacy)
      if !$0.watch.isWatching { $0.listener = nil }
    }
  }

  private func changed(_ online: Bool) {
    let send: (@Sendable (NetworkWatchState.Event) -> Void, [NetworkWatchState.Event])? = state.withLock { current in
      let events = current.watch.changed(online)
      guard let listener = current.listener else { return nil }
      return (listener, events)
    }
    if let send {
      for event in send.1 { send.0(event) }
    }
  }
}

public final class PhoneNetworkModule: Module {
  public func definition() -> ModuleDefinition {
    Name("ArdiaPhoneNetwork")

    Events("onNetwork")

    Function("isOnline") { () -> Bool in
      PhoneNetwork.shared.isOnline
    }

    Function("watch") { () -> String in
      self.watch()
    }

    Function("unwatch") { (watchId: String) in
      PhoneNetwork.shared.unwatch(watchId)
    }

    OnStartObserving { self.watch(legacy: true) }

    OnStopObserving {
      PhoneNetwork.shared.unwatch(legacy: true)
    }

    OnDestroy {
      PhoneNetwork.shared.unwatch()
    }
  }

  @discardableResult
  private func watch(legacy: Bool = false) -> String {
    PhoneNetwork.shared.watch(legacy: legacy) { [weak self] event in
      self?.sendEvent("onNetwork", ["online": event.online, "watchId": event.watchId])
    }
  }
}
