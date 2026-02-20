import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../providers/connection_provider.dart';
import '../services/ws_client.dart' show WsConnectionState;
import 'home_screen.dart';

class DiscoveryScreen extends ConsumerStatefulWidget {
  const DiscoveryScreen({super.key});

  @override
  ConsumerState<DiscoveryScreen> createState() => _DiscoveryScreenState();
}

class _DiscoveryScreenState extends ConsumerState<DiscoveryScreen> {
  final _hostController = TextEditingController();
  final _portController = TextEditingController(text: '7878');
  final _pairingController = TextEditingController();

  bool _isConnecting = false;
  bool _showPairingDialog = false;
  String? _error;

  @override
  void initState() {
    super.initState();
    // Pre-fill saved connection
    final auth = ref.read(authServiceProvider);
    if (auth.host != null) {
      _hostController.text = auth.host!;
      _portController.text = auth.port.toString();
    }
  }

  @override
  void dispose() {
    _hostController.dispose();
    _portController.dispose();
    _pairingController.dispose();
    super.dispose();
  }

  Future<void> _connect() async {
    final host = _hostController.text.trim();
    final port = int.tryParse(_portController.text.trim()) ?? 7878;
    if (host.isEmpty) {
      setState(() => _error = 'Please enter a host address');
      return;
    }

    setState(() {
      _isConnecting = true;
      _error = null;
    });

    final client = ref.read(wsClientProvider);
    try {
      await client.connect(host, port);

      // Wait for authenticating state
      await client.connectionState
          .firstWhere((s) => s != WsConnectionState.connecting)
          .timeout(const Duration(seconds: 5));

      if (client.currentState == WsConnectionState.authenticating) {
        // Try auto-auth with saved token
        final auth = ref.read(authServiceProvider);
        if (auth.token != null) {
          try {
            final result = await client.authenticate(auth.token!);
            if (result.success && mounted) {
              _navigateToHome();
              return;
            }
          } catch (_) {
            // Token invalid, fall through to pairing
          }
        }

        // Show pairing dialog
        if (mounted) {
          setState(() {
            _isConnecting = false;
            _showPairingDialog = true;
          });
        }
      } else {
        setState(() {
          _isConnecting = false;
          _error = 'Failed to connect — check host and port';
        });
      }
    } catch (e) {
      if (mounted) {
        setState(() {
          _isConnecting = false;
          _error = 'Connection failed: $e';
        });
      }
    }
  }

  Future<void> _pair() async {
    final code = _pairingController.text.trim();
    if (code.length != 6) {
      setState(() => _error = 'Enter a 6-digit pairing code');
      return;
    }

    setState(() {
      _isConnecting = true;
      _error = null;
    });

    final client = ref.read(wsClientProvider);
    try {
      final result = await client.pair(code, 'Codeck Mobile');
      if (result.success && result.token != null) {
        final auth = ref.read(authServiceProvider);
        await auth.saveConnection(
          host: _hostController.text.trim(),
          port: int.tryParse(_portController.text.trim()) ?? 7878,
          token: result.token!,
        );
        if (mounted) _navigateToHome();
      } else {
        setState(() {
          _isConnecting = false;
          _error = result.message;
        });
      }
    } catch (e) {
      if (mounted) {
        setState(() {
          _isConnecting = false;
          _error = 'Pairing failed: $e';
        });
      }
    }
  }

  void _navigateToHome() {
    Navigator.of(context).pushReplacement(
      MaterialPageRoute(builder: (_) => const HomeScreen()),
    );
  }

  @override
  Widget build(BuildContext context) {
    return Scaffold(
      appBar: AppBar(title: const Text('Codeck')),
      body: Padding(
        padding: const EdgeInsets.all(24),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            const Spacer(),
            Text(
              'Connect to Daemon',
              style: Theme.of(context).textTheme.headlineSmall,
              textAlign: TextAlign.center,
            ),
            const SizedBox(height: 32),
            TextField(
              controller: _hostController,
              decoration: const InputDecoration(
                labelText: 'Host / IP Address',
                hintText: '192.168.1.100',
                border: OutlineInputBorder(),
                prefixIcon: Icon(Icons.computer),
              ),
              keyboardType: TextInputType.url,
            ),
            const SizedBox(height: 12),
            TextField(
              controller: _portController,
              decoration: const InputDecoration(
                labelText: 'Port',
                border: OutlineInputBorder(),
                prefixIcon: Icon(Icons.tag),
              ),
              keyboardType: TextInputType.number,
            ),
            const SizedBox(height: 16),
            if (_error != null)
              Padding(
                padding: const EdgeInsets.only(bottom: 12),
                child: Text(
                  _error!,
                  style: const TextStyle(color: Colors.red),
                  textAlign: TextAlign.center,
                ),
              ),
            if (!_showPairingDialog) ...[
              FilledButton.icon(
                onPressed: _isConnecting ? null : _connect,
                icon: _isConnecting
                    ? const SizedBox(
                        width: 16,
                        height: 16,
                        child: CircularProgressIndicator(strokeWidth: 2),
                      )
                    : const Icon(Icons.link),
                label: Text(_isConnecting ? 'Connecting...' : 'Connect'),
              ),
            ],
            if (_showPairingDialog) ...[
              const SizedBox(height: 8),
              Text(
                'Enter the 6-digit pairing code\nshown on your PC terminal',
                style: Theme.of(context).textTheme.bodyMedium,
                textAlign: TextAlign.center,
              ),
              const SizedBox(height: 12),
              TextField(
                controller: _pairingController,
                decoration: const InputDecoration(
                  labelText: 'Pairing Code',
                  border: OutlineInputBorder(),
                  prefixIcon: Icon(Icons.vpn_key),
                ),
                keyboardType: TextInputType.number,
                maxLength: 6,
                textAlign: TextAlign.center,
                style: const TextStyle(
                  fontSize: 24,
                  letterSpacing: 8,
                  fontWeight: FontWeight.bold,
                ),
              ),
              const SizedBox(height: 8),
              FilledButton.icon(
                onPressed: _isConnecting ? null : _pair,
                icon: _isConnecting
                    ? const SizedBox(
                        width: 16,
                        height: 16,
                        child: CircularProgressIndicator(strokeWidth: 2),
                      )
                    : const Icon(Icons.lock_open),
                label: Text(_isConnecting ? 'Pairing...' : 'Pair'),
              ),
            ],
            const Spacer(flex: 2),
            // Saved connection shortcut
            if (ref.read(authServiceProvider).hasSavedConnection &&
                !_showPairingDialog)
              TextButton(
                onPressed: _isConnecting ? null : _connect,
                child: const Text('Reconnect to last daemon'),
              ),
          ],
        ),
      ),
    );
  }
}
