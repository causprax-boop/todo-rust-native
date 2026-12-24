import 'dart:convert';
import 'dart:io';
import 'model.dart';

class SyncResult {
  final List<Task> tasks;
  final List<DeletedTask> deleted;
  final List<CustomTag> tags;
  final int streakDays;
  final String? lastCompletedDate;
  final List<String> completedHistory;
  final String? newGistId;
  final String message;

  SyncResult({
    required this.tasks,
    required this.deleted,
    required this.tags,
    required this.streakDays,
    required this.lastCompletedDate,
    required this.completedHistory,
    this.newGistId,
    required this.message,
  });
}

String friendlySyncNow() {
  final n = DateTime.now();
  const months = [
    'Jan', 'Feb', 'Mar', 'Apr', 'May', 'Jun',
    'Jul', 'Aug', 'Sep', 'Oct', 'Nov', 'Dec'
  ];
  final h = n.hour.toString().padLeft(2, '0');
  final m = n.minute.toString().padLeft(2, '0');
  return '${months[n.month - 1]} ${n.day.toString().padLeft(2, '0')} · $h:$m';
}

class SyncService {
  static Future<SyncResult> syncLocalWifi({
    required SyncConfig cfg,
    required String dataDir,
    required List<Task> localTasks,
    required UiSettings settings,
  }) async {
    var host = cfg.wifiHost.trim();
    if (host.isEmpty) {
      throw Exception('Enter your PC address (e.g. 192.168.1.5:48765)');
    }
    if (!host.startsWith('http://') && !host.startsWith('https://')) {
      host = 'http://$host';
    }
    if (host.endsWith('/')) host = host.substring(0, host.length - 1);

    final pin = cfg.wifiPin.trim();
    if (pin.isEmpty) {
      throw Exception('Enter the pairing PIN from PC Settings → Sync');
    }
    final client = HttpClient()..connectionTimeout = Duration(seconds: 8);
    try {
      final syncUri = Uri.tryParse('$host/api/sync');
      if (syncUri == null ||
          (syncUri.scheme != 'http' && syncUri.scheme != 'https') ||
          syncUri.host.isEmpty) {
        throw Exception('Invalid PC address (use IP:port)');
      }
      final req = await client.postUrl(syncUri);
      req.headers.set('Content-Type', 'application/json; charset=utf-8');
      req.headers.set('X-Tasks-Pin', pin);

      final outPayload = SyncPayload(
        version: 1,
        tasks: localTasks,
        deleted: cfg.deletedTombstones,
        customTags: settings.customTags,
        streakDays: settings.streakDays,
        lastCompletedDate: settings.lastCompletedDate,
        completedHistory: settings.completedHistory,
      );
      req.add(utf8.encode(jsonEncode(outPayload.toJson())));
      final resp = await req.close();
      final body = await resp.transform(utf8.decoder).join();
      if (resp.statusCode == 401) {
        throw Exception('Wrong PIN — check PC Settings → Sync');
      }
      if (resp.statusCode < 200 || resp.statusCode >= 300) {
        throw Exception('PC returned HTTP ${resp.statusCode}: $body');
      }

      final merged = SyncPayload.parse(body);

      // Sync missing images both ways
      var syncedImgs = 0;
      if (dataDir.isNotEmpty) {
        final attDir = Directory('$dataDir/attachments');
        if (!await attDir.exists()) await attDir.create(recursive: true);

        for (final t in merged.tasks) {
          for (final img in t.images) {
            if (!isAllowedImageFilename(img.file)) continue;
            final localFile = File('${attDir.path}/${img.file}');
            final imgUri = Uri.parse('$host/api/attachments/${img.file}');
            if (await localFile.exists()) {
              try {
                final uReq = await client.putUrl(imgUri);
                uReq.headers.set('X-Tasks-Pin', pin);
                final bytes = await localFile.readAsBytes();
                if (bytes.length > 20 * 1024 * 1024) continue;
                uReq.add(bytes);
                final uResp = await uReq.close();
                await uResp.drain();
              } catch (_) {}
            } else {
              try {
                final dReq = await client.getUrl(imgUri);
                dReq.headers.set('X-Tasks-Pin', pin);
                final dResp = await dReq.close();
                if (dResp.statusCode == 200) {
                  final builder = BytesBuilder(copy: false);
                  var total = 0;
                  var tooLarge = false;
                  await for (final chunk in dResp) {
                    total += chunk.length;
                    if (total > 20 * 1024 * 1024) {
                      tooLarge = true;
                      break;
                    }
                    builder.add(chunk);
                  }
                  if (!tooLarge) {
                    await localFile.writeAsBytes(builder.takeBytes());
                    syncedImgs++;
                  }
                } else {
                  await dResp.drain();
                }
              } catch (_) {}
            }
          }
        }
      }

      final meta = mergeSyncMetadata(
        settings.customTags,
        merged.customTags,
        settings.streakDays,
        merged.streakDays,
        settings.lastCompletedDate,
        merged.lastCompletedDate,
        settings.completedHistory,
        merged.completedHistory,
      );

      final imgNote = syncedImgs > 0
          ? ' · $syncedImgs image${syncedImgs == 1 ? '' : 's'}'
          : '';
      return SyncResult(
        tasks: merged.tasks,
        deleted: merged.deleted,
        tags: meta.tags,
        streakDays: meta.streakDays,
        lastCompletedDate: meta.lastCompletedDate,
        completedHistory: meta.completedHistory,
        message: 'Synced with PC (${merged.tasks.length} tasks$imgNote)',
      );
    } finally {
      client.close(force: true);
    }
  }

  static Future<SyncResult> syncGithubGist({
    required SyncConfig cfg,
    required List<Task> localTasks,
    required UiSettings settings,
  }) async {
    final token = cfg.githubToken.trim();
    if (token.isEmpty) {
      throw Exception('Paste a GitHub Personal Access Token (gist scope)');
    }
    if (token.contains(RegExp(r'[\s\x00-\x1f\x7f]'))) {
      throw Exception('Invalid characters in GitHub token');
    }
    final gistId = cfg.githubGistId.trim();
    if (gistId.isNotEmpty && !isValidGistId(gistId)) {
      throw Exception('Invalid Gist ID (must be hexadecimal)');
    }
    final client = HttpClient()..connectionTimeout = Duration(seconds: 12);

    try {
      SyncPayload remote = SyncPayload();
      if (gistId.isNotEmpty) {
        final req = await client.getUrl(Uri.parse('https://api.github.com/gists/$gistId'));
        req.headers.set('Accept', 'application/vnd.github+json');
        req.headers.set('User-Agent', 'Tasks-Mobile-App');
        req.headers.set('Authorization', 'Bearer $token');
        final resp = await req.close();
        final body = await resp.transform(utf8.decoder).join();
        if (resp.statusCode < 200 || resp.statusCode >= 300) {
          throw Exception('GitHub API HTTP ${resp.statusCode}');
        }
        final decoded = jsonDecode(body) as Map;
        final files = decoded['files'];
        if (files is Map && files['tasks-sync.json'] is Map) {
          final content = files['tasks-sync.json']['content'];
          if (content is String) remote = SyncPayload.parse(content);
        }
      }

      final merged = mergeSyncPayloads(
        localTasks,
        cfg.deletedTombstones,
        remote.tasks,
        remote.deleted,
        nowEpochMs(),
      );
      final meta = mergeSyncMetadata(
        settings.customTags,
        remote.customTags,
        settings.streakDays,
        remote.streakDays,
        settings.lastCompletedDate,
        remote.lastCompletedDate,
        settings.completedHistory,
        remote.completedHistory,
      );
      final outStr = JsonEncoder.withIndent('  ').convert(
        SyncPayload(
          version: 1,
          tasks: merged.tasks,
          deleted: merged.deleted,
          customTags: meta.tags,
          streakDays: meta.streakDays,
          lastCompletedDate: meta.lastCompletedDate,
          completedHistory: meta.completedHistory,
        ).toJson(),
      );

      final isCreate = gistId.isEmpty;
      final reqBody = isCreate
          ? {
              'description': 'Tasks app sync data (private)',
              'public': false,
              'files': {
                'tasks-sync.json': {'content': outStr}
              }
            }
          : {
              'files': {
                'tasks-sync.json': {'content': outStr}
              }
            };

      final uri = Uri.parse(
        isCreate ? 'https://api.github.com/gists' : 'https://api.github.com/gists/$gistId',
      );
      final req = await (isCreate ? client.postUrl(uri) : client.patchUrl(uri));
      req.headers.set('Accept', 'application/vnd.github+json');
      req.headers.set('Content-Type', 'application/json');
      req.headers.set('User-Agent', 'Tasks-Mobile-App');
      req.headers.set('Authorization', 'Bearer $token');
      req.add(utf8.encode(jsonEncode(reqBody)));
      final resp = await req.close();
      final body = await resp.transform(utf8.decoder).join();
      if (resp.statusCode < 200 || resp.statusCode >= 300) {
        throw Exception('GitHub API HTTP ${resp.statusCode}');
      }
      final decoded = jsonDecode(body) as Map;
      final createdId = isCreate ? decoded['id']?.toString() : null;

      return SyncResult(
        tasks: merged.tasks,
        deleted: merged.deleted,
        tags: meta.tags,
        streakDays: meta.streakDays,
        lastCompletedDate: meta.lastCompletedDate,
        completedHistory: meta.completedHistory,
        newGistId: createdId,
        message: createdId != null
            ? 'Created private Gist & synced'
            : 'Synced with GitHub Gist (${merged.tasks.length} tasks)',
      );
    } finally {
      client.close(force: true);
    }
  }
}
