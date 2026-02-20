import 'package:shared_preferences/shared_preferences.dart';

class AuthService {
  final SharedPreferences _prefs;

  static const _keyHost = 'daemon_host';
  static const _keyPort = 'daemon_port';
  static const _keyToken = 'jwt_token';

  AuthService(this._prefs);

  // ── Host ──────────────────────────────────────────────────────

  String? get host => _prefs.getString(_keyHost);
  Future<void> setHost(String host) => _prefs.setString(_keyHost, host);

  // ── Port ──────────────────────────────────────────────────────

  int get port => _prefs.getInt(_keyPort) ?? 7878;
  Future<void> setPort(int port) => _prefs.setInt(_keyPort, port);

  // ── Token ─────────────────────────────────────────────────────

  String? get token => _prefs.getString(_keyToken);
  Future<void> setToken(String token) => _prefs.setString(_keyToken, token);

  // ── Helpers ───────────────────────────────────────────────────

  bool get hasSavedConnection => host != null && token != null;

  Future<void> saveConnection({
    required String host,
    required int port,
    required String token,
  }) async {
    await Future.wait([
      setHost(host),
      setPort(port),
      setToken(token),
    ]);
  }

  Future<void> clear() async {
    await Future.wait([
      _prefs.remove(_keyHost),
      _prefs.remove(_keyPort),
      _prefs.remove(_keyToken),
    ]);
  }
}
