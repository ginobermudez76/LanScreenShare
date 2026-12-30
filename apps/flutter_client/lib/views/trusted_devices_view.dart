import 'package:flutter/material.dart';

import '../models/core_models.dart';
import '../state/app_controller.dart';

/// Shared view for managing paired devices, granular permissions and revocation.
class TrustedDevicesView extends StatelessWidget {
  const TrustedDevicesView({super.key, required this.controller});

  final AppController controller;

  @override
  Widget build(BuildContext context) {
    return AnimatedBuilder(
      animation: controller,
      builder: (BuildContext context, Widget? _) {
        final List<TrustedDevice> devices = controller.trustedDevices;
        return Padding(
          padding: const EdgeInsets.all(16),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: <Widget>[
              Text('Dispositivos confiables', style: Theme.of(context).textTheme.headlineSmall),
              const SizedBox(height: 12),
              Expanded(
                child: ListView.builder(
                  itemCount: devices.length,
                  itemBuilder: (BuildContext _, int index) => _buildDeviceCard(devices[index]),
                ),
              ),
            ],
          ),
        );
      },
    );
  }

  Widget _buildDeviceCard(TrustedDevice device) {
    final DevicePermissions p = device.permissions;
    return Card(
      child: Padding(
        padding: const EdgeInsets.all(12),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: <Widget>[
            Row(
              mainAxisAlignment: MainAxisAlignment.spaceBetween,
              children: <Widget>[
                Text(device.name, style: const TextStyle(fontWeight: FontWeight.bold)),
                if (device.isRevoked)
                  const Chip(label: Text('Revocado'))
                else
                  OutlinedButton(
                    key: Key('revoke_${device.fingerprint}'),
                    onPressed: () => controller.revokeDevice(DeviceFingerprint(device.fingerprint)),
                    child: const Text('Revocar'),
                  ),
              ],
            ),
            Text(device.fingerprint),
            SwitchListTile(
              title: const Text('Control remoto'),
              value: p.allowRemoteControl,
              onChanged: device.isRevoked
                  ? null
                  : (bool v) => controller.updatePermissions(
                        DeviceFingerprint(device.fingerprint),
                        p.copyWith(allowRemoteControl: v),
                      ),
            ),
            SwitchListTile(
              title: const Text('Transferencia de archivos'),
              value: p.allowFileTransfer,
              onChanged: device.isRevoked
                  ? null
                  : (bool v) => controller.updatePermissions(
                        DeviceFingerprint(device.fingerprint),
                        p.copyWith(allowFileTransfer: v),
                      ),
            ),
          ],
        ),
      ),
    );
  }
}
