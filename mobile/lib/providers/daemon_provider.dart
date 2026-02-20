import 'dart:async';

import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../models/protocol.dart';
import 'connection_provider.dart';

// ── DaemonStatus ──────────────────────────────────────────────

class DaemonStatusNotifier extends StateNotifier<DaemonStatus?> {
  StreamSubscription? _sub;

  DaemonStatusNotifier(Stream<ServerMessage> messages) : super(null) {
    _sub = messages.listen((msg) {
      if (msg is StatusUpdateMsg) {
        state = msg.status;
      }
    });
  }

  @override
  void dispose() {
    _sub?.cancel();
    super.dispose();
  }
}

final daemonStatusProvider =
    StateNotifierProvider<DaemonStatusNotifier, DaemonStatus?>((ref) {
  final messages = ref.watch(wsClientProvider).serverMessages;
  return DaemonStatusNotifier(messages);
});

// ── ProjectList ───────────────────────────────────────────────

class ProjectListNotifier extends StateNotifier<List<ProjectInfo>> {
  StreamSubscription? _sub;

  ProjectListNotifier(Stream<ServerMessage> messages) : super(const []) {
    _sub = messages.listen((msg) {
      if (msg is ProjectListMsg) {
        state = msg.projects;
      }
    });
  }

  @override
  void dispose() {
    _sub?.cancel();
    super.dispose();
  }
}

final projectListProvider =
    StateNotifierProvider<ProjectListNotifier, List<ProjectInfo>>((ref) {
  final messages = ref.watch(wsClientProvider).serverMessages;
  return ProjectListNotifier(messages);
});
