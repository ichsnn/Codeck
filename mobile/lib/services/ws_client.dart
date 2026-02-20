import 'dart:async';
import 'dart:convert';

import 'package:web_socket_channel/web_socket_channel.dart';

import '../models/protocol.dart';

// ── Connection state machine ─────────────────────────────────

enum WsConnectionState {
  disconnected,
  connecting,
  authenticating,
  connected,
}

class WsClient {
  WebSocketChannel? _channel;
  StreamSubscription? _subscription;

  final _serverMessages = StreamController<ServerMessage>.broadcast();
  final _connectionState = StreamController<WsConnectionState>.broadcast();

  WsConnectionState _state = WsConnectionState.disconnected;
  Timer? _heartbeatTimer;
  Timer? _reconnectTimer;
  int _reconnectAttempt = 0;

  String? _host;
  int? _port;
  String? _savedToken;

  /// Broadcast stream of parsed server messages.
  Stream<ServerMessage> get serverMessages => _serverMessages.stream;

  /// Broadcast stream of connection state changes.
  Stream<WsConnectionState> get connectionState => _connectionState.stream;

  /// Current connection state (synchronous).
  WsConnectionState get currentState => _state;

  // ── Connect ─────────────────────────────────────────────────

  Future<void> connect(String host, int port) async {
    _host = host;
    _port = port;
    _reconnectAttempt = 0;
    await _doConnect();
  }

  Future<void> _doConnect() async {
    _setState(WsConnectionState.connecting);

    await _subscription?.cancel();
    _channel = null;

    final uri = Uri.parse('ws://$_host:$_port');
    try {
      final channel = WebSocketChannel.connect(uri);
      await channel.ready;
      _channel = channel;
      _setState(WsConnectionState.authenticating);

      _subscription = channel.stream.listen(
        _onData,
        onError: _onError,
        onDone: _onDone,
      );

      _startHeartbeat();
    } catch (e) {
      _setState(WsConnectionState.disconnected);
      _scheduleReconnect();
    }
  }

  // ── Pair / Auth ─────────────────────────────────────────────

  /// Send PairRequest and wait for PairResult. Throws on timeout.
  Future<PairResultMsg> pair(String code, String deviceName) async {
    final completer = Completer<PairResultMsg>();

    late final StreamSubscription sub;
    sub = _serverMessages.stream.listen((msg) {
      if (msg is PairResultMsg) {
        sub.cancel();
        completer.complete(msg);
      }
    });

    _send(PairRequestMsg(code: code, deviceName: deviceName));

    final result = await completer.future.timeout(
      const Duration(seconds: 10),
      onTimeout: () {
        sub.cancel();
        throw TimeoutException('Pairing timed out');
      },
    );

    if (result.success) {
      _savedToken = result.token;
      _setState(WsConnectionState.connected);
    }
    return result;
  }

  /// Send Authenticate and wait for AuthResult. Throws on timeout.
  Future<AuthResultMsg> authenticate(String token) async {
    final completer = Completer<AuthResultMsg>();

    late final StreamSubscription sub;
    sub = _serverMessages.stream.listen((msg) {
      if (msg is AuthResultMsg) {
        sub.cancel();
        completer.complete(msg);
      }
    });

    _send(AuthenticateMsg(token));

    final result = await completer.future.timeout(
      const Duration(seconds: 10),
      onTimeout: () {
        sub.cancel();
        throw TimeoutException('Authentication timed out');
      },
    );

    if (result.success) {
      _savedToken = token;
      _setState(WsConnectionState.connected);
    }
    return result;
  }

  // ── Send helpers ────────────────────────────────────────────

  void sendPrompt(PromptRequest request) =>
      _send(SendPromptMsg(request));

  void sendPermissionResponse(String requestId, bool approved) =>
      _send(PermissionResponseMsg(
        PermissionResponse(requestId: requestId, approved: approved),
      ));

  void listProjects() => _send(const ListProjectsMsg());

  void cancelExecution() => _send(const CancelExecutionMsg());

  void switchProject(String path) => _send(SwitchProjectMsg(path));

  void getHistory({int limit = 50}) => _send(GetHistoryMsg(limit: limit));

  // ── Disconnect / Dispose ────────────────────────────────────

  void disconnect() {
    _reconnectTimer?.cancel();
    _heartbeatTimer?.cancel();
    _subscription?.cancel();
    _channel?.sink.close();
    _channel = null;
    _setState(WsConnectionState.disconnected);
  }

  void dispose() {
    disconnect();
    _serverMessages.close();
    _connectionState.close();
  }

  // ── Internals ───────────────────────────────────────────────

  void _send(ClientMessage msg) {
    final json = jsonEncode(msg.toJson());
    _channel?.sink.add(json);
  }

  void _setState(WsConnectionState s) {
    _state = s;
    _connectionState.add(s);
  }

  void _onData(dynamic data) {
    if (data is! String) return;
    try {
      final json = jsonDecode(data) as Map<String, dynamic>;
      final msg = ServerMessage.fromJson(json);
      _serverMessages.add(msg);
    } catch (e) {
      // Ignore unparseable messages
    }
  }

  void _onError(Object error) {
    _setState(WsConnectionState.disconnected);
    _scheduleReconnect();
  }

  void _onDone() {
    _heartbeatTimer?.cancel();
    if (_state != WsConnectionState.disconnected) {
      _setState(WsConnectionState.disconnected);
      _scheduleReconnect();
    }
  }

  // ── Heartbeat ───────────────────────────────────────────────

  void _startHeartbeat() {
    _heartbeatTimer?.cancel();
    _heartbeatTimer = Timer.periodic(const Duration(seconds: 5), (_) {
      if (_state == WsConnectionState.connected) {
        _send(PingMsg(DateTime.now().millisecondsSinceEpoch));
      }
    });
  }

  // ── Reconnect with exponential backoff ──────────────────────

  void _scheduleReconnect() {
    if (_host == null || _port == null) return;

    _reconnectTimer?.cancel();
    final delay = _reconnectDelay();
    _reconnectTimer = Timer(delay, () async {
      _reconnectAttempt++;
      await _doConnect();

      // Auto re-auth with saved token on reconnect
      if (_state == WsConnectionState.authenticating && _savedToken != null) {
        try {
          await authenticate(_savedToken!);
        } catch (_) {
          // Will trigger another reconnect via _onDone
        }
      }
    });
  }

  Duration _reconnectDelay() {
    final seconds = (1 << _reconnectAttempt).clamp(1, 30);
    return Duration(seconds: seconds);
  }
}
