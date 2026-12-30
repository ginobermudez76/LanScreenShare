import Flutter
import UIKit

@main
@objc class AppDelegate: FlutterAppDelegate, FlutterImplicitEngineDelegate {
  private let channelName = "com.lanscreenshare/ios_native"
  private let appGroupId = "group.com.lanscreenshare"
  private let installationIdKey = "lanscreenshare_installation_id"

  override func application(
    _ application: UIApplication,
    didFinishLaunchingWithOptions launchOptions: [UIApplication.LaunchOptionsKey: Any]?
  ) -> Bool {
    return super.application(application, didFinishLaunchingWithOptions: launchOptions)
  }

  func didInitializeImplicitFlutterEngine(_ engineBridge: FlutterImplicitEngineBridge) {
    GeneratedPluginRegistrant.register(with: engineBridge.pluginRegistry)
    let registrar = engineBridge.applicationRegistrar
    let channel = FlutterMethodChannel(
      name: channelName,
      binaryMessenger: registrar.messenger()
    )
    channel.setMethodCallHandler { [weak self] call, result in
      self?.handleMethodCall(call, result: result)
    }
  }

  private func handleMethodCall(_ call: FlutterMethodCall, result: @escaping FlutterResult) {
    switch call.method {
    case "getInstallationId":
      result(getOrCreateInstallationId())
    case "getAppGroupId":
      result(appGroupId)
    case "isRemoteControlAllowed":
      // iOS platform policy forbids injecting external touches/keys (ADR-007).
      result(false)
    default:
      result(FlutterMethodNotImplemented)
    }
  }

  private func getOrCreateInstallationId() -> String {
    let defaults = UserDefaults(suiteName: appGroupId) ?? UserDefaults.standard
    if let existing = defaults.string(forKey: installationIdKey), !existing.isEmpty {
      return existing
    }
    let created = UUID().uuidString
    defaults.set(created, forKey: installationIdKey)
    return created
  }
}
