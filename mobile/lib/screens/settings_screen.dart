import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../providers/connection_provider.dart';
import '../services/ws_client.dart' show WsConnectionState;
import '../widgets/connection_badge.dart';
import 'discovery_screen.dart';

class SettingsScreen extends ConsumerStatefulWidget {
  const SettingsScreen({super.key});

  @override
  ConsumerState<SettingsScreen> createState() => _SettingsScreenState();
}

class _SettingsScreenState extends ConsumerState<SettingsScreen> {
  void _disconnect() async {
    ref.read(wsClientProvider).disconnect();
    await ref.read(authServiceProvider).clear();
    if (mounted) {
      Navigator.of(context, rootNavigator: true).pushAndRemoveUntil(
        MaterialPageRoute(builder: (_) => const DiscoveryScreen()),
        (_) => false,
      );
    }
  }

  @override
  Widget build(BuildContext context) {
    final auth = ref.read(authServiceProvider);
    final connState = ref.watch(connectionStateProvider);
    final settings = ref.watch(settingsServiceProvider);

    final isConnected =
        connState.whenOrNull(data: (s) => s == WsConnectionState.connected) ??
            false;

    return Scaffold(
      appBar: AppBar(
        title: const Text('Settings'),
        actions: const [ConnectionBadge(), SizedBox(width: 8)],
      ),
      body: ListView(
        children: [
          // ── Connection section ──
          const _SectionHeader(title: 'Connection'),
          ListTile(
            leading: const Icon(Icons.computer),
            title: const Text('Host'),
            subtitle: Text(auth.host ?? 'Not connected'),
          ),
          ListTile(
            leading: const Icon(Icons.tag),
            title: const Text('Port'),
            subtitle: Text('${auth.port}'),
          ),
          ListTile(
            leading: Icon(
              isConnected ? Icons.check_circle : Icons.cancel,
              color: isConnected ? Colors.green : Colors.red,
            ),
            title: const Text('Status'),
            subtitle: Text(isConnected ? 'Connected' : 'Disconnected'),
          ),

          const Divider(),

          // ── Auto-approve section ──
          const _SectionHeader(title: 'Auto-approve'),
          SwitchListTile(
            secondary: const Icon(Icons.visibility),
            title: const Text('Low-risk actions'),
            subtitle: const Text('Read files, list directories'),
            value: settings.autoApproveLow,
            onChanged: (value) {
              settings.setAutoApproveLow(value);
              setState(() {});
            },
          ),
          SwitchListTile(
            secondary: const Icon(Icons.edit),
            title: const Text('Medium-risk actions'),
            subtitle: const Text('Edit, create files'),
            value: settings.autoApproveMedium,
            onChanged: (value) {
              settings.setAutoApproveMedium(value);
              setState(() {});
            },
          ),

          const Divider(),

          // ── Actions section ──
          const _SectionHeader(title: 'Actions'),
          ListTile(
            leading: const Icon(Icons.logout, color: Colors.red),
            title: const Text('Disconnect'),
            subtitle: const Text('Disconnect and return to pairing'),
            onTap: _disconnect,
          ),

          const SizedBox(height: 32),
          Center(
            child: Text(
              'Codeck v0.1.0',
              style: Theme.of(context).textTheme.bodySmall,
            ),
          ),
          const SizedBox(height: 16),
        ],
      ),
    );
  }
}

class _SectionHeader extends StatelessWidget {
  final String title;
  const _SectionHeader({required this.title});

  @override
  Widget build(BuildContext context) {
    return Padding(
      padding: const EdgeInsets.fromLTRB(16, 16, 16, 4),
      child: Text(
        title,
        style: Theme.of(context).textTheme.titleSmall?.copyWith(
              color: Theme.of(context).colorScheme.primary,
            ),
      ),
    );
  }
}
