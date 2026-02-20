import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../models/protocol.dart';
import '../providers/connection_provider.dart';
import '../providers/execution_provider.dart';
import '../widgets/output_tile.dart';
import '../widgets/permission_dialog.dart';
import 'diff_screen.dart';

class OutputScreen extends ConsumerStatefulWidget {
  const OutputScreen({super.key});

  @override
  ConsumerState<OutputScreen> createState() => _OutputScreenState();
}

class _OutputScreenState extends ConsumerState<OutputScreen> {
  final _scrollController = ScrollController();
  bool _permissionSheetOpen = false;

  @override
  void dispose() {
    _scrollController.dispose();
    super.dispose();
  }

  void _scrollToBottom() {
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (_scrollController.hasClients) {
        _scrollController.animateTo(
          _scrollController.position.maxScrollExtent,
          duration: const Duration(milliseconds: 100),
          curve: Curves.easeOut,
        );
      }
    });
  }

  void _showPermissionSheet() {
    if (_permissionSheetOpen) return;
    final exec = ref.read(executionProvider);
    final request = exec.pendingPermission;
    if (request == null) return;

    _permissionSheetOpen = true;
    showModalBottomSheet(
      context: context,
      isDismissible: false,
      enableDrag: false,
      builder: (_) => PermissionDialog(
        request: request,
        onRespond: (approved) {
          ref.read(wsClientProvider).sendPermissionResponse(
                request.id,
                approved,
              );
          ref.read(executionProvider.notifier).clearPermission();
          ref
              .read(notificationServiceProvider)
              .cancelNotificationForRequest(request.id);
          Navigator.of(context).pop();
          _permissionSheetOpen = false;
        },
      ),
    ).whenComplete(() => _permissionSheetOpen = false);
  }

  @override
  Widget build(BuildContext context) {
    final exec = ref.watch(executionProvider);

    // Auto-scroll when new chunks arrive
    if (exec.outputChunks.isNotEmpty) {
      _scrollToBottom();
    }

    // Show permission dialog when pending
    if (exec.pendingPermission != null && !_permissionSheetOpen) {
      WidgetsBinding.instance.addPostFrameCallback((_) {
        _showPermissionSheet();
      });
    }

    final title = exec.isRunning
        ? 'Running...'
        : exec.summary != null
            ? (exec.summary!.success ? 'Complete' : 'Failed')
            : 'Output';

    return Scaffold(
      appBar: AppBar(
        title: Text(title),
        actions: [
          if (exec.isRunning)
            IconButton(
              icon: const Icon(Icons.stop),
              tooltip: 'Cancel execution',
              onPressed: () {
                ref.read(wsClientProvider).cancelExecution();
              },
            ),
        ],
      ),
      body: Column(
        children: [
          Expanded(
            child: exec.outputChunks.isEmpty
                ? const Center(
                    child: Column(
                      mainAxisSize: MainAxisSize.min,
                      children: [
                        CircularProgressIndicator(),
                        SizedBox(height: 16),
                        Text('Waiting for output...'),
                      ],
                    ),
                  )
                : ListView.builder(
                    controller: _scrollController,
                    itemCount: exec.outputChunks.length,
                    itemBuilder: (_, i) =>
                        OutputTile(chunk: exec.outputChunks[i]),
                  ),
          ),
          // Completion bar
          if (exec.summary != null)
            _CompletionBar(
              summary: exec.summary!,
              onViewChanges: exec.summary!.filesChanged.isNotEmpty
                  ? () => Navigator.of(context).push(
                        MaterialPageRoute(
                          builder: (_) => DiffScreen(
                            changes: exec.summary!.filesChanged,
                          ),
                        ),
                      )
                  : null,
            ),
        ],
      ),
    );
  }
}

class _CompletionBar extends StatelessWidget {
  final ExecutionSummary summary;
  final VoidCallback? onViewChanges;
  const _CompletionBar({required this.summary, this.onViewChanges});

  @override
  Widget build(BuildContext context) {
    final color = summary.success ? Colors.green : Colors.red;
    final durationSecs = (summary.durationMs / 1000).toStringAsFixed(1);

    return Container(
      width: double.infinity,
      padding: const EdgeInsets.symmetric(horizontal: 16, vertical: 12),
      decoration: BoxDecoration(
        color: color.withAlpha(25),
        border: Border(top: BorderSide(color: color, width: 2)),
      ),
      child: Row(
        children: [
          Icon(
            summary.success ? Icons.check_circle : Icons.error,
            color: color,
            size: 20,
          ),
          const SizedBox(width: 8),
          Expanded(
            child: Text(
              summary.summary.isNotEmpty
                  ? summary.summary
                  : (summary.success ? 'Completed' : 'Failed'),
              style: TextStyle(color: color, fontSize: 13),
              maxLines: 2,
              overflow: TextOverflow.ellipsis,
            ),
          ),
          Text(
            '${durationSecs}s',
            style: TextStyle(color: color, fontSize: 12),
          ),
          if (summary.filesChanged.isNotEmpty) ...[
            const SizedBox(width: 8),
            ActionChip(
              avatar: const Icon(Icons.difference, size: 16),
              label: Text('${summary.filesChanged.length} files'),
              visualDensity: VisualDensity.compact,
              onPressed: onViewChanges,
            ),
          ],
        ],
      ),
    );
  }
}
