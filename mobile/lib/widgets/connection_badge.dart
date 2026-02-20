import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../providers/connection_provider.dart';
import '../services/ws_client.dart' show WsConnectionState;

class ConnectionBadge extends ConsumerWidget {
  const ConnectionBadge({super.key});

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final stateAsync = ref.watch(connectionStateProvider);

    final state = stateAsync.whenOrNull(data: (s) => s) ??
        WsConnectionState.disconnected;

    final (color, label) = switch (state) {
      WsConnectionState.connected => (Colors.green, 'Connected'),
      WsConnectionState.authenticating => (Colors.orange, 'Authenticating'),
      WsConnectionState.connecting => (Colors.orange, 'Connecting'),
      WsConnectionState.disconnected => (Colors.red, 'Disconnected'),
    };

    return Row(
      mainAxisSize: MainAxisSize.min,
      children: [
        Container(
          width: 8,
          height: 8,
          decoration: BoxDecoration(shape: BoxShape.circle, color: color),
        ),
        const SizedBox(width: 6),
        Text(label, style: TextStyle(color: color, fontSize: 12)),
      ],
    );
  }
}
