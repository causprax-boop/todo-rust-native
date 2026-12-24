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

class SharedContent {
  final String kind; // 'text' or 'image'
  final String value; // text/url for 'text', filename for 'image'
  final String name;

  SharedContent({required this.kind, required this.value, this.name = ''});
}

class NativeBridge {
  static const _channel = MethodChannel('com.causprax.tasks/native');

  static void listenSharedContent(Function(SharedContent) onShared) {
    _channel.setMethodCallHandler((call) async {
      if (call.method == 'onSharedContent' && call.arguments is Map) {
        final m = Map<String, dynamic>.from(call.arguments as Map);
        final kind = (m['kind'] ?? '').toString();
        if (kind == 'text') {
          onShared(SharedContent(kind: 'text', value: (m['value'] ?? '').toString()));
        } else if (kind == 'image') {
          onShared(SharedContent(
            kind: 'image',
            value: (m['file'] ?? '').toString(),
            name: (m['name'] ?? 'shared.png').toString(),
          ));
        }
      }
    });
  }

  static Future<SharedContent?> consumeSharedContent() async {
    try {
      final res = await _channel.invokeMethod<Map>('consumeSharedContent');
      if (res == null) return null;
      final m = Map<String, dynamic>.from(res);
      final kind = (m['kind'] ?? '').toString();
      if (kind == 'text') {
        return SharedContent(kind: 'text', value: (m['value'] ?? '').toString());
      } else if (kind == 'image') {
        return SharedContent(
          kind: 'image',
          value: (m['file'] ?? '').toString(),
          name: (m['name'] ?? 'shared.png').toString(),
        );
      }
    } catch (_) {}
    return null;
  }

  static Future<void> scheduleReminder(int taskId, String title, String body, int triggerMs) async {
    try {
      await _channel.invokeMethod('scheduleReminder', {
        'id': taskId.toString(),
        'title': title,
        'body': body,
        'triggerMs': triggerMs,
      });
    } catch (_) {}
  }

  static Future<void> cancelReminder(int taskId) async {
    try {
      await _channel.invokeMethod('cancelReminder', {'id': taskId.toString()});
    } catch (_) {}
  }

  static Future<void> updateWidget(int active, int overdue, String topTask) async {
    try {
      await _channel.invokeMethod('updateWidget', {
        'active': active,
        'overdue': overdue,
        'topTask': topTask,
      });
    } catch (_) {}
  }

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
