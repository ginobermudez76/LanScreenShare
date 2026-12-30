import 'package:flutter/material.dart';

import '../models/core_models.dart';
import '../state/app_controller.dart';

/// Desktop host screen for selecting capture monitor/window and controlling stream state.
class DesktopHostView extends StatelessWidget {
  const DesktopHostView({super.key, required this.controller});

  final AppController controller;

  @override
  Widget build(BuildContext context) {
    return AnimatedBuilder(
      animation: controller,
      builder: (BuildContext context, Widget? _) {
        final List<CaptureSource> sources = controller.captureSources;
        final bool hosting = controller.isHosting;
        return Padding(
          padding: const EdgeInsets.all(16),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: <Widget>[
              Text('Emisor de escritorio', style: Theme.of(context).textTheme.headlineSmall),
              const SizedBox(height: 12),
              Row(
                children: <Widget>[
                  FilledButton.icon(
                    key: const Key('toggle_host_button'),
                    onPressed: controller.toggleHosting,
                    icon: Icon(hosting ? Icons.stop_circle : Icons.play_arrow),
                    label: Text(hosting ? 'Detener transmisión' : 'Iniciar transmisión'),
                  ),
                  const SizedBox(width: 12),
                  Chip(label: Text('Visores: ${controller.telemetry.connectedViewers}')),
                ],
              ),
              const SizedBox(height: 16),
              Text('Fuentes de captura', style: Theme.of(context).textTheme.titleMedium),
              const SizedBox(height: 8),
              if (sources.isEmpty)
                const Text('Este equipo todavía no ofrece fuentes de captura.'),
              Expanded(
                child: ListView.builder(
                  itemCount: sources.length,
                  itemBuilder: (BuildContext _, int index) {
                    final CaptureSource src = sources[index];
                    final bool selected = src.id == controller.selectedSourceId;
                    return ListTile(
                      leading: Icon(selected ? Icons.radio_button_checked : Icons.radio_button_off),
                      title: Text(src.label),
                      subtitle: Text('${src.width}x${src.height}'),
                      selected: selected,
                      onTap: () => controller.selectCaptureSource(src),
                    );
                  },
                ),
              ),
            ],
          ),
        );
      },
    );
  }
}
