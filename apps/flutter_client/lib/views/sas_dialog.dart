import 'package:flutter/material.dart';

import '../models/core_models.dart';

/// Modal displaying the 6-digit SAS code for mutual identity verification (ADR-001).
class SasVerificationDialog extends StatelessWidget {
  const SasVerificationDialog({super.key, required this.challenge});

  final SasChallenge challenge;

  @override
  Widget build(BuildContext context) {
    return AlertDialog(
      title: const Text('Verificar emparejamiento SAS'),
      content: Column(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.start,
        children: <Widget>[
          Text('Dispositivo: ${challenge.peerName}'),
          const SizedBox(height: 8),
          Center(
            child: Text(
              challenge.sasCode,
              style: Theme.of(context).textTheme.headlineMedium,
            ),
          ),
          const SizedBox(height: 8),
          Text(
            'Huella: ${challenge.peerFingerprint}',
            style: Theme.of(context).textTheme.bodySmall,
          ),
        ],
      ),
      actions: <Widget>[
        TextButton(
          onPressed: () => Navigator.of(context).pop(false),
          child: const Text('Rechazar'),
        ),
        FilledButton(
          onPressed: () => Navigator.of(context).pop(true),
          child: const Text('Confirmar'),
        ),
      ],
    );
  }
}
