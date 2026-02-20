import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:uuid/uuid.dart';

import '../models/protocol.dart';
import '../providers/connection_provider.dart';
import '../providers/daemon_provider.dart';
import '../providers/execution_provider.dart';
import '../widgets/connection_badge.dart';
import 'discovery_screen.dart';
import 'output_screen.dart';

class HomeScreen extends ConsumerStatefulWidget {
  const HomeScreen({super.key});

  @override
  ConsumerState<HomeScreen> createState() => _HomeScreenState();
}

class _HomeScreenState extends ConsumerState<HomeScreen> {
  final _promptController = TextEditingController();
  static const _uuid = Uuid();

  @override
  void initState() {
    super.initState();
    // Request projects list on connect
    WidgetsBinding.instance.addPostFrameCallback((_) {
      ref.read(wsClientProvider).listProjects();
    });
  }

  @override
  void dispose() {
    _promptController.dispose();
    super.dispose();
  }

  void _sendPrompt() {
    final prompt = _promptController.text.trim();
    if (prompt.isEmpty) return;

    final request = PromptRequest(
      id: _uuid.v4(),
      prompt: prompt,
    );

    ref.read(executionProvider.notifier).startExecution();
    ref.read(wsClientProvider).sendPrompt(request);
    _promptController.clear();

    Navigator.of(context).push(
      MaterialPageRoute(builder: (_) => const OutputScreen()),
    );
  }

  void _disconnect() {
    ref.read(wsClientProvider).disconnect();
    Navigator.of(context).pushReplacement(
      MaterialPageRoute(builder: (_) => const DiscoveryScreen()),
    );
  }

  @override
  Widget build(BuildContext context) {
    final status = ref.watch(daemonStatusProvider);

    return Scaffold(
      appBar: AppBar(
        title: const Text('Codeck'),
        actions: [
          const ConnectionBadge(),
          const SizedBox(width: 8),
          IconButton(
            icon: const Icon(Icons.logout),
            tooltip: 'Disconnect',
            onPressed: _disconnect,
          ),
        ],
      ),
      body: Column(
        children: [
          // Status card
          if (status != null) _StatusCard(status: status),

          const Spacer(),

          // Prompt input
          Padding(
            padding: const EdgeInsets.all(16),
            child: Row(
              children: [
                Expanded(
                  child: TextField(
                    controller: _promptController,
                    decoration: const InputDecoration(
                      hintText: 'Enter prompt for Claude Code...',
                      border: OutlineInputBorder(),
                    ),
                    maxLines: 3,
                    minLines: 1,
                    textInputAction: TextInputAction.send,
                    onSubmitted: (_) => _sendPrompt(),
                  ),
                ),
                const SizedBox(width: 8),
                IconButton.filled(
                  onPressed: _sendPrompt,
                  icon: const Icon(Icons.send),
                  tooltip: 'Send prompt',
                ),
              ],
            ),
          ),
        ],
      ),
    );
  }
}

class _StatusCard extends StatelessWidget {
  final DaemonStatus status;
  const _StatusCard({required this.status});

  String _formatUptime(int secs) {
    final h = secs ~/ 3600;
    final m = (secs % 3600) ~/ 60;
    final s = secs % 60;
    if (h > 0) return '${h}h ${m}m';
    if (m > 0) return '${m}m ${s}s';
    return '${s}s';
  }

  @override
  Widget build(BuildContext context) {
    return Card(
      margin: const EdgeInsets.all(16),
      child: Padding(
        padding: const EdgeInsets.all(16),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Row(
              children: [
                const Icon(Icons.dns, size: 20),
                const SizedBox(width: 8),
                Text(
                  'Daemon v${status.version}',
                  style: Theme.of(context).textTheme.titleSmall,
                ),
                const Spacer(),
                Text(
                  'up ${_formatUptime(status.uptimeSecs)}',
                  style: Theme.of(context).textTheme.bodySmall,
                ),
              ],
            ),
            const Divider(height: 16),
            _row('Project', status.activeProject ?? 'None'),
            const SizedBox(height: 4),
            _row(
              'Claude Code',
              status.claudeCodeRunning ? 'Running' : 'Idle',
            ),
            const SizedBox(height: 4),
            _row('Connected devices', '${status.connectedDevices}'),
          ],
        ),
      ),
    );
  }

  Widget _row(String label, String value) {
    return Row(
      mainAxisAlignment: MainAxisAlignment.spaceBetween,
      children: [
        Text(label, style: const TextStyle(fontSize: 13)),
        Text(
          value,
          style: const TextStyle(fontSize: 13, fontWeight: FontWeight.w600),
        ),
      ],
    );
  }
}
