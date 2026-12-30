import 'package:flutter/material.dart';

import '../models/core_models.dart';
import '../state/app_controller.dart';

/// Shared settings (`AppSettings`) and AGPL-3.0-only Corresponding Source view.
class SettingsView extends StatelessWidget {
  const SettingsView({super.key, required this.controller});

  final AppController controller;

  @override
  Widget build(BuildContext context) {
    return AnimatedBuilder(
      animation: controller,
      builder: (BuildContext context, Widget? _) {
        final AppSettingsModel settings = controller.settings;
        final CorrespondingSourceInfo legal = controller.correspondingSource;
        return ListView(
          padding: const EdgeInsets.all(16),
          children: <Widget>[
            Text('Ajustes de transmisión', style: Theme.of(context).textTheme.headlineSmall),
            const SizedBox(height: 12),
            SegmentedButton<TransmissionPreset>(
              segments: TransmissionPreset.values
                  .map(
                    (TransmissionPreset p) => ButtonSegment<TransmissionPreset>(
                      value: p,
                      label: Text(p.label),
                    ),
                  )
                  .toList(),
              selected: <TransmissionPreset>{settings.preset},
              onSelectionChanged: (Set<TransmissionPreset> selected) {
                if (selected.isNotEmpty) {
                  controller.applyPreset(selected.first);
                }
              },
            ),
            SwitchListTile(
              title: const Text('Audio habilitado'),
              value: settings.audioEnabled,
              onChanged: (bool value) =>
                  controller.updateSettings(settings.copyWith(audioEnabled: value)),
            ),
            SwitchListTile(
              title: const Text('Codificación por hardware'),
              value: settings.hardwareEncoding,
              onChanged: (bool value) =>
                  controller.updateSettings(settings.copyWith(hardwareEncoding: value)),
            ),
            const Divider(height: 32),
            _LocalFingerprintTile(fingerprint: controller.localFingerprint),
            const Divider(height: 32),
            Text('Licencia y Fuente Correspondiente', style: Theme.of(context).textTheme.titleMedium),
            const SizedBox(height: 8),
            Text('Licencia: ${legal.spdxLicense} · v${legal.version}'),
            Text('Repositorio: ${legal.repositoryUrl}'),
          ],
        );
      },
    );
  }
}

/// Shows the certificate fingerprint other devices see when pairing with this one.
class _LocalFingerprintTile extends StatelessWidget {
  const _LocalFingerprintTile({required this.fingerprint});

  final Future<String?> fingerprint;

  @override
  Widget build(BuildContext context) {
    return FutureBuilder<String?>(
      future: fingerprint,
      builder: (BuildContext context, AsyncSnapshot<String?> snapshot) {
        final bool loading = snapshot.connectionState != ConnectionState.done;
        return ListTile(
          contentPadding: EdgeInsets.zero,
          title: const Text('Huella de este dispositivo'),
          subtitle: SelectableText(
            loading ? 'Cargando…' : snapshot.data ?? 'No disponible',
            key: const Key('local_fingerprint'),
          ),
        );
      },
    );
  }
}
