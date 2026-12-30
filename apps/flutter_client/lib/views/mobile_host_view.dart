import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';

import '../state/app_controller.dart';

/// Dedicated mobile host screen (Android `MediaProjection` / iOS `ReplayKit`)
/// with independent internal audio & mic toggles and honest OS permission status.
class MobileHostView extends StatefulWidget {
  const MobileHostView({super.key, required this.controller, this.platformOverride});

  final AppController controller;
  final TargetPlatform? platformOverride;

  @override
  State<MobileHostView> createState() => _MobileHostViewState();
}

class _MobileHostViewState extends State<MobileHostView> {
  bool _internalAudio = true;
  bool _microphone = false;

  TargetPlatform get _platform => widget.platformOverride ?? defaultTargetPlatform;

  @override
  Widget build(BuildContext context) {
    final bool isIos = _platform == TargetPlatform.iOS;
    return AnimatedBuilder(
      animation: widget.controller,
      builder: (BuildContext context, Widget? _) {
        final bool hosting = widget.controller.isHosting;
        return ListView(
          padding: const EdgeInsets.all(16),
          children: <Widget>[
            Text('Emisor móvil', style: Theme.of(context).textTheme.headlineSmall),
            const SizedBox(height: 12),
            FilledButton.icon(
              key: const Key('mobile_broadcast_button'),
              onPressed: widget.controller.toggleHosting,
              icon: Icon(hosting ? Icons.stop_circle : Icons.podcasts),
              label: Text(hosting ? 'Detener transmisión móvil' : 'Iniciar transmisión del sistema'),
            ),
            const SizedBox(height: 12),
            Chip(label: Text('Visores conectados: ${widget.controller.telemetry.connectedViewers}')),
            const SizedBox(height: 12),
            SwitchListTile(
              key: const Key('mobile_internal_audio_switch'),
              title: const Text('Audio interno del sistema'),
              subtitle: Text(isIos ? 'ReplayKit .audioApp' : 'Android AudioPlaybackCapture'),
              value: _internalAudio,
              onChanged: (bool value) => setState(() => _internalAudio = value),
            ),
            SwitchListTile(
              key: const Key('mobile_microphone_switch'),
              title: const Text('Micrófono'),
              subtitle: Text(isIos ? 'ReplayKit .audioMic' : 'Permiso separado RECORD_AUDIO'),
              value: _microphone,
              onChanged: (bool value) => setState(() => _microphone = value),
            ),
            const Divider(height: 24),
            _buildPlatformPolicyCard(isIos),
          ],
        );
      },
    );
  }

  Widget _buildPlatformPolicyCard(bool isIos) {
    return Card(
      child: ListTile(
        leading: Icon(isIos ? Icons.info_outline : Icons.accessibility_new),
        title: Text(
          isIos
              ? 'Control remoto entrante: Deshabilitado por política de iOS'
              : 'Control remoto entrante (opt-in)',
        ),
        subtitle: Text(
          isIos
              ? 'iOS anuncia siempre IsRemoteControlAllowed = false; transmisión de pantalla, audio y archivos LSFT activos.'
              : 'Requiere habilitar explícitamente AccessibilityService para gestos táctiles y acciones globales.',
        ),
      ),
    );
  }
}
