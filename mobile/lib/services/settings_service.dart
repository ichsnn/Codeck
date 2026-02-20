import 'package:shared_preferences/shared_preferences.dart';

class SettingsService {
  final SharedPreferences _prefs;

  static const _keyAutoApproveLow = 'auto_approve_low';
  static const _keyAutoApproveMedium = 'auto_approve_medium';

  SettingsService(this._prefs);

  bool get autoApproveLow => _prefs.getBool(_keyAutoApproveLow) ?? false;
  Future<void> setAutoApproveLow(bool value) =>
      _prefs.setBool(_keyAutoApproveLow, value);

  bool get autoApproveMedium => _prefs.getBool(_keyAutoApproveMedium) ?? false;
  Future<void> setAutoApproveMedium(bool value) =>
      _prefs.setBool(_keyAutoApproveMedium, value);
}
