import 'dart:convert';
import 'dart:io';

enum Priority { low, medium, high }

extension PriorityX on Priority {
  String get jsonValue {
    switch (this) {
      case Priority.low:
        return 'Low';
      case Priority.medium:
        return 'Medium';
      case Priority.high:
        return 'High';
    }
  }

  String get label {
    switch (this) {
      case Priority.low:
        return 'Low';
      case Priority.medium:
        return 'Med';
      case Priority.high:
        return 'High';
    }
  }

  static Priority fromJson(dynamic raw) {
    final s = (raw ?? 'Medium').toString().toLowerCase();
    if (s == 'low') return Priority.low;
    if (s == 'high') return Priority.high;
    return Priority.medium;
  }
}

enum Recurrence { none, daily, weekdays, weekly }

extension RecurrenceX on Recurrence {
  String get jsonValue {
    switch (this) {
      case Recurrence.none:
        return 'None';
      case Recurrence.daily:
        return 'Daily';
      case Recurrence.weekdays:
        return 'Weekdays';
      case Recurrence.weekly:
        return 'Weekly';
    }
  }

  String get label {
    switch (this) {
      case Recurrence.none:
        return 'No repeat';
      case Recurrence.daily:
        return 'Daily';
      case Recurrence.weekdays:
        return 'Weekdays';
      case Recurrence.weekly:
        return 'Weekly';
    }
  }

  String get shortLabel {
    switch (this) {
      case Recurrence.none:
        return '';
      case Recurrence.daily:
        return 'Daily';
      case Recurrence.weekdays:
        return 'Weekdays';
      case Recurrence.weekly:
        return 'Weekly';
    }
  }

  String? nextDue(String? current) {
    if (this == Recurrence.none) return null;
    final now = DateTime.now();
    var base = parseDueDate(current) ?? now;

    DateTime step(DateTime dt) {
      switch (this) {
        case Recurrence.none:
          return dt;
        case Recurrence.daily:
          return dt.add(Duration(days: 1));
        case Recurrence.weekdays:
          var d = dt.add(Duration(days: 1));
          while (d.weekday == DateTime.saturday || d.weekday == DateTime.sunday) {
            d = d.add(Duration(days: 1));
          }
          return d;
        case Recurrence.weekly:
          return dt.add(Duration(days: 7));
      }
    }

    var next = step(base);
    while (!next.isAfter(now)) {
      next = step(next);
    }
    return formatDueDate(next);
  }

  static Recurrence fromJson(dynamic raw) {
    final s = (raw ?? 'None').toString().toLowerCase();
    if (s == 'daily') return Recurrence.daily;
    if (s == 'weekdays') return Recurrence.weekdays;
    if (s == 'weekly') return Recurrence.weekly;
    return Recurrence.none;
  }
}

enum AccentColor { blue, violet, teal, green, amber }

extension AccentColorX on AccentColor {
  String get jsonValue {
    switch (this) {
      case AccentColor.blue:
        return 'Blue';
      case AccentColor.violet:
        return 'Violet';
      case AccentColor.teal:
        return 'Teal';
      case AccentColor.green:
        return 'Green';
      case AccentColor.amber:
        return 'Amber';
    }
  }

  String get label => jsonValue;

  static AccentColor fromJson(dynamic raw) {
    final s = (raw ?? 'Blue').toString().toLowerCase();
    switch (s) {
      case 'violet':
        return AccentColor.violet;
      case 'teal':
        return AccentColor.teal;
      case 'green':
        return AccentColor.green;
      case 'amber':
        return AccentColor.amber;
      default:
        return AccentColor.blue;
    }
  }
}

enum TaskFilter { all, active, completed }

enum SortOrder { manual, dueSoon, priorityHigh, newest }

extension SortOrderX on SortOrder {
  String get label {
    switch (this) {
      case SortOrder.manual:
        return 'Manual';
      case SortOrder.dueSoon:
        return 'Due soon';
      case SortOrder.priorityHigh:
        return 'Priority';
      case SortOrder.newest:
        return 'Newest';
    }
  }
}

class CustomTag {
  String name;
  int colorIndex;

  CustomTag({required this.name, required this.colorIndex});

  Map<String, dynamic> toJson() => {
        'name': name,
        'color_index': colorIndex,
      };

  factory CustomTag.fromJson(Map<String, dynamic> j) => CustomTag(
        name: (j['name'] ?? '').toString(),
        colorIndex: (j['color_index'] is int) ? j['color_index'] as int : 0,
      );

  static List<CustomTag> defaults() => [
        CustomTag(name: 'Work', colorIndex: 0),
        CustomTag(name: 'Personal', colorIndex: 1),
        CustomTag(name: 'Study', colorIndex: 2),
        CustomTag(name: 'Errands', colorIndex: 3),
      ];
}

class Subtask {
  int id;
  String text;
  bool completed;

  Subtask({required this.id, required this.text, required this.completed});

  Map<String, dynamic> toJson() => {
        'id': id,
        'text': text,
        'completed': completed,
      };

  factory Subtask.fromJson(Map<String, dynamic> j) => Subtask(
        id: _parseId(j['id']),
        text: (j['text'] ?? '').toString(),
        completed: j['completed'] == true,
      );
}

class TaskImage {
  int id;
  String name;
  String file;

  TaskImage({required this.id, required this.name, required this.file});

  Map<String, dynamic> toJson() => {
        'id': id,
        'name': name,
        'file': file,
      };

  factory TaskImage.fromJson(Map<String, dynamic> j) => TaskImage(
        id: _parseId(j['id']),
        name: (j['name'] ?? 'image').toString(),
        file: (j['file'] ?? '').toString(),
      );
}

class TaskLink {
  int id;
  String url;
  String title;

  TaskLink({required this.id, required this.url, this.title = ''});

  Map<String, dynamic> toJson() => {
        'id': id,
        'url': url,
        'title': title,
      };

  factory TaskLink.fromJson(Map<String, dynamic> j) => TaskLink(
        id: _parseId(j['id']),
        url: (j['url'] ?? '').toString(),
        title: (j['title'] ?? '').toString(),
      );
}

class Task {
  int id;
  String text;
  bool completed;
  String? dueAt;
  bool notified;
  Priority priority;
  String category;
  Recurrence recurrence;
  String notes;
  List<Subtask> subtasks;
  List<TaskImage> images;
  List<TaskLink> links;
  int updatedAt;

  Task({
    required this.id,
    required this.text,
    this.completed = false,
    this.dueAt,
    this.notified = false,
    this.priority = Priority.medium,
    this.category = '',
    this.recurrence = Recurrence.none,
    this.notes = '',
    List<Subtask>? subtasks,
    List<TaskImage>? images,
    List<TaskLink>? links,
    this.updatedAt = 0,
  })  : subtasks = subtasks ?? [],
        images = images ?? [],
        links = links ?? [];

  bool get hasTag {
    final t = category.trim();
    return t.isNotEmpty && t.toLowerCase() != 'none';
  }

  int get subtasksDone => subtasks.where((s) => s.completed).length;

  bool isOverdue(DateTime now) {
    if (completed || dueAt == null || dueAt!.isEmpty) return false;
    final dt = parseDueDate(dueAt);
    if (dt == null) return false;
    return !now.isBefore(dt);
  }

  Map<String, dynamic> toJson() => {
        'id': id,
        'text': text,
        'completed': completed,
        'due_at': dueAt,
        'notified': notified,
        'priority': priority.jsonValue,
        'category': category,
        'recurrence': recurrence.jsonValue,
        'notes': notes,
        'subtasks': subtasks.map((s) => s.toJson()).toList(),
        'images': images.map((i) => i.toJson()).toList(),
        'links': links.map((l) => l.toJson()).toList(),
        'updated_at': updatedAt,
      };

  factory Task.fromJson(Map<String, dynamic> j) => Task(
        id: _parseId(j['id']),
        text: (j['text'] ?? '').toString(),
        completed: j['completed'] == true,
        dueAt: j['due_at']?.toString(),
        notified: j['notified'] == true,
        priority: PriorityX.fromJson(j['priority']),
        category: (j['category'] ?? '').toString(),
        recurrence: RecurrenceX.fromJson(j['recurrence']),
        notes: (j['notes'] ?? '').toString(),
        subtasks: (j['subtasks'] is List)
            ? (j['subtasks'] as List)
                .whereType<Map>()
                .map((e) => Subtask.fromJson(Map<String, dynamic>.from(e)))
                .toList()
            : [],
        images: (j['images'] is List)
            ? (j['images'] as List)
                .whereType<Map>()
                .map((e) => TaskImage.fromJson(Map<String, dynamic>.from(e)))
                .toList()
            : [],
        links: (j['links'] is List)
            ? (j['links'] as List)
                .whereType<Map>()
                .map((e) => TaskLink.fromJson(Map<String, dynamic>.from(e)))
                .toList()
            : [],
        updatedAt: (j['updated_at'] is int)
            ? j['updated_at'] as int
            : ((j['updated_at'] is num) ? (j['updated_at'] as num).toInt() : 0),
      );
}

enum SyncMethod { none, localWifi, sharedFolder, githubGist }

extension SyncMethodX on SyncMethod {
  String get jsonValue {
    switch (this) {
      case SyncMethod.none:
        return 'None';
      case SyncMethod.localWifi:
        return 'LocalWifi';
      case SyncMethod.sharedFolder:
        return 'SharedFolder';
      case SyncMethod.githubGist:
        return 'GitHubGist';
    }
  }

  String get label {
    switch (this) {
      case SyncMethod.none:
        return 'Off';
      case SyncMethod.localWifi:
        return 'Wi-Fi';
      case SyncMethod.sharedFolder:
        return 'Folder';
      case SyncMethod.githubGist:
        return 'GitHub';
    }
  }

  static SyncMethod fromJson(dynamic raw) {
    final s = (raw ?? 'None').toString().toLowerCase();
    if (s == 'localwifi') return SyncMethod.localWifi;
    if (s == 'sharedfolder') return SyncMethod.sharedFolder;
    if (s == 'githubgist') return SyncMethod.githubGist;
    return SyncMethod.none;
  }
}

class DeletedTask {
  int id;
  int deletedAt;

  DeletedTask({required this.id, required this.deletedAt});

  Map<String, dynamic> toJson() => {'id': id, 'deleted_at': deletedAt};

  factory DeletedTask.fromJson(Map<String, dynamic> j) => DeletedTask(
        id: _parseId(j['id']),
        deletedAt: j['deleted_at'] is int
            ? j['deleted_at'] as int
            : ((j['deleted_at'] is num) ? (j['deleted_at'] as num).toInt() : 0),
      );
}

const int tombstoneTtlMs = 30 * 24 * 60 * 60 * 1000;

int nowEpochMs() => DateTime.now().millisecondsSinceEpoch;

class SyncConfig {
  SyncMethod method;
  bool autoSync;
  String wifiHost;
  String wifiPin;
  String githubToken;
  String githubGistId;
  List<DeletedTask> deletedTombstones;
  String? lastSyncAt;

  SyncConfig({
    this.method = SyncMethod.none,
    this.autoSync = false,
    this.wifiHost = '',
    this.wifiPin = '',
    this.githubToken = '',
    this.githubGistId = '',
    List<DeletedTask>? deletedTombstones,
    this.lastSyncAt,
  }) : deletedTombstones = deletedTombstones ?? [];

  void recordDeletion(int id, int deletedAt) {
    final idx = deletedTombstones.indexWhere((d) => d.id == id);
    if (idx >= 0) {
      if (deletedAt > deletedTombstones[idx].deletedAt) {
        deletedTombstones[idx].deletedAt = deletedAt;
      }
    } else {
      deletedTombstones.add(DeletedTask(id: id, deletedAt: deletedAt));
    }
    deletedTombstones.removeWhere((d) => deletedAt - d.deletedAt > tombstoneTtlMs);
  }

  void clearDeletion(int id) {
    deletedTombstones.removeWhere((d) => d.id == id);
  }

  Map<String, dynamic> toJson() => {
        'method': method.jsonValue,
        'auto_sync': autoSync,
        'wifi_host': wifiHost,
        'wifi_pin': wifiPin,
        'github_token': githubToken,
        'github_gist_id': githubGistId,
        'deleted_tombstones': deletedTombstones.map((d) => d.toJson()).toList(),
        'last_sync_at': lastSyncAt,
      };

  factory SyncConfig.fromJson(Map<String, dynamic> j) => SyncConfig(
        method: SyncMethodX.fromJson(j['method']),
        autoSync: j['auto_sync'] == true,
        wifiHost: (j['wifi_host'] ?? '').toString(),
        wifiPin: (j['wifi_pin'] ?? '').toString(),
        githubToken: (j['github_token'] ?? '').toString(),
        githubGistId: (j['github_gist_id'] ?? '').toString(),
        deletedTombstones: (j['deleted_tombstones'] is List)
            ? (j['deleted_tombstones'] as List)
                .whereType<Map>()
                .map((e) => DeletedTask.fromJson(Map<String, dynamic>.from(e)))
                .toList()
            : [],
        lastSyncAt: j['last_sync_at']?.toString(),
      );
}

class SyncPayload {
  int version;
  List<Task> tasks;
  List<DeletedTask> deleted;
  List<CustomTag> customTags;
  int streakDays;
  String? lastCompletedDate;
  List<String> completedHistory;

  SyncPayload({
    this.version = 1,
    List<Task>? tasks,
    List<DeletedTask>? deleted,
    List<CustomTag>? customTags,
    this.streakDays = 0,
    this.lastCompletedDate,
    List<String>? completedHistory,
  })  : tasks = tasks ?? [],
        deleted = deleted ?? [],
        customTags = customTags ?? [],
        completedHistory = completedHistory ?? [];

  Map<String, dynamic> toJson() => {
        'version': version,
        'tasks': tasks.map((t) => t.toJson()).toList(),
        'deleted': deleted.map((d) => d.toJson()).toList(),
        'custom_tags': customTags.map((t) => t.toJson()).toList(),
        'streak_days': streakDays,
        'last_completed_date': lastCompletedDate,
        'completed_history': completedHistory,
      };

  static SyncPayload parse(String raw) {
    final trimmed = raw.replaceFirst('\uFEFF', '').trim();
    if (trimmed.isEmpty) return SyncPayload();
    final decoded = jsonDecode(trimmed);
    if (decoded is List) {
      return SyncPayload(
        tasks: decoded
            .whereType<Map>()
            .map((e) => Task.fromJson(Map<String, dynamic>.from(e)))
            .toList(),
      );
    }
    if (decoded is Map) {
      final m = Map<String, dynamic>.from(decoded);
      final tasks = (m['tasks'] is List)
          ? (m['tasks'] as List)
              .whereType<Map>()
              .map((e) => Task.fromJson(Map<String, dynamic>.from(e)))
              .toList()
          : <Task>[];
      final del = (m['deleted'] is List)
          ? (m['deleted'] as List)
              .whereType<Map>()
              .map((e) => DeletedTask.fromJson(Map<String, dynamic>.from(e)))
              .toList()
          : <DeletedTask>[];
      final tags = (m['custom_tags'] is List)
          ? (m['custom_tags'] as List)
              .whereType<Map>()
              .map((e) => CustomTag.fromJson(Map<String, dynamic>.from(e)))
              .toList()
          : <CustomTag>[];
      final history = (m['completed_history'] is List)
          ? (m['completed_history'] as List).map((e) => e.toString()).toList()
          : <String>[];
      return SyncPayload(
        tasks: tasks,
        deleted: del,
        customTags: tags,
        streakDays: m['streak_days'] is int ? m['streak_days'] as int : 0,
        lastCompletedDate: m['last_completed_date']?.toString(),
        completedHistory: history,
      );
    }
    throw FormatException('Invalid sync payload');
  }
}

class PairingInfo {
  final String host;
  final String pin;
  PairingInfo(this.host, this.pin);
}

PairingInfo? parsePairingCode(String raw) {
  final t = raw.trim();
  if (!t.startsWith('tasks-sync://')) return null;
  final uri = Uri.tryParse(t);
  if (uri == null || uri.host.isEmpty) return null;
  final port = uri.hasPort ? uri.port : 48765;
  final pin = uri.queryParameters['pin'] ?? '';
  return PairingInfo('${uri.host}:$port', pin);
}

class MergedMeta {
  final List<CustomTag> tags;
  final int streakDays;
  final String? lastCompletedDate;
  final List<String> completedHistory;
  MergedMeta(this.tags, this.streakDays, this.lastCompletedDate, this.completedHistory);
}

MergedMeta mergeSyncMetadata(
  List<CustomTag> localTags,
  List<CustomTag> remoteTags,
  int localStreak,
  int remoteStreak,
  String? localLastDate,
  String? remoteLastDate,
  List<String> localHistory,
  List<String> remoteHistory,
) {
  final tags = List<CustomTag>.from(localTags);
  for (final rt in remoteTags) {
    if (rt.name.trim().isNotEmpty &&
        !tags.any((t) => t.name.toLowerCase() == rt.name.toLowerCase())) {
      tags.add(rt);
    }
  }
  var streak = localStreak > remoteStreak ? localStreak : remoteStreak;
  String? lastDate = localLastDate;
  if (localLastDate == null && remoteLastDate != null) {
    lastDate = remoteLastDate;
  } else if (localLastDate != null &&
      remoteLastDate != null &&
      remoteLastDate.compareTo(localLastDate) > 0) {
    lastDate = remoteLastDate;
  }
  final lc = <String, int>{};
  for (final d in localHistory) lc[d] = (lc[d] ?? 0) + 1;
  final rc = <String, int>{};
  for (final d in remoteHistory) rc[d] = (rc[d] ?? 0) + 1;
  final days = {...lc.keys, ...rc.keys}.toList()..sort();
  final history = <String>[];
  for (final day in days) {
    final c = (lc[day] ?? 0) > (rc[day] ?? 0) ? (lc[day] ?? 0) : (rc[day] ?? 0);
    for (var i = 0; i < c; i++) history.add(day);
  }
  if (history.length > 400) history.removeRange(0, history.length - 400);
  return MergedMeta(tags, streak, lastDate, history);
}

class MergeResult {
  final List<Task> tasks;
  final List<DeletedTask> deleted;
  MergeResult(this.tasks, this.deleted);
}

MergeResult mergeSyncPayloads(
  List<Task> localTasks,
  List<DeletedTask> localDeleted,
  List<Task> remoteTasks,
  List<DeletedTask> remoteDeleted,
  int nowMs,
) {
  final delMap = <int, int>{};
  for (final d in [...localDeleted, ...remoteDeleted]) {
    final prev = delMap[d.id];
    if (prev == null || d.deletedAt > prev) {
      delMap[d.id] = d.deletedAt;
    }
  }
  delMap.removeWhere((_, ts) => nowMs - ts > tombstoneTtlMs);

  final localMap = {for (final t in localTasks) t.id: t};
  final remoteMap = {for (final t in remoteTasks) t.id: t};
  final merged = <Task>[];
  final seen = <int>{};

  for (final rt in remoteTasks) {
    if (!localMap.containsKey(rt.id) && seen.add(rt.id)) {
      final delTs = delMap[rt.id] ?? -1;
      if (delTs <= rt.updatedAt) merged.add(rt);
    }
  }
  for (final lt in localTasks) {
    if (!seen.add(lt.id)) continue;
    final rt = remoteMap[lt.id];
    final chosen = (rt != null && rt.updatedAt > lt.updatedAt) ? rt : lt;
    final delTs = delMap[chosen.id] ?? -1;
    if (delTs <= chosen.updatedAt) merged.add(chosen);
  }

  final mergedDel = delMap.entries
      .map((e) => DeletedTask(id: e.key, deletedAt: e.value))
      .toList()
    ..sort((a, b) => a.id.compareTo(b.id));

  return MergeResult(merged, mergedDel);
}

bool isSafeAttachmentName(String name) =>
    name.isNotEmpty &&
    !name.contains('/') &&
    !name.contains('\\') &&
    !name.contains('..') &&
    name.length <= 180 &&
    RegExp(r'^[A-Za-z0-9\-_.]+$').hasMatch(name);

bool isAllowedImageFilename(String name) {
  if (!isSafeAttachmentName(name)) return false;
  final dot = name.lastIndexOf('.');
  if (dot < 0 || dot == name.length - 1) return false;
  final ext = name.substring(dot + 1).toLowerCase();
  return const ['png', 'jpg', 'jpeg', 'webp', 'gif', 'bmp'].contains(ext);
}

bool isValidGistId(String id) =>
    id.isNotEmpty && id.length <= 64 && RegExp(r'^[0-9a-fA-F]+$').hasMatch(id);

bool isSafeWebUrl(String url) {
  final t = url.trim();
  if (t.isEmpty || t.contains(RegExp(r'[\s\x00-\x1f\x7f]'))) return false;
  if (!t.startsWith('https://') && !t.startsWith('http://')) return false;
  final rest = t.replaceFirst(RegExp(r'^https?://'), '');
  final host = rest.split(RegExp(r'[/?#]')).first;
  return host.isNotEmpty && host.contains('.') && !host.contains('@');
}

/// Removes unreferenced files in `attachments/` older than 10 seconds.
Future<int> cleanupOrphanedAttachments(String dataDir, List<Task> tasks) async {
  if (dataDir.isEmpty) return 0;
  final dir = Directory('$dataDir/attachments');
  if (!await dir.exists()) return 0;
  final referenced = <String>{};
  for (final t in tasks) {
    for (final img in t.images) {
      referenced.add(img.file);
    }
  }
  final now = DateTime.now();
  var removed = 0;
  try {
    await for (final entity in dir.list()) {
      if (entity is! File) continue;
      final name = entity.path.split(RegExp(r'[\\/]')).last;
      if (!isSafeAttachmentName(name) || referenced.contains(name)) continue;
      final stat = await entity.stat();
      if (now.difference(stat.modified).inSeconds >= 10) {
        await entity.delete();
        removed++;
      }
    }
  } catch (_) {}
  return removed;
}

class UiSettings {
  bool darkMode;
  AccentColor accent;
  double fontScale;
  bool compactMode;
  List<CustomTag> customTags;
  int streakDays;
  String? lastCompletedDate;
  List<String> completedHistory;
  SyncConfig sync;

  UiSettings({
    this.darkMode = true,
    this.accent = AccentColor.blue,
    this.fontScale = 1.0,
    this.compactMode = false,
    List<CustomTag>? customTags,
    this.streakDays = 0,
    this.lastCompletedDate,
    List<String>? completedHistory,
    SyncConfig? sync,
  })  : customTags = customTags ?? CustomTag.defaults(),
        completedHistory = completedHistory ?? [],
        sync = sync ?? SyncConfig();

  void recordCompletion(DateTime today) {
    final todayStr = formatDateOnly(today);
    completedHistory.add(todayStr);
    if (completedHistory.length > 400) {
      completedHistory.removeRange(0, completedHistory.length - 400);
    }
    if (lastCompletedDate == todayStr) return;
    final yesterdayStr = formatDateOnly(today.subtract(Duration(days: 1)));
    if (lastCompletedDate == yesterdayStr) {
      streakDays += 1;
    } else {
      streakDays = 1;
    }
    lastCompletedDate = todayStr;
  }

  int completedThisWeek(DateTime today) {
    final cutoff = DateTime(today.year, today.month, today.day).subtract(Duration(days: 6));
    final todayOnly = DateTime(today.year, today.month, today.day);
    var count = 0;
    for (final s in completedHistory) {
      final d = parseDateOnly(s);
      if (d != null && !d.isBefore(cutoff) && !d.isAfter(todayOnly)) {
        count++;
      }
    }
    return count;
  }

  Map<String, dynamic> toJson() => {
        'dark_mode': darkMode,
        'accent': accent.jsonValue,
        'font_scale': fontScale,
        'compact_mode': compactMode,
        'custom_tags': customTags.map((t) => t.toJson()).toList(),
        'streak_days': streakDays,
        'last_completed_date': lastCompletedDate,
        'completed_history': completedHistory,
        'sync': sync.toJson(),
      };

  factory UiSettings.fromJson(Map<String, dynamic> j) => UiSettings(
        darkMode: j['dark_mode'] is bool ? j['dark_mode'] as bool : true,
        accent: AccentColorX.fromJson(j['accent']),
        fontScale: (j['font_scale'] is num)
            ? (j['font_scale'] as num).toDouble().clamp(0.85, 1.25)
            : 1.0,
        compactMode: j['compact_mode'] == true,
        customTags: (j['custom_tags'] is List)
            ? (j['custom_tags'] as List)
                .whereType<Map>()
                .map((e) => CustomTag.fromJson(Map<String, dynamic>.from(e)))
                .toList()
            : CustomTag.defaults(),
        streakDays: j['streak_days'] is int ? j['streak_days'] as int : 0,
        lastCompletedDate: j['last_completed_date']?.toString(),
        completedHistory: (j['completed_history'] is List)
            ? (j['completed_history'] as List).map((e) => e.toString()).toList()
            : [],
        sync: (j['sync'] is Map)
            ? SyncConfig.fromJson(Map<String, dynamic>.from(j['sync'] as Map))
            : SyncConfig(),
      );
}

int _seq = 0;
int nextId() {
  _seq++;
  return DateTime.now().microsecondsSinceEpoch * 100 + (_seq % 100);
}

int _parseId(dynamic raw) {
  if (raw is int) return raw;
  if (raw is String) {
    final parsed = int.tryParse(raw);
    if (parsed != null) return parsed;
    // Handle u128 IDs exported from Rust desktop app safely
    if (raw.length > 15) {
      return int.tryParse(raw.substring(raw.length - 15)) ?? nextId();
    }
  }
  if (raw is num) return raw.toInt();
  return nextId();
}

String _two(int n) => n.toString().padLeft(2, '0');

String formatDueDate(DateTime dt) =>
    '${dt.year}-${_two(dt.month)}-${_two(dt.day)} ${_two(dt.hour)}:${_two(dt.minute)}';

String formatDateOnly(DateTime dt) =>
    '${dt.year}-${_two(dt.month)}-${_two(dt.day)}';

DateTime? parseDueDate(String? raw) {
  if (raw == null) return null;
  final s = raw.trim();
  if (s.isEmpty) return null;
  final re = RegExp(r'^(\d{4})-(\d{2})-(\d{2}) (\d{2}):(\d{2})$');
  final m = re.firstMatch(s);
  if (m == null) return null;
  final y = int.parse(m.group(1)!);
  final mo = int.parse(m.group(2)!);
  final d = int.parse(m.group(3)!);
  final h = int.parse(m.group(4)!);
  final mi = int.parse(m.group(5)!);
  if (mo < 1 || mo > 12 || d < 1 || d > 31 || h > 23 || mi > 59) return null;
  final dt = DateTime(y, mo, d, h, mi);
  if (dt.year != y || dt.month != mo || dt.day != d) return null;
  return dt;
}

DateTime? parseDateOnly(String? raw) {
  if (raw == null) return null;
  final re = RegExp(r'^(\d{4})-(\d{2})-(\d{2})$');
  final m = re.firstMatch(raw.trim());
  if (m == null) return null;
  return DateTime(
    int.parse(m.group(1)!),
    int.parse(m.group(2)!),
    int.parse(m.group(3)!),
  );
}

String formatFriendlyDue(String dueStr, DateTime now) {
  final dt = parseDueDate(dueStr);
  if (dt == null) return dueStr;
  final timePart = '${_two(dt.hour)}:${_two(dt.minute)}';
  final today = DateTime(now.year, now.month, now.day);
  final dueDay = DateTime(dt.year, dt.month, dt.day);
  final diff = dueDay.difference(today).inDays;
  if (diff == 0) return 'Today $timePart';
  if (diff == 1) return 'Tomorrow $timePart';
  if (diff == -1) return 'Yesterday $timePart';
  const months = [
    'Jan', 'Feb', 'Mar', 'Apr', 'May', 'Jun',
    'Jul', 'Aug', 'Sep', 'Oct', 'Nov', 'Dec'
  ];
  return '${months[dt.month - 1]} ${_two(dt.day)} · $timePart';
}

String? normalizeUrl(String raw) {
  final t = raw.trim();
  if (t.isEmpty || t.contains(RegExp(r'[\s\x00-\x1f\x7f]'))) return null;
  final candidate = (t.startsWith('https://') || t.startsWith('http://'))
      ? t
      : (t.contains('.') && !t.contains(':') ? 'https://$t' : '');
  if (candidate.isEmpty) return null;
  return isSafeWebUrl(candidate) ? candidate : null;
}

String urlDomain(String url) {
  final rest = url.replaceFirst(RegExp(r'^https?://'), '');
  final host = rest.split(RegExp(r'[/?#]')).first.toLowerCase();
  if (host.startsWith('www.')) return host.substring(4);
  if (host.startsWith('m.')) return host.substring(2);
  return host;
}

bool _isValidYtId(String s) =>
    s.length == 11 && RegExp(r'^[A-Za-z0-9_-]{11}$').hasMatch(s);

String? extractYoutubeId(String url) {
  final rest = url.replaceFirst(RegExp(r'^https?://'), '');
  final slash = rest.indexOf('/');
  if (slash < 0) return null;
  final host = rest.substring(0, slash).toLowerCase();
  final pathAndQuery = rest.substring(slash + 1);

  if (host == 'youtu.be' || host == 'www.youtu.be') {
    final id = pathAndQuery.split(RegExp(r'[?#/]')).first;
    return _isValidYtId(id) ? id : null;
  }

  if (host == 'youtube.com' ||
      host == 'www.youtube.com' ||
      host == 'm.youtube.com' ||
      host == 'music.youtube.com' ||
      host == 'youtube-nocookie.com' ||
      host == 'www.youtube-nocookie.com') {
    for (final prefix in ['shorts/', 'embed/', 'live/', 'v/']) {
      if (pathAndQuery.startsWith(prefix)) {
        final after = pathAndQuery.substring(prefix.length);
        final id = after.split(RegExp(r'[?#&/]')).first;
        if (_isValidYtId(id)) return id;
      }
    }
    final qIdx = pathAndQuery.indexOf('?');
    if (qIdx >= 0) {
      final query = pathAndQuery.substring(qIdx + 1).split('#').first;
      for (final pair in query.split('&')) {
        if (pair.startsWith('v=')) {
          final v = pair.substring(2);
          final id = v.length > 11 ? v.substring(0, 11) : v;
          if (_isValidYtId(id)) return id;
        }
      }
    }
  }
  return null;
}

List<String> extractUrlsFromText(String text) {
  final out = <String>[];
  final seen = <String>{};
  for (final raw in text.split(RegExp(r'\s+'))) {
    var trimmed = raw.replaceAll(RegExp(r'^[(\[{<"\x27]+'), '');
    trimmed = trimmed.replaceAll(RegExp(r'[.,;:!?)\]}>"\x27]+$'), '');
    if ((trimmed.startsWith('https://') || trimmed.startsWith('http://')) &&
        normalizeUrl(trimmed) != null) {
      final lower = trimmed.toLowerCase();
      if (seen.add(lower)) out.add(trimmed);
    }
  }
  return out;
}

Future<List<Task>> loadTasksFile(String dataDir) async {
  try {
    final f = File('$dataDir/tasks.json');
    if (!await f.exists()) return [];
    final raw = (await f.readAsString()).replaceFirst('\uFEFF', '');
    final decoded = jsonDecode(raw);
    if (decoded is List) {
      return decoded
          .whereType<Map>()
          .map((e) => Task.fromJson(Map<String, dynamic>.from(e)))
          .toList();
    }
  } catch (_) {}
  return [];
}

Future<void> saveTasksFile(String dataDir, List<Task> tasks) async {
  final f = File('$dataDir/tasks.json');
  final tmp = File('$dataDir/tasks.json.tmp');
  await tmp.writeAsString(jsonEncode(tasks.map((t) => t.toJson()).toList()));
  if (await f.exists()) await f.delete();
  await tmp.rename(f.path);
}

Future<UiSettings> loadSettingsFile(String dataDir) async {
  try {
    final f = File('$dataDir/settings.json');
    if (!await f.exists()) return UiSettings();
    final raw = (await f.readAsString()).replaceFirst('\uFEFF', '');
    final decoded = jsonDecode(raw);
    if (decoded is Map) {
      return UiSettings.fromJson(Map<String, dynamic>.from(decoded));
    }
  } catch (_) {}
  return UiSettings();
}

Future<void> saveSettingsFile(String dataDir, UiSettings settings) async {
  final f = File('$dataDir/settings.json');
  final tmp = File('$dataDir/settings.json.tmp');
  await tmp.writeAsString(jsonEncode(settings.toJson()));
  if (await f.exists()) await f.delete();
  await tmp.rename(f.path);
}

List<Task> decodeBackupJson(String raw) {
  final trimmed = raw.replaceFirst('\uFEFF', '');
  final decoded = jsonDecode(trimmed);
  if (decoded is! List) {
    throw FormatException('Backup JSON must be a list of tasks');
  }
  return decoded
      .whereType<Map>()
      .map((e) => Task.fromJson(Map<String, dynamic>.from(e)))
      .toList();
}
