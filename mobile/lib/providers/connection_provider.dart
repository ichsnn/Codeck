import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:shared_preferences/shared_preferences.dart';

import '../models/protocol.dart';
import '../services/auth_service.dart';
import '../services/notification_service.dart';
import '../services/settings_service.dart';
import '../services/ws_client.dart';

/// SharedPreferences instance — must be overridden in main.dart.
final sharedPreferencesProvider = Provider<SharedPreferences>(
  (_) => throw UnimplementedError('Override sharedPreferencesProvider'),
);

/// Singleton AuthService backed by SharedPreferences.
final authServiceProvider = Provider<AuthService>(
  (ref) => AuthService(ref.watch(sharedPreferencesProvider)),
);

/// Singleton WsClient — lives for the lifetime of the app.
final wsClientProvider = Provider<WsClient>((ref) {
  final client = WsClient();
  ref.onDispose(client.dispose);
  return client;
});

/// Stream of connection state changes.
final connectionStateProvider = StreamProvider<WsConnectionState>((ref) {
  final client = ref.watch(wsClientProvider);
  return client.connectionState;
});

/// Stream of all server messages (broadcast, used by other providers).
final serverMessageProvider = StreamProvider<ServerMessage>((ref) {
  final client = ref.watch(wsClientProvider);
  return client.serverMessages;
});

/// Singleton SettingsService backed by SharedPreferences.
final settingsServiceProvider = Provider<SettingsService>(
  (ref) => SettingsService(ref.watch(sharedPreferencesProvider)),
);

/// Singleton NotificationService for background permission notifications.
final notificationServiceProvider = Provider<NotificationService>((ref) {
  final client = ref.watch(wsClientProvider);
  final service = NotificationService(client);
  ref.onDispose(service.dispose);
  return service;
});
