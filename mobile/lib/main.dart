import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:google_fonts/google_fonts.dart';
import 'package:shared_preferences/shared_preferences.dart';

import 'providers/connection_provider.dart';
import 'screens/discovery_screen.dart';
import 'screens/home_screen.dart';
import 'services/ws_client.dart' show WsConnectionState;

void main() async {
  WidgetsFlutterBinding.ensureInitialized();
  final prefs = await SharedPreferences.getInstance();

  runApp(
    ProviderScope(
      overrides: [
        sharedPreferencesProvider.overrideWithValue(prefs),
      ],
      child: const CodeckApp(),
    ),
  );
}

class CodeckApp extends ConsumerStatefulWidget {
  const CodeckApp({super.key});

  @override
  ConsumerState<CodeckApp> createState() => _CodeckAppState();
}

class _CodeckAppState extends ConsumerState<CodeckApp> {
  @override
  void initState() {
    super.initState();
    _tryAutoConnect();
  }

  Future<void> _tryAutoConnect() async {
    final auth = ref.read(authServiceProvider);
    if (!auth.hasSavedConnection) return;

    final client = ref.read(wsClientProvider);
    try {
      await client.connect(auth.host!, auth.port);

      await client.connectionState
          .firstWhere((s) => s != WsConnectionState.connecting)
          .timeout(const Duration(seconds: 5));

      if (client.currentState == WsConnectionState.authenticating &&
          auth.token != null) {
        await client.authenticate(auth.token!);
      }
    } catch (_) {
      // Auto-connect failed — user will land on DiscoveryScreen
    }
  }

  @override
  Widget build(BuildContext context) {
    final auth = ref.read(authServiceProvider);
    final connState = ref.watch(connectionStateProvider);

    // If connected, go to home. Otherwise discovery.
    final isConnected =
        connState.whenOrNull(data: (s) => s == WsConnectionState.connected) ??
            false;

    return MaterialApp(
      title: 'Codeck',
      debugShowCheckedModeBanner: false,
      theme: ThemeData(
        brightness: Brightness.dark,
        colorSchemeSeed: Colors.blue,
        useMaterial3: true,
        textTheme: GoogleFonts.interTextTheme(
          ThemeData(brightness: Brightness.dark).textTheme,
        ),
      ),
      home: (isConnected || auth.hasSavedConnection)
          ? const HomeScreen()
          : const DiscoveryScreen(),
    );
  }
}
