import 'package:flutter/material.dart';

import '../bridge/core_bridge.dart';
import '../models/core_models.dart';

/// Modal displaying the 6-digit SAS code for mutual identity verification (ADR-001).
///
/// Pops with `true` once [onConfirm] completes, which happens when the user of
/// the other device accepts as well, and with `false` when nothing was paired.
class SasVerificationDialog extends StatefulWidget {
  const SasVerificationDialog({super.key, required this.challenge, required this.onConfirm});

  final SasChallenge challenge;
  final Future<void> Function() onConfirm;

  @override
  State<SasVerificationDialog> createState() => _SasVerificationDialogState();
}

class _SasVerificationDialogState extends State<SasVerificationDialog> {
  bool _waiting = false;
  String? _error;

  Future<void> _confirm() async {
    setState(() => _waiting = true);
    try {
      await widget.onConfirm();
      if (mounted) {
        Navigator.of(context).pop(true);
      }
    } on PairingException catch (err) {
      if (mounted) {
        setState(() {
          _waiting = false;
          _error = err.message;
        });
      }
    }
  }

  @override
  Widget build(BuildContext context) {
    return PopScope(
      canPop: !_waiting,
      child: AlertDialog(
        title: const Text('Verificar emparejamiento SAS'),
        content: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.start,
          children: <Widget>[
            Text('Dispositivo: ${widget.challenge.peerName}'),
            const SizedBox(height: 8),
            Center(
              child: Text(
                widget.challenge.sasCode,
                style: Theme.of(context).textTheme.headlineMedium,
              ),
            ),
            const SizedBox(height: 8),
            _buildStatus(context),
            const SizedBox(height: 8),
            Text(
              'Huella: ${widget.challenge.peerFingerprint}',
              style: Theme.of(context).textTheme.bodySmall,
            ),
          ],
        ),
        actions: _buildActions(),
      ),
    );
  }

  Widget _buildStatus(BuildContext context) {
    if (_error case final String error) {
      return Text(error, style: TextStyle(color: Theme.of(context).colorScheme.error));
    }
    if (_waiting) {
      return const Text('Esperando a que acepten en el otro equipo…');
    }
    return const Text('Confirma solo si el otro equipo muestra este mismo código.');
  }

  List<Widget> _buildActions() {
    if (_error != null) {
      return <Widget>[
        FilledButton(
          onPressed: () => Navigator.of(context).pop(false),
          child: const Text('Cerrar'),
        ),
      ];
    }
    return <Widget>[
      TextButton(
        onPressed: _waiting ? null : () => Navigator.of(context).pop(false),
        child: const Text('Rechazar'),
      ),
      FilledButton(
        onPressed: _waiting ? null : _confirm,
        child: const Text('Confirmar'),
      ),
    ];
  }
}
