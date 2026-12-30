import 'package:flutter/material.dart';

import '../state/app_controller.dart';
import '../views/desktop_host_view.dart';
import '../views/desktop_viewer_view.dart';
import '../views/discover_view.dart';
import '../views/file_transfer_view.dart';
import '../views/mobile_host_view.dart';
import '../views/settings_view.dart';
import '../views/touch_viewer_view.dart';
import '../views/trusted_devices_view.dart';
import '../views/wireless_display_view.dart';

/// Width breakpoint separating compact mobile (`NavigationBar`) from expanded
/// desktop/tablet (`NavigationRail`), per ADR-007.
const double kExpandedBreakpoint = 840.0;

class _NavItem {
  const _NavItem(this.label, this.icon);

  final String label;
  final IconData icon;
}

const List<_NavItem> _kDestinations = <_NavItem>[
  _NavItem('Descubrir', Icons.radar),
  _NavItem('Visor', Icons.tv),
  _NavItem('Emisor', Icons.cast),
  _NavItem('Confianza', Icons.verified_user),
  _NavItem('Archivos', Icons.folder_shared),
  _NavItem('Monitor', Icons.monitor),
  _NavItem('Ajustes', Icons.settings),
];

/// Unified adaptive shell (ADR-007): renders `NavigationRail` on `>= 840 dp`
/// and `NavigationBar` on `< 840 dp`, sharing the same `AppController`.
class AdaptiveShell extends StatefulWidget {
  const AdaptiveShell({super.key, required this.controller});

  final AppController controller;

  @override
  State<AdaptiveShell> createState() => _AdaptiveShellState();
}

class _AdaptiveShellState extends State<AdaptiveShell> {
  int _selectedIndex = 0;

  void _selectTab(int index) {
    setState(() => _selectedIndex = index);
  }

  Widget _buildActivePage({required bool expanded}) {
    switch (_selectedIndex) {
      case 0:
        return DiscoverView(
          controller: widget.controller,
          onOpenViewer: () => _selectTab(1),
        );
      case 1:
        return expanded
            ? DesktopViewerView(controller: widget.controller)
            : TouchViewerView(controller: widget.controller);
      case 2:
        return expanded
            ? DesktopHostView(controller: widget.controller)
            : MobileHostView(controller: widget.controller);
      case 3:
        return TrustedDevicesView(controller: widget.controller);
      case 4:
        return FileTransferView(controller: widget.controller);
      case 5:
        return WirelessDisplayView(controller: widget.controller);
      default:
        return SettingsView(controller: widget.controller);
    }
  }

  @override
  Widget build(BuildContext context) {
    return LayoutBuilder(
      builder: (BuildContext context, BoxConstraints constraints) {
        final bool expanded = constraints.maxWidth >= kExpandedBreakpoint;
        if (expanded) {
          return _buildExpandedScaffold();
        }
        return _buildCompactScaffold();
      },
    );
  }

  Widget _buildExpandedScaffold() {
    return Scaffold(
      body: Row(
        children: <Widget>[
          NavigationRail(
            selectedIndex: _selectedIndex,
            onDestinationSelected: _selectTab,
            labelType: NavigationRailLabelType.all,
            destinations: _kDestinations
                .map(
                  (_NavItem item) => NavigationRailDestination(
                    icon: Icon(item.icon),
                    label: Text(item.label),
                  ),
                )
                .toList(),
          ),
          const VerticalDivider(width: 1),
          Expanded(child: _buildActivePage(expanded: true)),
        ],
      ),
    );
  }

  Widget _buildCompactScaffold() {
    final int compactIndex = _selectedIndex.clamp(0, 4);
    return Scaffold(
      appBar: AppBar(
        title: Text(_kDestinations[_selectedIndex].label),
        actions: <Widget>[
          IconButton(
            tooltip: 'Monitor Inalámbrico',
            icon: const Icon(Icons.monitor),
            onPressed: () => _selectTab(5),
          ),
          IconButton(
            tooltip: 'Ajustes',
            icon: const Icon(Icons.settings),
            onPressed: () => _selectTab(6),
          ),
        ],
      ),
      body: _buildActivePage(expanded: false),
      bottomNavigationBar: NavigationBar(
        selectedIndex: compactIndex,
        onDestinationSelected: _selectTab,
        destinations: _kDestinations
            .take(5)
            .map(
              (_NavItem item) => NavigationDestination(
                icon: Icon(item.icon),
                label: item.label,
              ),
            )
            .toList(),
      ),
    );
  }
}
