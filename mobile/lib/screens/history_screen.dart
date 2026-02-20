import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../models/protocol.dart';
import '../providers/connection_provider.dart';
import '../providers/daemon_provider.dart';
import '../widgets/connection_badge.dart';

class HistoryScreen extends ConsumerStatefulWidget {
  const HistoryScreen({super.key});

  @override
  ConsumerState<HistoryScreen> createState() => _HistoryScreenState();
}

class _HistoryScreenState extends ConsumerState<HistoryScreen> {
  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addPostFrameCallback((_) {
      ref.read(wsClientProvider).getHistory();
    });
  }

  Future<void> _refresh() async {
    ref.read(wsClientProvider).getHistory();
    // Give daemon a moment to respond
    await Future.delayed(const Duration(milliseconds: 500));
  }

  @override
  Widget build(BuildContext context) {
    final sessions = ref.watch(sessionHistoryProvider);

    return Scaffold(
      appBar: AppBar(
        title: const Text('History'),
        actions: const [ConnectionBadge(), SizedBox(width: 8)],
      ),
      body: sessions.isEmpty
          ? const Center(child: Text('No sessions yet'))
          : RefreshIndicator(
              onRefresh: _refresh,
              child: ListView.builder(
                itemCount: sessions.length,
                itemBuilder: (context, index) =>
                    _SessionTile(session: sessions[index]),
              ),
            ),
    );
  }
}

class _SessionTile extends StatelessWidget {
  final SessionRecord session;
  const _SessionTile({required this.session});

  String _relativeTime(String timestamp) {
    try {
      final dt = DateTime.parse(timestamp);
      final diff = DateTime.now().difference(dt);
      if (diff.inDays > 0) return '${diff.inDays}d ago';
      if (diff.inHours > 0) return '${diff.inHours}h ago';
      if (diff.inMinutes > 0) return '${diff.inMinutes}m ago';
      return 'just now';
    } catch (_) {
      return timestamp;
    }
  }

  @override
  Widget build(BuildContext context) {
    return ListTile(
      leading: Icon(
        session.success ? Icons.check_circle : Icons.error,
        color: session.success ? Colors.green : Colors.red,
      ),
      title: Text(
        session.prompt,
        maxLines: 2,
        overflow: TextOverflow.ellipsis,
      ),
      subtitle: Text(
        '${session.filesChanged} file${session.filesChanged == 1 ? '' : 's'} changed',
      ),
      trailing: Text(
        _relativeTime(session.timestamp),
        style: Theme.of(context).textTheme.bodySmall,
      ),
    );
  }
}
