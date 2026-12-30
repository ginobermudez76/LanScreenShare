import 'package:flutter/material.dart';

import '../models/core_models.dart';
import '../state/app_controller.dart';

/// Shared view showing active and completed LSFT file transfers.
class FileTransferView extends StatelessWidget {
  const FileTransferView({super.key, required this.controller});

  final AppController controller;

  @override
  Widget build(BuildContext context) {
    return AnimatedBuilder(
      animation: controller,
      builder: (BuildContext context, Widget? _) {
        final List<FileTransferItem> items = controller.fileTransfers;
        return Padding(
          padding: const EdgeInsets.all(16),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: <Widget>[
              Text('Transferencia de archivos (LSFT)', style: Theme.of(context).textTheme.headlineSmall),
              const SizedBox(height: 12),
              Expanded(
                child: items.isEmpty
                    ? const Center(child: Text('No hay transferencias.'))
                    : ListView.builder(
                        itemCount: items.length,
                        itemBuilder: (BuildContext _, int index) =>
                            _buildTransferTile(items[index]),
                      ),
              ),
            ],
          ),
        );
      },
    );
  }

  Widget _buildTransferTile(FileTransferItem item) {
    final int percent = (item.progress * 100).round();
    return Card(
      child: ListTile(
        leading: Icon(item.isUpload ? Icons.upload_file : Icons.download),
        title: Text(item.fileName),
        subtitle: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: <Widget>[
            LinearProgressIndicator(value: item.progress),
            const SizedBox(height: 4),
            Text('$percent% · ${item.status}'),
          ],
        ),
      ),
    );
  }
}
