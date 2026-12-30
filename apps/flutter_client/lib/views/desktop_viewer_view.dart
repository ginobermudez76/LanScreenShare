import 'package:flutter/material.dart';

import '../models/core_models.dart';
import '../state/app_controller.dart';

/// Desktop viewer screen with zero-copy GPU texture surface, telemetry HUD,
/// remote control toggle and explicit clipboard sync.
class DesktopViewerView extends StatefulWidget {
  const DesktopViewerView({super.key, required this.controller});

  final AppController controller;

  @override
  State<DesktopViewerView> createState() => _DesktopViewerViewState();
}

class _DesktopViewerViewState extends State<DesktopViewerView> {
  final TextEditingController _clipboardController = TextEditingController();

  @override
  void dispose() {
    _clipboardController.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    return AnimatedBuilder(
      animation: widget.controller,
      builder: (BuildContext context, Widget? _) {
        final StreamTelemetry t = widget.controller.telemetry;
        final String peer = widget.controller.connectedPeerIp ?? 'Sin conexión activa';
        return Padding(
          padding: const EdgeInsets.all(16),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: <Widget>[
              _buildToolbar(peer, t),
              const SizedBox(height: 12),
              Expanded(child: _buildSurfaceCard(peer)),
              const SizedBox(height: 12),
              _buildClipboardBar(),
            ],
          ),
        );
      },
    );
  }

  Widget _buildToolbar(String peer, StreamTelemetry telemetry) {
    return Wrap(
      spacing: 12,
      runSpacing: 8,
      crossAxisAlignment: WrapCrossAlignment.center,
      children: <Widget>[
        Chip(label: Text('Host: $peer')),
        Chip(label: Text('${telemetry.fps} FPS')),
        Chip(label: Text('RTT ${telemetry.rttMs} ms')),
        Chip(label: Text('Drift ${telemetry.avDriftMs} ms')),
        FilterChip(
          label: const Text('Control remoto'),
          selected: widget.controller.remoteControlEnabled,
          onSelected: widget.controller.toggleRemoteControl,
        ),
        if (widget.controller.isViewing)
          OutlinedButton(
            onPressed: widget.controller.disconnectViewer,
            child: const Text('Desconectar'),
          ),
      ],
    );
  }

  Widget _buildSurfaceCard(String peer) {
    return Card(
      clipBehavior: Clip.antiAlias,
      child: Center(
        child: Column(
          mainAxisSize: MainAxisSize.min,
          children: <Widget>[
            const Icon(Icons.tv, size: 48),
            const SizedBox(height: 8),
            Text('Superficie GPU zero-copy (TextureId #${widget.controller.textureId})'),
            const SizedBox(height: 4),
            Text(peer),
          ],
        ),
      ),
    );
  }

  Widget _buildClipboardBar() {
    return Row(
      children: <Widget>[
        Expanded(
          child: TextField(
            key: const Key('clipboard_field'),
            controller: _clipboardController,
            decoration: const InputDecoration(
              labelText: 'Enviar texto al portapapeles remoto',
              border: OutlineInputBorder(),
            ),
          ),
        ),
        const SizedBox(width: 8),
        FilledButton.icon(
          key: const Key('send_clipboard_button'),
          onPressed: () {
            widget.controller.sendClipboard(_clipboardController.text);
            _clipboardController.clear();
          },
          icon: const Icon(Icons.content_paste_go),
          label: const Text('Sincronizar'),
        ),
      ],
    );
  }
}
