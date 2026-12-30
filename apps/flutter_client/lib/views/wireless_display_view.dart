import 'package:flutter/material.dart';

import '../models/core_models.dart';
import '../state/app_controller.dart';

/// Wireless virtual display projection controls (port 5005).
class WirelessDisplayView extends StatelessWidget {
  const WirelessDisplayView({super.key, required this.controller});

  final AppController controller;

  @override
  Widget build(BuildContext context) {
    return AnimatedBuilder(
      animation: controller,
      builder: (BuildContext context, Widget? _) {
        final WirelessDisplayStatus status = controller.wirelessDisplay;
        return Padding(
          padding: const EdgeInsets.all(16),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: <Widget>[
              Text('Pantalla inalámbrica virtual', style: Theme.of(context).textTheme.headlineSmall),
              const SizedBox(height: 12),
              Chip(
                label: Text(
                  status.active && status.activeMode != null
                      ? 'Activa: ${status.activeMode!.label}'
                      : 'Inactiva',
                ),
              ),
              const SizedBox(height: 12),
              Wrap(
                spacing: 8,
                runSpacing: 8,
                children: status.supportedModes
                    .map(
                      (DisplayModeOption mode) => FilledButton.tonal(
                        onPressed: () => controller.startWirelessDisplay(mode),
                        child: Text(mode.label),
                      ),
                    )
                    .toList(),
              ),
              if (status.active) ...<Widget>[
                const SizedBox(height: 16),
                OutlinedButton(
                  key: const Key('stop_wireless_display_button'),
                  onPressed: controller.stopWirelessDisplay,
                  child: const Text('Detener proyección'),
                ),
              ],
            ],
          ),
        );
      },
    );
  }
}
