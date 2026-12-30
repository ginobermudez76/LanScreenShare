import 'package:flutter/material.dart';

import '../models/core_models.dart';
import '../state/app_controller.dart';

/// Pointer interaction mode on touch devices (ADR-007).
enum TouchPointerMode {
  directTouch('Táctil directo'),
  virtualTrackpad('Trackpad');

  const TouchPointerMode(this.label);

  final String label;
}

const List<String> _kModifiers = <String>['Ctrl', 'Alt', 'Win', 'Esc', 'Tab', 'F1', 'F2', 'F4'];

/// Dedicated touch viewer (Android / iOS) with pinch-to-zoom, Direct Touch vs.
/// Virtual Trackpad switch, and floating modifier bar.
class TouchViewerView extends StatefulWidget {
  const TouchViewerView({super.key, required this.controller});

  final AppController controller;

  @override
  State<TouchViewerView> createState() => _TouchViewerViewState();
}

class _TouchViewerViewState extends State<TouchViewerView> {
  TouchPointerMode _pointerMode = TouchPointerMode.directTouch;
  final Set<String> _activeModifiers = <String>{};

  void _toggleModifier(String keyLabel) {
    setState(() {
      if (!_activeModifiers.remove(keyLabel)) {
        _activeModifiers.add(keyLabel);
      }
    });
  }

  @override
  Widget build(BuildContext context) {
    return AnimatedBuilder(
      animation: widget.controller,
      builder: (BuildContext context, Widget? _) {
        final StreamTelemetry t = widget.controller.telemetry;
        final String peer = widget.controller.connectedPeerIp ?? 'Sin conexión activa';
        return Padding(
          padding: const EdgeInsets.all(12),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: <Widget>[
              _buildHeader(t),
              const SizedBox(height: 8),
              Expanded(child: _buildZoomableSurface(peer)),
              const SizedBox(height: 8),
              _buildModifierBar(),
            ],
          ),
        );
      },
    );
  }

  Widget _buildHeader(StreamTelemetry telemetry) {
    return Wrap(
      spacing: 8,
      runSpacing: 8,
      alignment: WrapAlignment.spaceBetween,
      crossAxisAlignment: WrapCrossAlignment.center,
      children: <Widget>[
        SegmentedButton<TouchPointerMode>(
          segments: TouchPointerMode.values
              .map(
                (TouchPointerMode mode) => ButtonSegment<TouchPointerMode>(
                  value: mode,
                  label: Text(mode.label),
                ),
              )
              .toList(),
          selected: <TouchPointerMode>{_pointerMode},
          onSelectionChanged: (Set<TouchPointerMode> selection) {
            if (selection.isNotEmpty) {
              setState(() => _pointerMode = selection.first);
            }
          },
        ),
        Chip(label: Text('${telemetry.fps} FPS · ${telemetry.rttMs} ms')),
      ],
    );
  }

  Widget _buildZoomableSurface(String peer) {
    return Card(
      clipBehavior: Clip.antiAlias,
      child: InteractiveViewer(
        key: const Key('touch_interactive_viewer'),
        minScale: 1.0,
        maxScale: 4.0,
        child: Center(
          child: Column(
            mainAxisSize: MainAxisSize.min,
            children: <Widget>[
              const Icon(Icons.touch_app, size: 44),
              const SizedBox(height: 8),
              Text('Visor táctil GPU (TextureId #${widget.controller.textureId})'),
              Text('${_pointerMode.label} · $peer'),
            ],
          ),
        ),
      ),
    );
  }

  Widget _buildModifierBar() {
    return SingleChildScrollView(
      scrollDirection: Axis.horizontal,
      child: Row(
        children: _kModifiers
            .map(
              (String label) => Padding(
                padding: const EdgeInsets.only(right: 6),
                child: FilterChip(
                  label: Text(label),
                  selected: _activeModifiers.contains(label),
                  onSelected: (bool _) => _toggleModifier(label),
                ),
              ),
            )
            .toList(),
      ),
    );
  }
}
