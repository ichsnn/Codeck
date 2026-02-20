import 'dart:async';

import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../models/protocol.dart';
import '../services/settings_service.dart';
import '../services/ws_client.dart';
import 'connection_provider.dart';

class ExecutionState {
  final bool isRunning;
  final List<OutputChunk> outputChunks;
  final PermissionRequest? pendingPermission;
  final ExecutionSummary? summary;

  const ExecutionState({
    this.isRunning = false,
    this.outputChunks = const [],
    this.pendingPermission,
    this.summary,
  });

  ExecutionState copyWith({
    bool? isRunning,
    List<OutputChunk>? outputChunks,
    PermissionRequest? Function()? pendingPermission,
    ExecutionSummary? Function()? summary,
  }) {
    return ExecutionState(
      isRunning: isRunning ?? this.isRunning,
      outputChunks: outputChunks ?? this.outputChunks,
      pendingPermission: pendingPermission != null
          ? pendingPermission()
          : this.pendingPermission,
      summary: summary != null ? summary() : this.summary,
    );
  }
}

class ExecutionNotifier extends StateNotifier<ExecutionState> {
  StreamSubscription? _sub;
  final SettingsService _settings;
  final WsClient _wsClient;

  ExecutionNotifier(
    Stream<ServerMessage> messages,
    this._settings,
    this._wsClient,
  ) : super(const ExecutionState()) {
    _sub = messages.listen(_onMessage);
  }

  /// Call before sending a new prompt to reset state.
  void startExecution() {
    state = const ExecutionState(isRunning: true);
  }

  /// Mark pending permission as handled (after user responds).
  void clearPermission() {
    state = state.copyWith(pendingPermission: () => null);
  }

  void _onMessage(ServerMessage msg) {
    switch (msg) {
      case OutputChunkMsg(:final chunk):
        state = state.copyWith(
          outputChunks: [...state.outputChunks, chunk],
        );
      case PermissionRequestMsg(:final request):
        final autoApprove =
            (request.riskLevel == RiskLevel.low && _settings.autoApproveLow) ||
            (request.riskLevel == RiskLevel.medium && _settings.autoApproveMedium);
        if (autoApprove) {
          _wsClient.sendPermissionResponse(request.id, true);
        } else {
          state = state.copyWith(
            pendingPermission: () => request,
          );
        }
      case ExecutionCompleteMsg(:final summary):
        state = state.copyWith(
          isRunning: false,
          summary: () => summary,
        );
      case ErrorMsg(code: 'EXECUTION_ERROR'):
        state = state.copyWith(isRunning: false);
      default:
        break;
    }
  }

  @override
  void dispose() {
    _sub?.cancel();
    super.dispose();
  }
}

final executionProvider =
    StateNotifierProvider<ExecutionNotifier, ExecutionState>((ref) {
  final messages = ref.watch(wsClientProvider).serverMessages;
  final settings = ref.watch(settingsServiceProvider);
  final wsClient = ref.watch(wsClientProvider);
  return ExecutionNotifier(messages, settings, wsClient);
});
