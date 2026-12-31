import 'package:flutter/material.dart';

import '../bridge/core_bridge.dart';
import '../models/core_models.dart';
import '../state/app_controller.dart';
import 'sas_dialog.dart';

/// Shared LAN discovery and first-class manual IP connection view.
class DiscoverView extends StatefulWidget {
  const DiscoverView({
    super.key,
    required this.controller,
    required this.onOpenViewer,
  });

  final AppController controller;
  final VoidCallback onOpenViewer;

  @override
  State<DiscoverView> createState() => _DiscoverViewState();
}

class _DiscoverViewState extends State<DiscoverView> {
  final TextEditingController _ipController = TextEditingController();

  @override
  void dispose() {
    _ipController.dispose();
    super.dispose();
  }

  void _submitManualIp() {
    if (widget.controller.addManualEndpoint(ManualEndpoint(ipAddress: _ipController.text))) {
      _ipController.clear();
    }
  }

  Future<void> _pairAndConnect(DiscoveredDevice device) async {
    try {
      final SasChallenge? challenge = await widget.controller.beginPairing(device);
      if (challenge != null && !await _compareCodes(challenge)) {
        await widget.controller.cancelPairing();
        return;
      }
    } on PairingException catch (err) {
      _showMessage(err.message);
      return;
    }
    if (!mounted) {
      return;
    }
    if (widget.controller.supportsLiveViewing) {
      widget.controller.connectViewer(device);
      widget.onOpenViewer();
    } else {
      _showMessage(
        '${device.name} es de confianza. Ver su pantalla todavía no está disponible en esta versión.',
      );
    }
  }

  /// Completes with `true` once both users have accepted the code.
  Future<bool> _compareCodes(SasChallenge challenge) async {
    if (!mounted) {
      return false;
    }
    final bool? paired = await showDialog<bool>(
      context: context,
      barrierDismissible: false,
      builder: (BuildContext _) => SasVerificationDialog(
        challenge: challenge,
        onConfirm: widget.controller.confirmPairing,
      ),
    );
    return paired ?? false;
  }

  void _showMessage(String message) {
    if (mounted) {
      ScaffoldMessenger.of(context).showSnackBar(SnackBar(content: Text(message)));
    }
  }

  @override
  Widget build(BuildContext context) {
    return AnimatedBuilder(
      animation: widget.controller,
      builder: (BuildContext context, Widget? _) {
        final List<DiscoveredDevice> devices = widget.controller.discoveredDevices;
        final String? error = widget.controller.lastError;
        return Padding(
          padding: const EdgeInsets.all(16),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: <Widget>[
              Text('Dispositivos en la LAN', style: Theme.of(context).textTheme.headlineSmall),
              const SizedBox(height: 12),
              Row(
                children: <Widget>[
                  Expanded(
                    child: TextField(
                      key: const Key('manual_ip_field'),
                      controller: _ipController,
                      decoration: InputDecoration(
                        labelText: 'Conexión manual por IP (ej. 192.168.1.50)',
                        errorText: error,
                        border: const OutlineInputBorder(),
                      ),
                      onSubmitted: (String _) => _submitManualIp(),
                    ),
                  ),
                  const SizedBox(width: 8),
                  FilledButton.icon(
                    key: const Key('add_ip_button'),
                    onPressed: _submitManualIp,
                    icon: const Icon(Icons.add_link),
                    label: const Text('Agregar IP'),
                  ),
                ],
              ),
              const SizedBox(height: 16),
              if (widget.controller.discoveryError case final String reason)
                _buildDiscoveryError(reason),
              Expanded(child: _buildDevices(devices)),
            ],
          ),
        );
      },
    );
  }

  Widget _buildDiscoveryError(String reason) {
    return ListTile(
      leading: const Icon(Icons.wifi_off),
      title: const Text('No se pueden buscar dispositivos en la LAN'),
      subtitle: Text(reason),
      trailing: TextButton(
        onPressed: widget.controller.startDiscovery,
        child: const Text('Reintentar'),
      ),
    );
  }

  Widget _buildDevices(List<DiscoveredDevice> devices) {
    if (devices.isEmpty) {
      return const Center(
        child: Text('Todavía no se ha encontrado ningún dispositivo en la red.'),
      );
    }
    return ListView.separated(
      itemCount: devices.length,
      separatorBuilder: (BuildContext ctx, int idx) => const Divider(height: 1),
      itemBuilder: (BuildContext _, int index) => _buildDeviceTile(devices[index]),
    );
  }

  Widget _buildDeviceTile(DiscoveredDevice device) {
    return ListTile(
      leading: Icon(device.isHosting ? Icons.desktop_windows : Icons.cast),
      title: Text(device.name),
      subtitle: Text(
        device.isHosting ? '${device.ipAddress}:${device.streamPort}' : device.ipAddress,
      ),
      trailing: device.isHosting
          ? FilledButton(
              onPressed: widget.controller.pairingIp == null ? () => _pairAndConnect(device) : null,
              child: Text(
                widget.controller.pairingIp == device.ipAddress ? 'Conectando…' : 'Conectar',
              ),
            )
          : const Text('Pantalla inalámbrica'),
    );
  }
}
