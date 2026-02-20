import 'dart:async';
import 'dart:io' show Platform;

import 'package:flutter/widgets.dart';
import 'package:flutter_local_notifications/flutter_local_notifications.dart';

import '../models/protocol.dart';
import 'ws_client.dart';

class NotificationService with WidgetsBindingObserver {
  final WsClient _wsClient;
  final _plugin = FlutterLocalNotificationsPlugin();

  StreamSubscription? _messageSub;
  bool _isInForeground = true;

  /// Maps notification ID → permission request ID for action routing.
  final Map<int, String> _pendingNotifications = {};
  int _nextNotificationId = 1000;

  NotificationService(this._wsClient);

  // ── Lifecycle ──────────────────────────────────────────────────

  Future<void> init() async {
    // Android init
    const androidSettings =
        AndroidInitializationSettings('@mipmap/ic_launcher');

    // iOS / macOS init with notification categories
    final darwinSettings = DarwinInitializationSettings(
      requestAlertPermission: true,
      requestBadgePermission: true,
      requestSoundPermission: true,
      notificationCategories: [
        DarwinNotificationCategory(
          'permission_request',
          actions: [
            DarwinNotificationAction.plain(
              'approve',
              'Approve',
              options: {DarwinNotificationActionOption.foreground},
            ),
            DarwinNotificationAction.plain(
              'reject',
              'Reject',
              options: {DarwinNotificationActionOption.destructive},
            ),
          ],
        ),
      ],
    );

    final initSettings = InitializationSettings(
      android: androidSettings,
      iOS: darwinSettings,
      macOS: darwinSettings,
    );

    await _plugin.initialize(
      initSettings,
      onDidReceiveNotificationResponse: _onNotificationResponse,
    );

    // Create Android notification channel
    if (Platform.isAndroid) {
      await _plugin
          .resolvePlatformSpecificImplementation<
              AndroidFlutterLocalNotificationsPlugin>()
          ?.createNotificationChannel(
            const AndroidNotificationChannel(
              'codeck_permissions',
              'Permission Requests',
              description:
                  'Notifications for Claude Code permission requests',
              importance: Importance.high,
            ),
          );
    }

    // Track app lifecycle
    WidgetsBinding.instance.addObserver(this);

    // Listen to server messages
    _messageSub = _wsClient.serverMessages.listen(_onServerMessage);
  }

  @override
  void didChangeAppLifecycleState(AppLifecycleState state) {
    _isInForeground = state == AppLifecycleState.resumed;
  }

  void dispose() {
    _messageSub?.cancel();
    WidgetsBinding.instance.removeObserver(this);
  }

  // ── Message handling ───────────────────────────────────────────

  void _onServerMessage(ServerMessage msg) {
    if (msg is PermissionRequestMsg && !_isInForeground) {
      _showPermissionNotification(msg.request);
    }
  }

  Future<void> _showPermissionNotification(PermissionRequest request) async {
    final id = _nextNotificationId++;
    _pendingNotifications[id] = request.id;

    final riskLabel = request.riskLevel.name.toUpperCase();

    // Android notification details with action buttons
    const androidDetails = AndroidNotificationDetails(
      'codeck_permissions',
      'Permission Requests',
      channelDescription:
          'Notifications for Claude Code permission requests',
      importance: Importance.high,
      priority: Priority.high,
      actions: [
        AndroidNotificationAction(
          'approve',
          'Approve',
          showsUserInterface: true,
        ),
        AndroidNotificationAction(
          'reject',
          'Reject',
          showsUserInterface: true,
        ),
      ],
    );

    // iOS / macOS details with category for actions
    const darwinDetails = DarwinNotificationDetails(
      categoryIdentifier: 'permission_request',
    );

    const details = NotificationDetails(
      android: androidDetails,
      iOS: darwinDetails,
      macOS: darwinDetails,
    );

    await _plugin.show(
      id,
      '[$riskLabel] ${request.action}',
      request.detail,
      details,
    );
  }

  // ── Notification response ──────────────────────────────────────

  void _onNotificationResponse(NotificationResponse response) {
    final requestId = _pendingNotifications.remove(response.id);
    if (requestId == null) return;

    final actionId = response.actionId;

    if (actionId == 'approve') {
      _wsClient.sendPermissionResponse(requestId, true);
    } else if (actionId == 'reject') {
      _wsClient.sendPermissionResponse(requestId, false);
    }
    // Body tap (no actionId) — app comes to foreground, in-app dialog handles it.
  }

  // ── Public API ─────────────────────────────────────────────────

  /// Cancel a notification after the user responded via the in-app dialog.
  void cancelNotificationForRequest(String requestId) {
    final entry = _pendingNotifications.entries
        .where((e) => e.value == requestId)
        .firstOrNull;
    if (entry != null) {
      _plugin.cancel(entry.key);
      _pendingNotifications.remove(entry.key);
    }
  }
}
