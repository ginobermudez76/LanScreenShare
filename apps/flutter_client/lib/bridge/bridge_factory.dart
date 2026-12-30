import 'core_bridge.dart';
import 'native_ffi_bridge.dart';

/// Resolves the live Rust `ffi_bridge` library when available, or falls back
/// deterministically to [`InMemoryCoreBridge`] in widget tests and previews.
class CoreBridgeFactory {
  const CoreBridgeFactory._();

  static CoreBridge create() {
    final DynamicLibraryFfiTransport? transport = DynamicLibraryFfiTransport.tryLoad();
    if (transport != null) {
      return NativeFfiCoreBridge(transport);
    }
    return InMemoryCoreBridge();
  }
}
