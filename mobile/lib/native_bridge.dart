import 'package:flutter/services.dart';

class PickedImageResult {
  final String name;
  final String file;
  final String path;

  PickedImageResult({
    required this.name,
    required this.file,
    required this.path,
  });
}

class NativeBridge {
  static const _channel = MethodChannel('com.causprax.tasks/native');

  static Future<String> getDataDir() async {
    final res = await _channel.invokeMethod<String>('getDataDir');
    return res ?? '';
  }

  static Future<bool> openUrl(String url) async {
    try {
      final res = await _channel.invokeMethod<bool>('openUrl', {'url': url});
      return res == true;
    } catch (_) {
      return false;
    }
  }

  static Future<bool> openFile(String path) async {
    try {
      final res = await _channel.invokeMethod<bool>('openFile', {'path': path});
      return res == true;
    } catch (_) {
      return false;
    }
  }

  static Future<PickedImageResult?> pickImage(int taskId) async {
    try {
      final res = await _channel.invokeMethod<Map>('pickImage', {
        'taskId': taskId.toString(),
      });
      if (res == null) return null;
      return PickedImageResult(
        name: (res['name'] ?? 'image.png').toString(),
        file: (res['file'] ?? '').toString(),
        path: (res['path'] ?? '').toString(),
      );
    } catch (_) {
      return null;
    }
  }

  static Future<String?> exportBackup(String json, String fileName) async {
    final res = await _channel.invokeMethod<String>('exportBackup', {
      'json': json,
      'fileName': fileName,
    });
    return res;
  }

  static Future<String?> importBackup() async {
    final res = await _channel.invokeMethod<String>('importBackup');
    return res;
  }
}
