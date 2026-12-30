import 'package:flutter/material.dart';

import 'bridge/core_bridge.dart';
import 'shell/adaptive_shell.dart';
import 'state/app_controller.dart';

void main() {
  final CoreBridge bridge = InMemoryCoreBridge();
  final AppController controller = AppController(bridge);
  runApp(LanScreenShareApp(controller: controller));
}

/// Root Material 3 widget hosting the adaptive multi-platform shell.
class LanScreenShareApp extends StatelessWidget {
  const LanScreenShareApp({super.key, required this.controller});

  final AppController controller;

  @override
  Widget build(BuildContext context) {
    return MaterialApp(
      title: 'LanScreenShare',
      debugShowCheckedModeBanner: false,
      themeMode: ThemeMode.dark,
      darkTheme: ThemeData(
        useMaterial3: true,
        colorSchemeSeed: const Color(0xFF3B82F6),
        brightness: Brightness.dark,
      ),
      theme: ThemeData(
        useMaterial3: true,
        colorSchemeSeed: const Color(0xFF2563EB),
        brightness: Brightness.light,
      ),
      home: AdaptiveShell(controller: controller),
    );
  }
}
