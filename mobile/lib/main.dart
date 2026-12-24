import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'cat_icons.dart';
import 'model.dart';
import 'native_bridge.dart';
import 'nlp.dart';
import 'ongoing_view.dart';
import 'sync_service.dart';
import 'theme.dart';

void main() {
  WidgetsFlutterBinding.ensureInitialized();
  runApp(TasksMobileApp());
}

enum AppTab { tasks, ongoing }

class TasksMobileApp extends StatefulWidget {
  @override
  _TasksMobileAppState createState() => _TasksMobileAppState();
}

class _TasksMobileAppState extends State<TasksMobileApp> with WidgetsBindingObserver {
  final _messengerKey = GlobalKey<ScaffoldMessengerState>();
  final _navKey = GlobalKey<NavigatorState>();
  String _dataDir = '';
  bool _loaded = false;
  List<Task> _tasks = [];
  UiSettings _settings = UiSettings();

  AppTab _activeTab = AppTab.tasks;
  int? _ongoingTaskId;
  TaskFilter _filter = TaskFilter.all;
  String? _tagFilter;
  SortOrder _sortOrder = SortOrder.manual;
  final Set<int> _expandedSubtasks = {};

  // Composer state
  final _composerCtrl = TextEditingController();
  Priority _newPriority = Priority.medium;
  String _newCategory = '';
  Recurrence _newRecurrence = Recurrence.none;
  String? _newDueAt;

  // Search
  bool _showSearch = false;
  final _searchCtrl = TextEditingController();

  // Ongoing notepad controllers
  final _noteCtrl = TextEditingController();
  final _subtaskCtrl = TextEditingController();
  final _linkUrlCtrl = TextEditingController();
  final _linkTitleCtrl = TextEditingController();
  bool _showAddLink = false;
  bool _notePreview = false;
  String? _linkError;
  Timer? _noteSaveTimer;
  bool _noteDirty = false;

  // Animation clock (~12 fps like desktop — super light battery!)
  Timer? _animTimer;
  double _time = 0.0;

  // Sync status & auto-sync timer
  bool _syncing = false;
  String _syncStatus = '';
  Timer? _autoSyncTimer;

  // Focus timer state for Ongoing task
  bool _timerRunning = false;
  int? _timerTaskId;
  int? _timerCountdownSecs = 25 * 60;
  double _timerElapsedSecs = 0.0;
  DateTime? _timerLastTick;
  bool _timerDone = false;

  // Settings page state
  bool _showSettings = false;
  final _tagCtrl = TextEditingController();
  final _wifiHostCtrl = TextEditingController();
  final _wifiPinCtrl = TextEditingController();
  final _ghTokenCtrl = TextEditingController();
  final _ghGistCtrl = TextEditingController();
  int _newTagColor = 4;

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance?.addObserver(this);
    _composerCtrl.addListener(() => setState(() {}));
    _searchCtrl.addListener(() => setState(() {}));
    _animTimer = Timer.periodic(Duration(milliseconds: 90), (_) {
      if (mounted) {
        setState(() {
          _time += 0.09;
          _tickTimer();
        });
      }
    });
    _initData();
  }

  @override
  void didChangeAppLifecycleState(AppLifecycleState state) {
    if (state == AppLifecycleState.paused || state == AppLifecycleState.inactive) {
      _flushNoteSave();
    }
  }

  @override
  void dispose() {
    WidgetsBinding.instance?.removeObserver(this);
    _flushNoteSave();
    _animTimer?.cancel();
    _noteSaveTimer?.cancel();
    _autoSyncTimer?.cancel();
    _composerCtrl.dispose();
    _searchCtrl.dispose();
    _noteCtrl.dispose();
    _subtaskCtrl.dispose();
    _linkUrlCtrl.dispose();
    _linkTitleCtrl.dispose();
    _tagCtrl.dispose();
    _wifiHostCtrl.dispose();
    _wifiPinCtrl.dispose();
    _ghTokenCtrl.dispose();
    _ghGistCtrl.dispose();
    super.dispose();
  }

  void _tickTimer() {
    if (!_timerRunning) {
      _timerLastTick = null;
      return;
    }
    final now = DateTime.now();
    if (_timerLastTick != null) {
      _timerElapsedSecs += now.difference(_timerLastTick!).inMilliseconds / 1000.0;
    }
    _timerLastTick = now;

    if (_timerCountdownSecs != null && _timerElapsedSecs >= _timerCountdownSecs!) {
      _timerElapsedSecs = _timerCountdownSecs!.toDouble();
      _timerRunning = false;
      _timerLastTick = null;
      _timerDone = true;
      final t = _tasks.cast<Task?>().firstWhere(
            (e) => e?.id == _timerTaskId,
            orElse: () => null,
          );
      final name = t?.text ?? 'Current task';
      _showSnack('Timer finished: $name');
    }
  }

  String _timerDisplayFor(int? taskId) {
    final secs = (_timerTaskId == taskId)
        ? (_timerCountdownSecs != null
            ? (_timerCountdownSecs! - _timerElapsedSecs).clamp(0, 999999).ceil()
            : _timerElapsedSecs.floor())
        : (_timerCountdownSecs ?? 0);
    final h = secs ~/ 3600;
    final m = (secs % 3600) ~/ 60;
    final s = secs % 60;
    final mm = m.toString().padLeft(2, '0');
    final ss = s.toString().padLeft(2, '0');
    return h > 0 ? '$h:$mm:$ss' : '$mm:$ss';
  }

  Future<void> _initData() async {
    final dir = await NativeBridge.getDataDir();
    final tasks = dir.isNotEmpty ? await loadTasksFile(dir) : <Task>[];
    if (dir.isNotEmpty) {
      cleanupOrphanedAttachments(dir, tasks);
    }
    final settings = dir.isNotEmpty ? await loadSettingsFile(dir) : UiSettings();
    NativeBridge.listenSharedContent((sc) => _handleSharedContent(sc));
    if (!mounted) return;
    setState(() {
      _dataDir = dir;
      _tasks = tasks;
      _settings = settings;
      _loaded = true;
    });
    _refreshRemindersAndWidget();
    final pendingShare = await NativeBridge.consumeSharedContent();
    if (pendingShare != null && mounted) {
      _handleSharedContent(pendingShare);
    }
    if (_settings.sync.autoSync &&
        (_settings.sync.method == SyncMethod.localWifi ||
            _settings.sync.method == SyncMethod.githubGist)) {
      _runMobileSync(null);
    }
  }

  void _refreshRemindersAndWidget() {
    final now = DateTime.now();
    var active = 0;
    var overdue = 0;
    String? topTask;
    for (final t in _tasks) {
      if (!t.completed) {
        active++;
        if (topTask == null) topTask = t.text;
        if (t.isOverdue(now)) overdue++;
        final dt = parseDueDate(t.dueAt);
        if (dt != null && dt.isAfter(now)) {
          NativeBridge.scheduleReminder(
            t.id,
            'Task Due!',
            t.text,
            dt.millisecondsSinceEpoch,
          );
        } else {
          NativeBridge.cancelReminder(t.id);
        }
      } else {
        NativeBridge.cancelReminder(t.id);
      }
    }
    NativeBridge.updateWidget(active, overdue, topTask ?? 'All tasks done!');
  }

  Future<void> _handleSharedContent(SharedContent sc) async {
    final navCtx = _navKey.currentContext;
    if (navCtx == null) return;
    final p = M3Palette.fromConfig(_settings.darkMode, _settings.accent);
    final ongoing = _ongoingTaskId != null
        ? _tasks.cast<Task?>().firstWhere((t) => t?.id == _ongoingTaskId, orElse: () => null)
        : null;

    await showDialog(
      context: navCtx,
      builder: (ctx) => AlertDialog(
        backgroundColor: p.surfaceContainerLowest,
        title: Text(
          sc.kind == 'image' ? 'Shared image' : 'Shared link / text',
          style: TextStyle(color: p.onSurface),
        ),
        content: Text(
          sc.kind == 'image' ? sc.name : sc.value,
          maxLines: 3,
          overflow: TextOverflow.ellipsis,
          style: TextStyle(color: p.onSurfaceVariant, fontSize: 13),
        ),
        actions: [
          TextButton(
            onPressed: () => Navigator.pop(ctx),
            child: Text('Cancel'),
          ),
          if (ongoing != null)
            TextButton(
              onPressed: () {
                setState(() {
                  if (sc.kind == 'image') {
                    ongoing.images.add(TaskImage(
                      id: nextId(),
                      name: sc.name,
                      file: sc.value,
                    ));
                  } else {
                    final url = normalizeUrl(sc.value);
                    if (url != null) {
                      ongoing.links.add(TaskLink(id: nextId(), url: url));
                    } else {
                      ongoing.notes = ongoing.notes.isEmpty
                          ? sc.value
                          : '${ongoing.notes}\n${sc.value}';
                      _noteCtrl.text = ongoing.notes;
                    }
                  }
                  ongoing.updatedAt = nowEpochMs();
                  _activeTab = AppTab.ongoing;
                });
                _persistTasks();
                Navigator.pop(ctx);
                _showSnack('Added to Ongoing task');
              },
              child: Text('Add to Ongoing'),
            ),
          ElevatedButton(
            style: ElevatedButton.styleFrom(primary: p.primary, onPrimary: p.onPrimary),
            onPressed: () {
              final task = Task(
                id: nextId(),
                text: sc.kind == 'image'
                    ? 'Image note: ${sc.name}'
                    : (normalizeUrl(sc.value) != null
                        ? (extractYoutubeId(sc.value) != null
                            ? 'Watch YouTube video'
                            : 'Read ${urlDomain(sc.value)}')
                        : sc.value.split('\n').first),
                updatedAt: nowEpochMs(),
              );
              if (sc.kind == 'image') {
                task.images.add(TaskImage(id: nextId(), name: sc.name, file: sc.value));
              } else {
                final url = normalizeUrl(sc.value);
                if (url != null) {
                  task.links.add(TaskLink(id: nextId(), url: url));
                } else {
                  task.notes = sc.value;
                }
              }
              setState(() {
                _tasks.insert(0, task);
                _openOngoing(task);
              });
              _persistTasks();
              Navigator.pop(ctx);
              _showSnack('Created task & opened Ongoing');
            },
            child: Text('New task'),
          ),
        ],
      ),
    );
  }

  Future<void> _persistTasks({bool triggerAutoSync = true}) async {
    if (_dataDir.isEmpty) return;
    await saveTasksFile(_dataDir, _tasks);
    _refreshRemindersAndWidget();
    if (triggerAutoSync &&
        _settings.sync.autoSync &&
        (_settings.sync.method == SyncMethod.localWifi ||
            _settings.sync.method == SyncMethod.githubGist)) {
      _autoSyncTimer?.cancel();
      _autoSyncTimer = Timer(Duration(seconds: 4), () {
        if (mounted && !_syncing) _runMobileSync(null);
      });
    }
  }

  Future<void> _persistSettings() async {
    if (_dataDir.isEmpty) return;
    await saveSettingsFile(_dataDir, _settings);
  }

  void _showSnack(String message, {String? actionLabel, VoidCallback? onAction}) {
    final p = M3Palette.fromConfig(_settings.darkMode, _settings.accent);
    final messenger = _messengerKey.currentState;
    if (messenger == null) return;
    messenger.hideCurrentSnackBar();
    messenger.showSnackBar(
      SnackBar(
        content: Text(message, style: TextStyle(color: Colors.white)),
        backgroundColor: p.dark ? p.surfaceContainerHigh : Color(0xFF26292E),
        behavior: SnackBarBehavior.floating,
        shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(12)),
        duration: Duration(seconds: actionLabel != null ? 5 : 2),
        action: actionLabel != null && onAction != null
            ? SnackBarAction(
                label: actionLabel,
                textColor: Color(0xFFA8C7FA),
                onPressed: onAction,
              )
            : null,
      ),
    );
  }

  void _flushNoteSave() {
    _noteSaveTimer?.cancel();
    if (!_noteDirty) return;
    _noteDirty = false;
    final id = _ongoingTaskId;
    if (id == null) return;
    final idx = _tasks.indexWhere((t) => t.id == id);
    if (idx < 0) return;
    if (_tasks[idx].notes != _noteCtrl.text) {
      _tasks[idx].notes = _noteCtrl.text;
      _tasks[idx].updatedAt = nowEpochMs();
      _persistTasks();
    }
  }

  void _onNoteChanged() {
    setState(() => _noteDirty = true);
    _noteSaveTimer?.cancel();
    _noteSaveTimer = Timer(Duration(milliseconds: 450), () {
      _flushNoteSave();
      if (mounted) setState(() {});
    });
  }

  void _openOngoing(Task task) {
    _flushNoteSave();
    setState(() {
      _ongoingTaskId = task.id;
      _noteCtrl.text = task.notes;
      _noteDirty = false;
      _notePreview = false;
      _subtaskCtrl.clear();
      _showAddLink = false;
      _linkUrlCtrl.clear();
      _linkTitleCtrl.clear();
      _linkError = null;
      _activeTab = AppTab.ongoing;
    });
  }

  void _addTask({String? notes}) {
    final raw = _composerCtrl.text.trim();
    if (raw.isEmpty) return;
    final now = DateTime.now();
    String text = raw;
    String? dueAt = _newDueAt;
    if (dueAt == null) {
      final parsed = extractNaturalDue(raw, now);
      text = parsed.cleanText;
      dueAt = parsed.dueAt;
    }
    final task = Task(
      id: nextId(),
      text: text,
      dueAt: dueAt,
      priority: _newPriority,
      category: _newCategory,
      recurrence: _newRecurrence,
      notes: (notes ?? '').trim(),
      updatedAt: nowEpochMs(),
    );
    setState(() {
      _tasks.insert(0, task);
      _composerCtrl.clear();
      _newDueAt = null;
      _newRecurrence = Recurrence.none;
    });
    _persistTasks();
  }

  Future<void> _showAddTaskSheet() async {
    final navCtx = _navKey.currentContext;
    if (navCtx == null) return;
    final notesCtrl = TextEditingController();
    final p = M3Palette.fromConfig(_settings.darkMode, _settings.accent);

    await showModalBottomSheet(
      context: navCtx,
      isScrollControlled: true,
      backgroundColor: p.surfaceContainerLowest,
      shape: RoundedRectangleBorder(
        borderRadius: BorderRadius.vertical(top: Radius.circular(20)),
      ),
      builder: (ctx) => StatefulBuilder(
        builder: (ctx, setSheet) {
          final now = DateTime.now();
          final nlpPreview = _newDueAt == null && _composerCtrl.text.trim().isNotEmpty
              ? extractNaturalDue(_composerCtrl.text, now).dueAt
              : null;
          return Padding(
            padding: EdgeInsets.fromLTRB(
              18,
              16,
              18,
              MediaQuery.of(ctx).viewInsets.bottom + 18,
            ),
            child: SingleChildScrollView(
              child: Column(
                mainAxisSize: MainAxisSize.min,
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  Row(
                    children: [
                      Text(
                        'New task',
                        style: TextStyle(
                          fontSize: 17,
                          fontWeight: FontWeight.w700,
                          color: p.onSurface,
                        ),
                      ),
                      Spacer(),
                      IconButton(
                        icon: Icon(Icons.close, size: 20, color: p.muted),
                        visualDensity: VisualDensity.compact,
                        onPressed: () => Navigator.pop(ctx),
                      ),
                    ],
                  ),
                  SizedBox(height: 8),
                  TextField(
                    controller: _composerCtrl,
                    autofocus: true,
                    onChanged: (_) => setSheet(() {}),
                    onSubmitted: (_) {
                      if (_composerCtrl.text.trim().isNotEmpty) {
                        _addTask(notes: notesCtrl.text);
                        Navigator.pop(ctx);
                      }
                    },
                    style: TextStyle(
                      fontSize: 14.5 * _settings.fontScale,
                      color: p.onSurface,
                    ),
                    decoration: InputDecoration(
                      hintText: 'Add a task... (e.g. gym 6pm, call in 20m)',
                      hintStyle: TextStyle(color: p.muted, fontSize: 13.5),
                      filled: true,
                      fillColor: p.surfaceContainerLow,
                      border: OutlineInputBorder(
                        borderRadius: BorderRadius.circular(12),
                        borderSide: BorderSide.none,
                      ),
                    ),
                  ),
                  if (nlpPreview != null)
                    Padding(
                      padding: EdgeInsets.only(top: 6),
                      child: Text(
                        'Auto due: ${formatFriendlyDue(nlpPreview, now)}',
                        style: TextStyle(
                          fontSize: 11.5,
                          fontWeight: FontWeight.w600,
                          color: p.primary,
                        ),
                      ),
                    ),
                  SizedBox(height: 10),
                  TextField(
                    controller: notesCtrl,
                    maxLines: 2,
                    style: TextStyle(color: p.onSurface, fontSize: 13),
                    decoration: InputDecoration(
                      hintText: 'Optional notes...',
                      hintStyle: TextStyle(color: p.muted, fontSize: 13),
                      filled: true,
                      fillColor: p.surfaceContainerLow,
                      border: OutlineInputBorder(
                        borderRadius: BorderRadius.circular(12),
                        borderSide: BorderSide.none,
                      ),
                    ),
                  ),
                  SizedBox(height: 12),
                  Wrap(
                    spacing: 6,
                    runSpacing: 6,
                    children: [
                      _choiceChip(
                        _newDueAt != null ? formatFriendlyDue(_newDueAt!, now) : 'Due date',
                        _newDueAt != null,
                        p.primaryContainer,
                        p.onPrimaryContainer,
                        p,
                        () => _pickDueDateTime(
                          (v) => setSheet(() => _newDueAt = v),
                          initial: _newDueAt,
                        ),
                      ),
                      if (_newDueAt != null)
                        _choiceChip(
                          'Clear due',
                          false,
                          p.surfaceContainer,
                          p.error,
                          p,
                          () => setSheet(() => _newDueAt = null),
                        ),
                      for (final pr in Priority.values)
                        _choiceChip(
                          pr.label,
                          _newPriority == pr,
                          pr == Priority.high ? p.errorContainer : p.primaryContainer,
                          pr == Priority.high ? p.onErrorContainer : p.onPrimaryContainer,
                          p,
                          () => setSheet(() => _newPriority = pr),
                        ),
                    ],
                  ),
                  SizedBox(height: 8),
                  Wrap(
                    spacing: 6,
                    runSpacing: 6,
                    children: [
                      _choiceChip(
                        'No tag',
                        _newCategory.isEmpty,
                        p.primaryContainer,
                        p.onPrimaryContainer,
                        p,
                        () => setSheet(() => _newCategory = ''),
                      ),
                      for (final tag in _settings.customTags)
                        _choiceChip(
                          tag.name,
                          _newCategory.toLowerCase() == tag.name.toLowerCase(),
                          p.tagColorsByIndex(tag.colorIndex)[0],
                          p.tagColorsByIndex(tag.colorIndex)[1],
                          p,
                          () => setSheet(() {
                            _newCategory =
                                _newCategory.toLowerCase() == tag.name.toLowerCase()
                                    ? ''
                                    : tag.name;
                          }),
                        ),
                    ],
                  ),
                  SizedBox(height: 8),
                  Wrap(
                    spacing: 6,
                    runSpacing: 6,
                    children: [
                      for (final r in Recurrence.values)
                        _choiceChip(
                          r.label,
                          _newRecurrence == r,
                          p.primaryContainer,
                          p.onPrimaryContainer,
                          p,
                          () => setSheet(() => _newRecurrence = r),
                        ),
                    ],
                  ),
                  SizedBox(height: 16),
                  Row(
                    mainAxisAlignment: MainAxisAlignment.end,
                    children: [
                      TextButton(
                        onPressed: () => Navigator.pop(ctx),
                        child: Text('Cancel', style: TextStyle(color: p.onSurfaceVariant)),
                      ),
                      SizedBox(width: 8),
                      ElevatedButton(
                        style: ElevatedButton.styleFrom(
                          primary: p.primary,
                          onPrimary: p.onPrimary,
                          shape: RoundedRectangleBorder(
                            borderRadius: BorderRadius.circular(12),
                          ),
                        ),
                        onPressed: () {
                          if (_composerCtrl.text.trim().isNotEmpty) {
                            _addTask(notes: notesCtrl.text);
                            Navigator.pop(ctx);
                          }
                        },
                        child: Text('Add task'),
                      ),
                    ],
                  ),
                ],
              ),
            ),
          );
        },
      ),
    );
  }

  void _toggleTask(Task task) {
    final now = DateTime.now();
    final nextVal = !task.completed;
    String? msg;
    setState(() {
      task.completed = nextVal;
      task.updatedAt = nowEpochMs();
      if (nextVal) {
        _settings.recordCompletion(now);
        _persistSettings();
        if (task.recurrence != Recurrence.none) {
          final nextDue = task.recurrence.nextDue(task.dueAt);
          final cloned = Task(
            id: nextId(),
            text: task.text,
            dueAt: nextDue,
            priority: task.priority,
            category: task.category,
            recurrence: task.recurrence,
            notes: task.notes,
            subtasks: task.subtasks
                .map((s) => Subtask(id: nextId(), text: s.text, completed: false))
                .toList(),
            updatedAt: nowEpochMs(),
          );
          _tasks.insert(0, cloned);
          msg = nextDue != null
              ? 'Done! Next ${task.recurrence.shortLabel} scheduled for ${formatFriendlyDue(nextDue, now)}'
              : 'Done! Next recurring task added';
        }
      }
    });
    _persistTasks();
    if (msg != null) _showSnack(msg!);
  }

  void _deleteTask(Task task) {
    final idx = _tasks.indexWhere((t) => t.id == task.id);
    if (idx < 0) return;
    _flushNoteSave();
    final removed = _tasks[idx];
    setState(() {
      _tasks.removeAt(idx);
      _settings.sync.recordDeletion(task.id, nowEpochMs());
      _expandedSubtasks.remove(task.id);
      if (_ongoingTaskId == task.id) {
        _ongoingTaskId = null;
        if (_activeTab == AppTab.ongoing) _activeTab = AppTab.tasks;
      }
    });
    _persistTasks();
    _persistSettings();
    _showSnack(
      'Task deleted',
      actionLabel: 'Undo',
      onAction: () {
        setState(() {
          removed.updatedAt = nowEpochMs();
          _settings.sync.clearDeletion(removed.id);
          final at = idx.clamp(0, _tasks.length);
          _tasks.insert(at, removed);
        });
        _persistTasks();
        _persistSettings();
      },
    );
  }

  void _clearCompleted() {
    final count = _tasks.where((t) => t.completed).length;
    if (count == 0) return;
    setState(() {
      final delAt = nowEpochMs();
      for (final t in _tasks.where((t) => t.completed)) {
        _settings.sync.recordDeletion(t.id, delAt);
      }
      _tasks.removeWhere((t) => t.completed);
      if (_ongoingTaskId != null && !_tasks.any((t) => t.id == _ongoingTaskId)) {
        _ongoingTaskId = null;
        if (_activeTab == AppTab.ongoing) _activeTab = AppTab.tasks;
      }
    });
    _persistTasks();
    _persistSettings();
    _showSnack('Cleared $count done task${count == 1 ? '' : 's'}');
  }

  List<Task> _visibleTasks() {
    final q = _searchCtrl.text.trim().toLowerCase();
    final list = _tasks.where((t) {
      if (_filter == TaskFilter.active && t.completed) return false;
      if (_filter == TaskFilter.completed && !t.completed) return false;
      if (_tagFilter != null && t.category.toLowerCase() != _tagFilter!.toLowerCase()) {
        return false;
      }
      if (q.isEmpty) return true;
      return t.text.toLowerCase().contains(q) ||
          t.notes.toLowerCase().contains(q) ||
          t.category.toLowerCase().contains(q) ||
          t.subtasks.any((s) => s.text.toLowerCase().contains(q));
    }).toList();

    switch (_sortOrder) {
      case SortOrder.manual:
        break;
      case SortOrder.dueSoon:
        list.sort((a, b) {
          if (a.completed != b.completed) return a.completed ? 1 : -1;
          final da = a.dueAt ?? '9999-99-99 99:99';
          final db = b.dueAt ?? '9999-99-99 99:99';
          return da.compareTo(db);
        });
        break;
      case SortOrder.priorityHigh:
        list.sort((a, b) {
          if (a.completed != b.completed) return a.completed ? 1 : -1;
          return b.priority.index.compareTo(a.priority.index);
        });
        break;
      case SortOrder.newest:
        list.sort((a, b) => b.id.compareTo(a.id));
        break;
    }
    return list;
  }

  Future<void> _pickDueDateTime(ValueChanged<String?> onPicked, {String? initial}) async {
    final navCtx = _navKey.currentContext;
    if (navCtx == null) return;
    final now = DateTime.now();
    final initDt = parseDueDate(initial) ?? now.add(Duration(hours: 1));
    final date = await showDatePicker(
      context: navCtx,
      initialDate: initDt,
      firstDate: DateTime(now.year - 1),
      lastDate: DateTime(now.year + 10),
    );
    if (date == null) return;
    final time = await showTimePicker(
      context: navCtx,
      initialTime: TimeOfDay(hour: initDt.hour, minute: initDt.minute),
    );
    if (time == null) return;
    final combined = DateTime(date.year, date.month, date.day, time.hour, time.minute);
    onPicked(formatDueDate(combined));
  }

  Future<void> _showEditSheet(Task task) async {
    final navCtx = _navKey.currentContext;
    if (navCtx == null) return;
    final textCtrl = TextEditingController(text: task.text);
    final notesCtrl = TextEditingController(text: task.notes);
    var priority = task.priority;
    var category = task.hasTag ? task.category : '';
    var recurrence = task.recurrence;
    String? dueAt = task.dueAt;

    final p = M3Palette.fromConfig(_settings.darkMode, _settings.accent);
    await showModalBottomSheet(
      context: navCtx,
      isScrollControlled: true,
      backgroundColor: p.surfaceContainerLowest,
      shape: RoundedRectangleBorder(
        borderRadius: BorderRadius.vertical(top: Radius.circular(20)),
      ),
      builder: (ctx) => StatefulBuilder(
        builder: (ctx, setSheet) => Padding(
          padding: EdgeInsets.fromLTRB(
            18,
            16,
            18,
            MediaQuery.of(ctx).viewInsets.bottom + 18,
          ),
          child: SingleChildScrollView(
            child: Column(
              mainAxisSize: MainAxisSize.min,
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Text(
                  'Edit task',
                  style: TextStyle(
                    fontSize: 16,
                    fontWeight: FontWeight.w700,
                    color: p.onSurface,
                  ),
                ),
                SizedBox(height: 10),
                TextField(
                  controller: textCtrl,
                  style: TextStyle(color: p.onSurface),
                  decoration: InputDecoration(
                    labelText: 'Title',
                    labelStyle: TextStyle(color: p.muted),
                    filled: true,
                    fillColor: p.surfaceContainerLow,
                    border: OutlineInputBorder(
                      borderRadius: BorderRadius.circular(12),
                      borderSide: BorderSide.none,
                    ),
                  ),
                ),
                SizedBox(height: 10),
                TextField(
                  controller: notesCtrl,
                  maxLines: 3,
                  style: TextStyle(color: p.onSurface, fontSize: 13),
                  decoration: InputDecoration(
                    labelText: 'Notes',
                    labelStyle: TextStyle(color: p.muted),
                    filled: true,
                    fillColor: p.surfaceContainerLow,
                    border: OutlineInputBorder(
                      borderRadius: BorderRadius.circular(12),
                      borderSide: BorderSide.none,
                    ),
                  ),
                ),
                SizedBox(height: 10),
                Wrap(
                  spacing: 6,
                  runSpacing: 6,
                  children: [
                    for (final pr in Priority.values)
                      _choiceChip(
                        pr.label,
                        priority == pr,
                        pr == Priority.high ? p.errorContainer : p.primaryContainer,
                        pr == Priority.high ? p.onErrorContainer : p.onPrimaryContainer,
                        p,
                        () => setSheet(() => priority = pr),
                      ),
                    _choiceChip(
                      dueAt != null ? formatFriendlyDue(dueAt!, DateTime.now()) : 'Due date',
                      dueAt != null,
                      p.primaryContainer,
                      p.onPrimaryContainer,
                      p,
                      () => _pickDueDateTime(
                        (v) => setSheet(() => dueAt = v),
                        initial: dueAt,
                      ),
                    ),
                    if (dueAt != null)
                      _choiceChip(
                        'Clear due',
                        false,
                        p.surfaceContainer,
                        p.error,
                        p,
                        () => setSheet(() => dueAt = null),
                      ),
                  ],
                ),
                SizedBox(height: 8),
                Wrap(
                  spacing: 6,
                  runSpacing: 6,
                  children: [
                    _choiceChip(
                      'No tag',
                      category.isEmpty,
                      p.primaryContainer,
                      p.onPrimaryContainer,
                      p,
                      () => setSheet(() => category = ''),
                    ),
                    for (final tag in _settings.customTags)
                      _choiceChip(
                        tag.name,
                        category.toLowerCase() == tag.name.toLowerCase(),
                        p.tagColorsByIndex(tag.colorIndex)[0],
                        p.tagColorsByIndex(tag.colorIndex)[1],
                        p,
                        () => setSheet(() => category = tag.name),
                      ),
                  ],
                ),
                SizedBox(height: 8),
                Wrap(
                  spacing: 6,
                  runSpacing: 6,
                  children: [
                    for (final r in Recurrence.values)
                      _choiceChip(
                        r.label,
                        recurrence == r,
                        p.primaryContainer,
                        p.onPrimaryContainer,
                        p,
                        () => setSheet(() => recurrence = r),
                      ),
                  ],
                ),
                SizedBox(height: 16),
                Row(
                  children: [
                    IconButton(
                      icon: Icon(Icons.delete_outline, color: p.error),
                      tooltip: 'Delete task',
                      onPressed: () {
                        Navigator.pop(ctx);
                        _deleteTask(task);
                      },
                    ),
                    Spacer(),
                    TextButton(
                      onPressed: () => Navigator.pop(ctx),
                      child: Text('Cancel', style: TextStyle(color: p.onSurfaceVariant)),
                    ),
                    SizedBox(width: 6),
                    ElevatedButton(
                      style: ElevatedButton.styleFrom(
                        primary: p.primary,
                        onPrimary: p.onPrimary,
                        shape: RoundedRectangleBorder(
                          borderRadius: BorderRadius.circular(12),
                        ),
                      ),
                      onPressed: () {
                        final trimmed = textCtrl.text.trim();
                        if (trimmed.isNotEmpty) {
                          setState(() {
                            task.text = trimmed;
                            task.notes = notesCtrl.text;
                            if (task.dueAt != dueAt) {
                              task.dueAt = dueAt;
                              task.notified = false;
                            }
                            task.priority = priority;
                            task.category = category;
                            task.recurrence = recurrence;
                            task.updatedAt = nowEpochMs();
                            if (_ongoingTaskId == task.id) {
                              _noteCtrl.text = task.notes;
                              _noteDirty = false;
                            }
                          });
                          _persistTasks();
                        }
                        Navigator.pop(ctx);
                      },
                      child: Text('Save'),
                    ),
                  ],
                ),
              ],
            ),
          ),
        ),
      ),
    );
  }

  Future<void> _runMobileSync(StateSetter? setSheet) async {
    if (_syncing) return;
    _flushNoteSave();
    final cfg = _settings.sync;
    if (cfg.method == SyncMethod.none) {
      _showSnack('Select a sync method first');
      return;
    }

    setState(() {
      _syncing = true;
      _syncStatus = 'Syncing via ${cfg.method.label}...';
    });
    setSheet?.call(() {});

    try {
      SyncResult res;
      if (cfg.method == SyncMethod.localWifi) {
        res = await SyncService.syncLocalWifi(
          cfg: cfg,
          dataDir: _dataDir,
          localTasks: _tasks,
          settings: _settings,
        );
      } else if (cfg.method == SyncMethod.sharedFolder) {
        final raw = await NativeBridge.importBackup();
        if (raw == null || raw.trim().isEmpty) {
          setState(() {
            _syncing = false;
            _syncStatus = 'Sync canceled';
          });
          setSheet?.call(() {});
          return;
        }
        final remote = SyncPayload.parse(raw);
        final merged = mergeSyncPayloads(
          _tasks,
          cfg.deletedTombstones,
          remote.tasks,
          remote.deleted,
          nowEpochMs(),
        );
        final meta = mergeSyncMetadata(
          _settings.customTags,
          remote.customTags,
          _settings.streakDays,
          remote.streakDays,
          _settings.lastCompletedDate,
          remote.lastCompletedDate,
          _settings.completedHistory,
          remote.completedHistory,
        );
        final outJson = JsonEncoder.withIndent('  ').convert(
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
        await NativeBridge.exportBackup(outJson, 'tasks-sync.json');
        res = SyncResult(
          tasks: merged.tasks,
          deleted: merged.deleted,
          tags: meta.tags,
          streakDays: meta.streakDays,
          lastCompletedDate: meta.lastCompletedDate,
          completedHistory: meta.completedHistory,
          message: 'Merged & saved tasks-sync.json (${merged.tasks.length} tasks)',
        );
      } else {
        res = await SyncService.syncGithubGist(
          cfg: cfg,
          localTasks: _tasks,
          settings: _settings,
        );
      }

      setState(() {
        _tasks = res.tasks;
        _settings.sync.deletedTombstones = res.deleted;
        _settings.customTags = res.tags;
        _settings.streakDays = res.streakDays;
        _settings.lastCompletedDate = res.lastCompletedDate;
        _settings.completedHistory = res.completedHistory;
        _settings.sync.lastSyncAt = friendlySyncNow();
        if (res.newGistId != null) {
          _settings.sync.githubGistId = res.newGistId!;
        }
        _syncing = false;
        _syncStatus = res.message;
      });
      await _persistTasks(triggerAutoSync: false);
      await _persistSettings();
      setSheet?.call(() {});
      _showSnack(res.message);
    } catch (e) {
      final err = e.toString().replaceFirst('Exception: ', '');
      setState(() {
        _syncing = false;
        _syncStatus = 'Sync error: $err';
      });
      setSheet?.call(() {});
      _showSnack('Sync failed: $err');
    }
  }

  void _openSettingsPage() {
    _flushNoteSave();
    setState(() {
      _wifiHostCtrl.text = _settings.sync.wifiHost;
      _wifiPinCtrl.text = _settings.sync.wifiPin;
      _ghTokenCtrl.text = _settings.sync.githubToken;
      _ghGistCtrl.text = _settings.sync.githubGistId;
      _showSettings = true;
    });
  }

  Widget _buildSettingsPage(M3Palette pal) {
    return ListView(
      padding: EdgeInsets.fromLTRB(16, 12, 16, 28),
      children: [
        // Top Settings page header
        Row(
          children: [
            IconButton(
              icon: Icon(Icons.arrow_back_rounded, color: pal.onSurface),
              onPressed: () => setState(() => _showSettings = false),
              visualDensity: VisualDensity.compact,
            ),
            SizedBox(width: 4),
            Text(
              'Settings',
              style: TextStyle(
                fontSize: 20,
                fontWeight: FontWeight.w700,
                color: pal.onSurface,
              ),
            ),
            Spacer(),
            _miniPill('v0.8.0', pal.surfaceContainer, pal.onSurfaceVariant),
          ],
        ),
        SizedBox(height: 12),

        // Appearance card
        _settingsSectionCard(
          pal,
          'Appearance',
          Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              SwitchListTile(
                contentPadding: EdgeInsets.zero,
                title: Text('Dark mode', style: TextStyle(color: pal.onSurface)),
                value: _settings.darkMode,
                activeColor: pal.primary,
                onChanged: (v) {
                  setState(() => _settings.darkMode = v);
                  _persistSettings();
                },
              ),
              SwitchListTile(
                contentPadding: EdgeInsets.zero,
                title: Text('Compact list', style: TextStyle(color: pal.onSurface)),
                value: _settings.compactMode,
                activeColor: pal.primary,
                onChanged: (v) {
                  setState(() => _settings.compactMode = v);
                  _persistSettings();
                },
              ),
              SizedBox(height: 6),
              Text(
                'Accent color',
                style: TextStyle(color: pal.onSurfaceVariant, fontSize: 12.5),
              ),
              SizedBox(height: 8),
              Row(
                children: AccentColor.values.map((ac) {
                  final selected = _settings.accent == ac;
                  return GestureDetector(
                    onTap: () {
                      setState(() => _settings.accent = ac);
                      _persistSettings();
                    },
                    child: Container(
                      width: 32,
                      height: 32,
                      margin: EdgeInsets.only(right: 12),
                      decoration: BoxDecoration(
                        shape: BoxShape.circle,
                        color: M3Palette.accentPreview(ac),
                        border: selected
                            ? Border.all(color: pal.onSurface, width: 2.5)
                            : null,
                      ),
                    ),
                  );
                }).toList(),
              ),
              SizedBox(height: 14),
              Text(
                'Font scale: ${(_settings.fontScale * 100).round()}%',
                style: TextStyle(color: pal.onSurfaceVariant, fontSize: 12.5),
              ),
              Slider(
                value: _settings.fontScale,
                min: 0.85,
                max: 1.25,
                activeColor: pal.primary,
                onChanged: (v) {
                  setState(() => _settings.fontScale = v);
                  _persistSettings();
                },
              ),
            ],
          ),
        ),
        SizedBox(height: 12),

        // Custom Tags card
        _settingsSectionCard(
          pal,
          'Custom tags',
          Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Wrap(
                spacing: 6,
                runSpacing: 6,
                children: _settings.customTags.map((tag) {
                  final colors = pal.tagColorsByIndex(tag.colorIndex);
                  return InputChip(
                    label: Text(tag.name, style: TextStyle(color: colors[1], fontSize: 12)),
                    backgroundColor: colors[0],
                    deleteIconColor: colors[1],
                    onDeleted: () {
                      setState(() {
                        _settings.customTags.remove(tag);
                        if (_tagFilter?.toLowerCase() == tag.name.toLowerCase()) {
                          _tagFilter = null;
                        }
                      });
                      _persistSettings();
                    },
                  );
                }).toList(),
              ),
              SizedBox(height: 10),
              Row(
                children: [
                  Expanded(
                    child: TextField(
                      controller: _tagCtrl,
                      style: TextStyle(color: pal.onSurface, fontSize: 13),
                      decoration: InputDecoration(
                        hintText: 'New tag name',
                        hintStyle: TextStyle(color: pal.muted),
                        isDense: true,
                        filled: true,
                        fillColor: pal.surfaceContainerLow,
                        border: OutlineInputBorder(
                          borderRadius: BorderRadius.circular(10),
                          borderSide: BorderSide.none,
                        ),
                      ),
                    ),
                  ),
                  SizedBox(width: 8),
                  ElevatedButton(
                    style: ElevatedButton.styleFrom(
                      primary: pal.primary,
                      onPrimary: pal.onPrimary,
                    ),
                    onPressed: () {
                      final name = _tagCtrl.text.trim();
                      if (name.isNotEmpty &&
                          !_settings.customTags
                              .any((t) => t.name.toLowerCase() == name.toLowerCase())) {
                        setState(() {
                          _settings.customTags.add(
                            CustomTag(name: name, colorIndex: _newTagColor % 6),
                          );
                          _newTagColor++;
                          _tagCtrl.clear();
                        });
                        _persistSettings();
                      }
                    },
                    child: Text('Add'),
                  ),
                ],
              ),
            ],
          ),
        ),
        SizedBox(height: 12),

        // Sync card
        _settingsSectionCard(
          pal,
          'Sync (PC ↔ Phone)',
          Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              if (_settings.sync.lastSyncAt != null)
                Padding(
                  padding: EdgeInsets.only(bottom: 8),
                  child: Text(
                    'Last synced: ${_settings.sync.lastSyncAt}',
                    style: TextStyle(fontSize: 11.5, color: pal.muted),
                  ),
                ),
              Wrap(
                spacing: 6,
                runSpacing: 6,
                children: SyncMethod.values.map((m) {
                  return _choiceChip(
                    m.label,
                    _settings.sync.method == m,
                    pal.primary,
                    pal.onPrimary,
                    pal,
                    () {
                      setState(() => _settings.sync.method = m);
                      _persistSettings();
                    },
                  );
                }).toList(),
              ),
              SizedBox(height: 10),
              if (_settings.sync.method == SyncMethod.none)
                Text(
                  'Manual mode — use Export / Import backup below, or pick a sync method above.',
                  style: TextStyle(fontSize: 12, color: pal.muted),
                ),
              if (_settings.sync.method == SyncMethod.localWifi) ...[
                _syncTextField(
                  controller: _wifiHostCtrl,
                  hint: 'PC address (e.g. 192.168.1.5:48765)',
                  palette: pal,
                  onChanged: (v) {
                    _settings.sync.wifiHost = v;
                    _persistSettings();
                  },
                ),
                SizedBox(height: 8),
                _syncTextField(
                  controller: _wifiPinCtrl,
                  hint: '6-digit PIN from PC Settings → Sync',
                  palette: pal,
                  onChanged: (v) {
                    _settings.sync.wifiPin = v;
                    _persistSettings();
                  },
                ),
                SizedBox(height: 10),
                Wrap(
                  spacing: 8,
                  runSpacing: 6,
                  children: [
                    ElevatedButton(
                      style: ElevatedButton.styleFrom(
                        primary: pal.primary,
                        onPrimary: pal.onPrimary,
                      ),
                      onPressed: _syncing ? null : () => _runMobileSync(null),
                      child: Text(_syncing ? 'Syncing...' : 'Sync with PC now'),
                    ),
                    OutlinedButton(
                      onPressed: () async {
                        final data = await Clipboard.getData('text/plain');
                        final parsed = parsePairingCode(data?.text ?? '');
                        if (parsed == null) {
                          _showSnack('Copy pairing code from PC Settings → Sync first');
                          return;
                        }
                        setState(() {
                          _settings.sync.wifiHost = parsed.host;
                          _settings.sync.wifiPin = parsed.pin;
                          _wifiHostCtrl.text = parsed.host;
                          _wifiPinCtrl.text = parsed.pin;
                        });
                        _persistSettings();
                        _showSnack('Paired with ${parsed.host}');
                      },
                      child: Text('Paste code', style: TextStyle(color: pal.primary)),
                    ),
                  ],
                ),
              ],
              if (_settings.sync.method == SyncMethod.sharedFolder) ...[
                Text(
                  'Pick tasks-sync.json from your Syncthing, Google Drive, or OneDrive folder to merge & save back.',
                  style: TextStyle(fontSize: 12, color: pal.muted),
                ),
                SizedBox(height: 10),
                ElevatedButton(
                  style: ElevatedButton.styleFrom(
                    primary: pal.primary,
                    onPrimary: pal.onPrimary,
                  ),
                  onPressed: _syncing ? null : () => _runMobileSync(null),
                  child: Text(_syncing ? 'Syncing...' : 'Sync shared file'),
                ),
              ],
              if (_settings.sync.method == SyncMethod.githubGist) ...[
                _syncTextField(
                  controller: _ghTokenCtrl,
                  hint: 'GitHub Token (gist scope)',
                  palette: pal,
                  obscure: true,
                  onChanged: (v) {
                    _settings.sync.githubToken = v;
                    _persistSettings();
                  },
                ),
                SizedBox(height: 8),
                _syncTextField(
                  controller: _ghGistCtrl,
                  hint: 'Gist ID (blank auto-creates private Gist)',
                  palette: pal,
                  onChanged: (v) {
                    _settings.sync.githubGistId = v;
                    _persistSettings();
                  },
                ),
                SizedBox(height: 10),
                ElevatedButton(
                  style: ElevatedButton.styleFrom(
                    primary: pal.primary,
                    onPrimary: pal.onPrimary,
                  ),
                  onPressed: _syncing ? null : () => _runMobileSync(null),
                  child: Text(_syncing ? 'Syncing...' : 'Sync GitHub now'),
                ),
              ],
              if (_settings.sync.method == SyncMethod.localWifi ||
                  _settings.sync.method == SyncMethod.githubGist)
                SwitchListTile(
                  contentPadding: EdgeInsets.zero,
                  dense: true,
                  title: Text(
                    'Auto-sync on open & edits',
                    style: TextStyle(fontSize: 12.5, color: pal.onSurface),
                  ),
                  value: _settings.sync.autoSync,
                  activeColor: pal.primary,
                  onChanged: (v) {
                    setState(() => _settings.sync.autoSync = v);
                    _persistSettings();
                  },
                ),
              if (_syncStatus.isNotEmpty) ...[
                SizedBox(height: 6),
                Text(
                  _syncStatus,
                  style: TextStyle(
                    fontSize: 12,
                    color: _syncStatus.toLowerCase().contains('error')
                        ? pal.error
                        : pal.onSurfaceVariant,
                  ),
                ),
              ],
            ],
          ),
        ),
        SizedBox(height: 12),

        // Backup card
        _settingsSectionCard(
          pal,
          'Backup',
          Column(
            children: [
              Row(
                children: [
                  Expanded(
                    child: OutlinedButton(
                      onPressed: () async {
                        final now = DateTime.now();
                        final stamp =
                            '${now.year}${now.month.toString().padLeft(2, '0')}${now.day.toString().padLeft(2, '0')}-${now.hour.toString().padLeft(2, '0')}${now.minute.toString().padLeft(2, '0')}';
                        final json = JsonEncoder.withIndent('  ')
                            .convert(_tasks.map((t) => t.toJson()).toList());
                        try {
                          final name = await NativeBridge.exportBackup(
                            json,
                            'tasks-backup-$stamp.json',
                          );
                          if (name != null) _showSnack('Exported: $name');
                        } catch (e) {
                          _showSnack('Export failed: $e');
                        }
                      },
                      child: Text('Export backup', style: TextStyle(color: pal.primary)),
                    ),
                  ),
                  SizedBox(width: 8),
                  Expanded(
                    child: OutlinedButton(
                      onPressed: () async {
                        try {
                          final raw = await NativeBridge.importBackup();
                          if (raw == null || raw.trim().isEmpty) return;
                          final imported = decodeBackupJson(raw);
                          _confirmImport(imported);
                        } catch (e) {
                          _showSnack('Invalid backup JSON');
                        }
                      },
                      child: Text('Import backup', style: TextStyle(color: pal.primary)),
                    ),
                  ),
                ],
              ),
              SizedBox(height: 8),
              SizedBox(
                width: double.infinity,
                child: OutlinedButton(
                  onPressed: () async {
                    final removed = await cleanupOrphanedAttachments(_dataDir, _tasks);
                    _showSnack(
                      removed > 0
                          ? 'Removed $removed unused image${removed == 1 ? '' : 's'}'
                          : 'All attachments are in use',
                    );
                  },
                  child: Text('Clean unused images', style: TextStyle(color: pal.onSurfaceVariant)),
                ),
              ),
              SizedBox(height: 8),
              Text(
                'Tasks Mobile v0.8.0 · Compatible with Desktop JSON',
                style: TextStyle(fontSize: 11, color: pal.muted),
              ),
            ],
          ),
        ),
      ],
    );
  }

  Widget _settingsSectionCard(M3Palette pal, String title, Widget child) {
    return Container(
      padding: EdgeInsets.all(14),
      decoration: BoxDecoration(
        color: pal.surfaceContainerLowest,
        borderRadius: BorderRadius.circular(16),
        border: Border.all(color: pal.outlineVariant),
      ),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Text(
            title,
            style: TextStyle(
              fontSize: 13.5,
              fontWeight: FontWeight.w700,
              color: pal.onSurface,
            ),
          ),
          SizedBox(height: 8),
          child,
        ],
      ),
    );
  }

  void _confirmImport(List<Task> imported) {
    final navCtx = _navKey.currentContext;
    if (navCtx == null) return;
    showDialog(
      context: navCtx,
      builder: (ctx) => AlertDialog(
        title: Text('Import ${imported.length} tasks'),
        content: Text('Merge with existing tasks or replace all current tasks?'),
        actions: [
          TextButton(
            onPressed: () => Navigator.pop(ctx),
            child: Text('Cancel'),
          ),
          TextButton(
            onPressed: () {
              final existingIds = _tasks.map((t) => t.id).toSet();
              var added = 0;
              setState(() {
                for (final t in imported) {
                  if (!existingIds.contains(t.id)) {
                    _tasks.add(t);
                    added++;
                  }
                }
              });
              _persistTasks();
              Navigator.pop(ctx);
              _showSnack('Merged $added new tasks');
            },
            child: Text('Merge'),
          ),
          ElevatedButton(
            onPressed: () {
              setState(() => _tasks = imported);
              _persistTasks();
              Navigator.pop(ctx);
              _showSnack('Replaced with ${imported.length} tasks');
            },
            child: Text('Replace'),
          ),
        ],
      ),
    );
  }

  Widget _syncTextField({
    required TextEditingController controller,
    required String hint,
    required M3Palette palette,
    required ValueChanged<String> onChanged,
    bool obscure = false,
  }) {
    return TextField(
      controller: controller,
      obscureText: obscure,
      onChanged: onChanged,
      style: TextStyle(color: palette.onSurface, fontSize: 12.5),
      decoration: InputDecoration(
        hintText: hint,
        hintStyle: TextStyle(color: palette.muted, fontSize: 12),
        isDense: true,
        filled: true,
        fillColor: palette.surfaceContainerLowest,
        border: OutlineInputBorder(
          borderRadius: BorderRadius.circular(10),
          borderSide: BorderSide(color: palette.outlineVariant),
        ),
        enabledBorder: OutlineInputBorder(
          borderRadius: BorderRadius.circular(10),
          borderSide: BorderSide(color: palette.outlineVariant),
        ),
      ),
    );
  }

  Widget _choiceChip(
    String label,
    bool selected,
    Color selBg,
    Color selFg,
    M3Palette p,
    VoidCallback onTap,
  ) {
    return GestureDetector(
      onTap: onTap,
      child: Container(
        padding: EdgeInsets.symmetric(horizontal: 10, vertical: 6),
        decoration: BoxDecoration(
          color: selected ? selBg : p.surfaceContainerLow,
          borderRadius: BorderRadius.circular(10),
          border: Border.all(
            color: selected ? Colors.transparent : p.outlineVariant,
          ),
        ),
        child: Text(
          label,
          style: TextStyle(
            fontSize: 11.5,
            fontWeight: FontWeight.w600,
            color: selected ? selFg : p.onSurfaceVariant,
          ),
        ),
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    final p = M3Palette.fromConfig(_settings.darkMode, _settings.accent);
    final now = DateTime.now();
    final total = _tasks.length;
    final completed = _tasks.where((t) => t.completed).length;
    final active = total - completed;
    final overdue = _tasks.where((t) => t.isOverdue(now)).length;

    final headerMood = (total > 0 && active == 0)
        ? CatMood.happy
        : (overdue > 0 ? CatMood.hurry : CatMood.sleep);

    final subtitle = total == 0
        ? 'Meow! Add a task to start'
        : (active == 0
            ? 'Purrfect — all tasks done!'
            : (overdue > 0
                ? '$overdue hurry · $active undone · $completed done'
                : '$active undone · $completed done'));

    final hasOngoing = _ongoingTaskId != null && _tasks.any((t) => t.id == _ongoingTaskId);
    final ongoingTask = hasOngoing
        ? _tasks.firstWhere((t) => t.id == _ongoingTaskId)
        : null;

    return MaterialApp(
      debugShowCheckedModeBanner: false,
      scaffoldMessengerKey: _messengerKey,
      navigatorKey: _navKey,
      title: 'Tasks',
      theme: ThemeData(
        brightness: p.dark ? Brightness.dark : Brightness.light,
        scaffoldBackgroundColor: p.surface,
        primaryColor: p.primary,
      ),
      home: Builder(
        builder: (ctx) => WillPopScope(
          onWillPop: () async {
            if (_showSettings) {
              setState(() => _showSettings = false);
              return false;
            }
            if (_activeTab == AppTab.ongoing) {
              _flushNoteSave();
              setState(() => _activeTab = AppTab.tasks);
              return false;
            }
            return true;
          },
          child: Scaffold(
          backgroundColor: p.surface,
          floatingActionButton: (_loaded && !_showSettings && _activeTab == AppTab.tasks)
              ? FloatingActionButton.extended(
                  backgroundColor: p.primary,
                  foregroundColor: p.onPrimary,
                  onPressed: _showAddTaskSheet,
                  icon: Icon(Icons.add, size: 22),
                  label: Text(
                    'Add task',
                    style: TextStyle(fontWeight: FontWeight.w600),
                  ),
                )
              : null,
          body: SafeArea(
            child: !_loaded
                ? Center(child: CircularProgressIndicator(color: p.primary))
                : (_showSettings
                    ? _buildSettingsPage(p)
                    : Column(
                    children: [
                      // Header
                      Padding(
                        padding: EdgeInsets.fromLTRB(16, 12, 10, 8),
                        child: Row(
                          children: [
                            AnimatedCatBadge(
                              mood: headerMood,
                              palette: p,
                              size: 42,
                              time: _time,
                            ),
                            SizedBox(width: 10),
                            Expanded(
                              child: Column(
                                crossAxisAlignment: CrossAxisAlignment.start,
                                children: [
                                  Row(
                                    children: [
                                      Text(
                                        'Tasks',
                                        style: TextStyle(
                                          fontSize: 21,
                                          fontWeight: FontWeight.w700,
                                          color: p.onSurface,
                                        ),
                                      ),
                                      if (_settings.streakDays > 0) ...[
                                        SizedBox(width: 8),
                                        Container(
                                          padding: EdgeInsets.symmetric(
                                            horizontal: 8,
                                            vertical: 2,
                                          ),
                                          decoration: BoxDecoration(
                                            color: p.successContainer,
                                            borderRadius: BorderRadius.circular(10),
                                          ),
                                          child: Text(
                                            '${_settings.streakDays}d · ${_settings.completedThisWeek(now)} wk',
                                            style: TextStyle(
                                              fontSize: 10.5,
                                              fontWeight: FontWeight.w600,
                                              color: p.success,
                                            ),
                                          ),
                                        ),
                                      ],
                                    ],
                                  ),
                                  Text(
                                    subtitle,
                                    style: TextStyle(
                                      fontSize: 12,
                                      color: overdue > 0 ? p.error : p.onSurfaceVariant,
                                    ),
                                  ),
                                ],
                              ),
                            ),
                            IconButton(
                              icon: Icon(
                                _settings.darkMode
                                    ? Icons.wb_sunny_outlined
                                    : Icons.brightness_2_outlined,
                                color: p.onSurfaceVariant,
                              ),
                              onPressed: () {
                                setState(() => _settings.darkMode = !_settings.darkMode);
                                _persistSettings();
                              },
                            ),
                            IconButton(
                              icon: Icon(Icons.settings_outlined, color: p.onSurfaceVariant),
                              onPressed: _openSettingsPage,
                            ),
                          ],
                        ),
                      ),

                      // Progress bar
                      Padding(
                        padding: EdgeInsets.symmetric(horizontal: 16),
                        child: ClipRRect(
                          borderRadius: BorderRadius.circular(4),
                          child: LinearProgressIndicator(
                            value: total == 0 ? 0.0 : completed / total,
                            minHeight: 5,
                            backgroundColor: p.surfaceContainer,
                            valueColor: AlwaysStoppedAnimation<Color>(
                              active == 0 && total > 0 ? p.success : p.primary,
                            ),
                          ),
                        ),
                      ),
                      SizedBox(height: 10),

                      // Workspace Tabs: Tasks | Ongoing + Search icon
                      Padding(
                        padding: EdgeInsets.symmetric(horizontal: 16),
                        child: Row(
                          children: [
                            Container(
                              padding: EdgeInsets.all(3),
                              decoration: BoxDecoration(
                                color: p.surfaceContainerLow,
                                borderRadius: BorderRadius.circular(14),
                              ),
                              child: Row(
                                mainAxisSize: MainAxisSize.min,
                                children: [
                                  _tabButton('Tasks', _activeTab == AppTab.tasks, p, () {
                                    _flushNoteSave();
                                    setState(() => _activeTab = AppTab.tasks);
                                  }),
                                  SizedBox(width: 3),
                                  _tabButton(
                                    _timerRunning
                                        ? 'Ongoing · ${_timerDisplayFor(_timerTaskId)}'
                                        : (hasOngoing ? 'Ongoing •' : 'Ongoing'),
                                    _activeTab == AppTab.ongoing,
                                    p,
                                    () => setState(() => _activeTab = AppTab.ongoing),
                                  ),
                                ],
                              ),
                            ),
                            Spacer(),
                            if (_activeTab == AppTab.tasks)
                              IconButton(
                                icon: Icon(
                                  Icons.search,
                                  size: 22,
                                  color: (_showSearch ||
                                          _searchCtrl.text.isNotEmpty ||
                                          _sortOrder != SortOrder.manual)
                                      ? p.primary
                                      : p.onSurfaceVariant,
                                ),
                                tooltip: 'Search & sort',
                                visualDensity: VisualDensity.compact,
                                onPressed: () => setState(() => _showSearch = !_showSearch),
                              ),
                          ],
                        ),
                      ),
                      SizedBox(height: 8),

                      // Body
                      Expanded(
                        child: _activeTab == AppTab.ongoing
                            ? OngoingNotepadView(
                                task: ongoingTask,
                                dataDir: _dataDir,
                                palette: p,
                                fontScale: _settings.fontScale,
                                customTags: _settings.customTags,
                                time: _time,
                                noteController: _noteCtrl,
                                subtaskController: _subtaskCtrl,
                                linkUrlController: _linkUrlCtrl,
                                linkTitleController: _linkTitleCtrl,
                                showAddLink: _showAddLink,
                                linkError: _linkError,
                                isSaving: _noteDirty,
                                isPreview: _notePreview,
                                onTogglePreview: () => setState(() => _notePreview = !_notePreview),
                                timerDisplay: _timerDisplayFor(ongoingTask?.id),
                                timerRunning:
                                    _timerRunning && _timerTaskId == ongoingTask?.id,
                                timerDone:
                                    _timerDone && _timerTaskId == ongoingTask?.id,
                                timerCountdownSecs: _timerCountdownSecs,
                                onTimerStartPause: () {
                                  if (ongoingTask == null) return;
                                  setState(() {
                                    if (_timerTaskId != ongoingTask.id) {
                                      _timerTaskId = ongoingTask.id;
                                      _timerElapsedSecs = 0.0;
                                      _timerDone = false;
                                    } else if (_timerDone) {
                                      _timerElapsedSecs = 0.0;
                                      _timerDone = false;
                                    }
                                    _timerRunning = !_timerRunning;
                                    _timerLastTick = _timerRunning ? DateTime.now() : null;
                                  });
                                },
                                onTimerReset: () {
                                  if (ongoingTask == null) return;
                                  setState(() {
                                    _timerRunning = false;
                                    _timerLastTick = null;
                                    _timerElapsedSecs = 0.0;
                                    _timerDone = false;
                                    _timerTaskId = ongoingTask.id;
                                  });
                                },
                                onTimerMode: (secs) {
                                  if (ongoingTask == null) return;
                                  setState(() {
                                    _timerCountdownSecs = secs;
                                    _timerRunning = false;
                                    _timerLastTick = null;
                                    _timerElapsedSecs = 0.0;
                                    _timerDone = false;
                                    _timerTaskId = ongoingTask.id;
                                  });
                                },
                                onBack: () {
                                  _flushNoteSave();
                                  setState(() => _activeTab = AppTab.tasks);
                                },
                                onToggleTask: () {
                                  if (ongoingTask != null) _toggleTask(ongoingTask);
                                },
                                onEditTask: () {
                                  if (ongoingTask != null) _showEditSheet(ongoingTask);
                                },
                                onDeleteTask: () {
                                  if (ongoingTask != null) _deleteTask(ongoingTask);
                                },
                                onSnooze: (mins) {
                                  if (ongoingTask == null) return;
                                  setState(() {
                                    ongoingTask.dueAt = formatDueDate(
                                      DateTime.now().add(Duration(minutes: mins)),
                                    );
                                    ongoingTask.notified = false;
                                    ongoingTask.updatedAt = nowEpochMs();
                                  });
                                  _persistTasks();
                                },
                                onPickImage: () async {
                                  if (ongoingTask == null) return;
                                  final picked = await NativeBridge.pickImage(ongoingTask.id);
                                  if (picked != null) {
                                    setState(() {
                                      ongoingTask.images.add(TaskImage(
                                        id: nextId(),
                                        name: picked.name,
                                        file: picked.file,
                                      ));
                                      ongoingTask.updatedAt = nowEpochMs();
                                    });
                                    _persistTasks();
                                    _showSnack('Image attached');
                                  }
                                },
                                onOpenImage: (img) => NativeBridge.openFile(
                                  '$_dataDir/attachments/${img.file}',
                                ),
                                onRemoveImage: (img) {
                                  if (ongoingTask == null) return;
                                  setState(() {
                                    ongoingTask.images.remove(img);
                                    ongoingTask.updatedAt = nowEpochMs();
                                  });
                                  try {
                                    File('$_dataDir/attachments/${img.file}').deleteSync();
                                  } catch (_) {}
                                  _persistTasks();
                                  _showSnack('Image removed');
                                },
                                onToggleAddLink: () => setState(() {
                                  _showAddLink = !_showAddLink;
                                  _linkError = null;
                                }),
                                onSubmitLink: () {
                                  if (ongoingTask == null) return;
                                  final url = normalizeUrl(_linkUrlCtrl.text);
                                  if (url == null) {
                                    setState(() => _linkError = 'Enter a valid URL');
                                    return;
                                  }
                                  setState(() {
                                    ongoingTask.links.add(TaskLink(
                                      id: nextId(),
                                      url: url,
                                      title: _linkTitleCtrl.text.trim(),
                                    ));
                                    ongoingTask.updatedAt = nowEpochMs();
                                    _linkUrlCtrl.clear();
                                    _linkTitleCtrl.clear();
                                    _linkError = null;
                                    _showAddLink = false;
                                  });
                                  _persistTasks();
                                  _showSnack('Link embedded');
                                },
                                onRemoveLink: (link) {
                                  if (ongoingTask == null) return;
                                  setState(() {
                                    ongoingTask.links.remove(link);
                                    ongoingTask.updatedAt = nowEpochMs();
                                  });
                                  _persistTasks();
                                  _showSnack('Link removed');
                                },
                                onOpenUrl: (url) => NativeBridge.openUrl(url),
                                onCopyUrl: (url) {
                                  Clipboard.setData(ClipboardData(text: url));
                                  _showSnack('Link copied');
                                },
                                onNoteChanged: _onNoteChanged,
                                onAddSubtask: () {
                                  if (ongoingTask == null) return;
                                  final txt = _subtaskCtrl.text.trim();
                                  if (txt.isEmpty) return;
                                  setState(() {
                                    ongoingTask.subtasks.add(Subtask(
                                      id: nextId(),
                                      text: txt,
                                      completed: false,
                                    ));
                                    ongoingTask.updatedAt = nowEpochMs();
                                    _subtaskCtrl.clear();
                                  });
                                  _persistTasks();
                                },
                                onToggleSubtask: (sub, val) {
                                  if (ongoingTask == null) return;
                                  setState(() {
                                    sub.completed = val;
                                    ongoingTask.updatedAt = nowEpochMs();
                                  });
                                  _persistTasks();
                                },
                                onDeleteSubtask: (sub) {
                                  if (ongoingTask == null) return;
                                  setState(() {
                                    ongoingTask.subtasks.remove(sub);
                                    ongoingTask.updatedAt = nowEpochMs();
                                  });
                                  _persistTasks();
                                },
                              )
                            : _buildTasksTab(p, now, total, active, completed),
                      ),
                    ],
                  )),
          ),
        ),
        ),
      ),
    );
  }

  Widget _tabButton(String label, bool selected, M3Palette p, VoidCallback onTap) {
    return GestureDetector(
      onTap: onTap,
      child: Container(
        padding: EdgeInsets.symmetric(horizontal: 16, vertical: 7),
        decoration: BoxDecoration(
          color: selected ? p.surfaceContainerLowest : Colors.transparent,
          borderRadius: BorderRadius.circular(11),
          border: selected ? Border.all(color: p.outlineVariant) : null,
        ),
        child: Text(
          label,
          style: TextStyle(
            fontSize: 12.5,
            fontWeight: FontWeight.w600,
            color: selected ? p.onSurface : p.onSurfaceVariant,
          ),
        ),
      ),
    );
  }

  Widget _buildTasksTab(
    M3Palette p,
    DateTime now,
    int total,
    int active,
    int completed,
  ) {
    final visible = _visibleTasks();

    return Column(
      children: [
        // Search + Sort row (shown only when Search icon is opened)
        if (_showSearch) ...[
          Padding(
            padding: EdgeInsets.fromLTRB(16, 2, 16, 0),
            child: Row(
              children: [
                Expanded(
                  child: Container(
                    padding: EdgeInsets.symmetric(horizontal: 10, vertical: 6),
                    decoration: BoxDecoration(
                      color: p.surfaceContainerLowest,
                      borderRadius: BorderRadius.circular(12),
                      border: Border.all(color: p.outlineVariant),
                    ),
                    child: Row(
                      children: [
                        Icon(Icons.search, size: 17, color: p.muted),
                        SizedBox(width: 6),
                        Expanded(
                          child: TextField(
                            controller: _searchCtrl,
                            autofocus: true,
                            style: TextStyle(fontSize: 13, color: p.onSurface),
                            decoration: InputDecoration(
                              border: InputBorder.none,
                              isCollapsed: true,
                              hintText: 'Search tasks...',
                              hintStyle: TextStyle(color: p.muted, fontSize: 13),
                            ),
                          ),
                        ),
                        if (_searchCtrl.text.isNotEmpty)
                          GestureDetector(
                            onTap: () => _searchCtrl.clear(),
                            child: Icon(Icons.close, size: 16, color: p.muted),
                          ),
                      ],
                    ),
                  ),
                ),
                SizedBox(width: 8),
                Container(
                  padding: EdgeInsets.symmetric(horizontal: 10),
                  decoration: BoxDecoration(
                    color: p.surfaceContainerLowest,
                    borderRadius: BorderRadius.circular(12),
                    border: Border.all(color: p.outlineVariant),
                  ),
                  child: DropdownButtonHideUnderline(
                    child: DropdownButton<SortOrder>(
                      value: _sortOrder,
                      dropdownColor: p.surfaceContainerLow,
                      isDense: true,
                      style: TextStyle(
                        fontSize: 12,
                        fontWeight: FontWeight.w600,
                        color: p.onSurface,
                      ),
                      items: SortOrder.values
                          .map((o) => DropdownMenuItem(value: o, child: Text(o.label)))
                          .toList(),
                      onChanged: (v) {
                        if (v != null) setState(() => _sortOrder = v);
                      },
                    ),
                  ),
                ),
              ],
            ),
          ),
          SizedBox(height: 8),
        ],

        // Strictly single-line horizontally scrollable Filter bar + Custom Tag chips
        SingleChildScrollView(
          scrollDirection: Axis.horizontal,
          padding: EdgeInsets.symmetric(horizontal: 16),
          child: Row(
            crossAxisAlignment: CrossAxisAlignment.center,
            children: [
              Container(
                padding: EdgeInsets.all(2),
                decoration: BoxDecoration(
                  color: p.surfaceContainerLow,
                  borderRadius: BorderRadius.circular(12),
                ),
                child: Row(
                  mainAxisSize: MainAxisSize.min,
                  children: [
                    _segBtn('All $total', _filter == TaskFilter.all, p,
                        () => setState(() => _filter = TaskFilter.all)),
                    _segBtn('Active $active', _filter == TaskFilter.active, p,
                        () => setState(() => _filter = TaskFilter.active)),
                    _segBtn('Done $completed', _filter == TaskFilter.completed, p,
                        () => setState(() => _filter = TaskFilter.completed)),
                  ],
                ),
              ),
              if (_settings.customTags.isNotEmpty) ...[
                SizedBox(width: 6),
                Container(width: 1, height: 16, color: p.outlineVariant),
                SizedBox(width: 6),
                _choiceChip(
                  'All tags',
                  _tagFilter == null,
                  p.primaryContainer,
                  p.onPrimaryContainer,
                  p,
                  () => setState(() => _tagFilter = null),
                ),
                for (final tag in _settings.customTags) ...[
                  SizedBox(width: 5),
                  _choiceChip(
                    tag.name,
                    _tagFilter?.toLowerCase() == tag.name.toLowerCase(),
                    p.tagColorsByIndex(tag.colorIndex)[0],
                    p.tagColorsByIndex(tag.colorIndex)[1],
                    p,
                    () => setState(() {
                      _tagFilter = _tagFilter?.toLowerCase() == tag.name.toLowerCase()
                          ? null
                          : tag.name;
                    }),
                  ),
                ],
              ],
              if (completed > 0) ...[
                SizedBox(width: 6),
                GestureDetector(
                  onTap: _clearCompleted,
                  child: Padding(
                    padding: EdgeInsets.symmetric(horizontal: 6, vertical: 4),
                    child: Text(
                      'Clear done',
                      style: TextStyle(
                        fontSize: 11.5,
                        fontWeight: FontWeight.w600,
                        color: p.error,
                      ),
                    ),
                  ),
                ),
              ],
            ],
          ),
        ),
        SizedBox(height: 8),

        // Task list
        Expanded(
          child: visible.isEmpty
              ? Center(
                  child: Column(
                    mainAxisSize: MainAxisSize.min,
                    children: [
                      AnimatedCatBadge(
                        mood: (_filter == TaskFilter.completed ||
                                (_filter == TaskFilter.active && total > 0))
                            ? CatMood.happy
                            : CatMood.sleep,
                        palette: p,
                        size: 62,
                        time: _time,
                      ),
                      SizedBox(height: 12),
                      Text(
                        _searchCtrl.text.trim().isNotEmpty
                            ? 'No matching tasks'
                            : (_filter == TaskFilter.active && total > 0
                                ? 'All tasks done!'
                                : (_filter == TaskFilter.completed
                                    ? 'No happy cats yet'
                                    : 'No tasks yet')),
                        style: TextStyle(
                          fontSize: 15,
                          fontWeight: FontWeight.w600,
                          color: p.onSurface,
                        ),
                      ),
                      SizedBox(height: 4),
                      Text(
                        'Double-tap a task to open its Ongoing notepad.',
                        style: TextStyle(fontSize: 12, color: p.muted),
                      ),
                    ],
                  ),
                )
              : (_sortOrder == SortOrder.manual &&
                      _filter == TaskFilter.all &&
                      _tagFilter == null &&
                      _searchCtrl.text.trim().isEmpty
                  ? ReorderableListView.builder(
                      padding: EdgeInsets.fromLTRB(16, 2, 16, 86),
                      itemCount: visible.length,
                      onReorder: (oldIdx, newIdx) {
                        setState(() {
                          if (newIdx > oldIdx) newIdx -= 1;
                          final item = _tasks.removeAt(oldIdx);
                          _tasks.insert(newIdx, item);
                        });
                        _persistTasks();
                      },
                      itemBuilder: (ctx, i) => _buildTaskCard(
                        visible[i],
                        p,
                        now,
                        key: ValueKey(visible[i].id),
                      ),
                    )
                  : ListView.builder(
                      padding: EdgeInsets.fromLTRB(16, 2, 16, 86),
                      itemCount: visible.length,
                      itemBuilder: (ctx, i) => _buildTaskCard(
                        visible[i],
                        p,
                        now,
                        key: ValueKey(visible[i].id),
                      ),
                    )),
        ),
      ],
    );
  }

  Widget _segBtn(String label, bool selected, M3Palette p, VoidCallback onTap) {
    return GestureDetector(
      onTap: onTap,
      child: Container(
        padding: EdgeInsets.symmetric(horizontal: 9, vertical: 5),
        decoration: BoxDecoration(
          color: selected ? p.surfaceContainerLowest : Colors.transparent,
          borderRadius: BorderRadius.circular(10),
          border: selected ? Border.all(color: p.outlineVariant) : null,
        ),
        child: Text(
          label,
          style: TextStyle(
            fontSize: 11.5,
            fontWeight: FontWeight.w600,
            color: selected ? p.onSurface : p.onSurfaceVariant,
          ),
        ),
      ),
    );
  }

  Widget _buildTaskCard(Task task, M3Palette p, DateTime now, {required Key key}) {
    final overdue = task.isOverdue(now);
    final mood = task.completed
        ? CatMood.happy
        : (overdue || task.priority == Priority.high ? CatMood.hurry : CatMood.sleep);
    final notePreview = task.notes
        .split('\n')
        .map((l) => l.trim())
        .firstWhere((l) => l.isNotEmpty, orElse: () => '');
    final expanded = _expandedSubtasks.contains(task.id);
    final padV = _settings.compactMode ? 7.0 : 11.0;

    return GestureDetector(
      key: key,
      onDoubleTap: () => _openOngoing(task),
      child: Container(
        margin: EdgeInsets.only(bottom: _settings.compactMode ? 5 : 8),
        padding: EdgeInsets.symmetric(horizontal: 11, vertical: padV),
        decoration: BoxDecoration(
          color: task.completed ? p.surfaceContainerLow : p.surfaceContainerLowest,
          borderRadius: BorderRadius.circular(15),
          border: Border.all(
            color: overdue ? p.error : p.outlineVariant,
            width: overdue ? 1.2 : 1.0,
          ),
        ),
        child: Column(
          children: [
            Row(
              crossAxisAlignment: CrossAxisAlignment.center,
              children: [
                CatStatusButton(
                  mood: mood,
                  palette: p,
                  size: _settings.compactMode ? 30 : 36,
                  time: _time,
                  onTap: () => _toggleTask(task),
                ),
                SizedBox(width: 10),
                Expanded(
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    mainAxisSize: MainAxisSize.min,
                    children: [
                      Text(
                        task.text,
                        style: TextStyle(
                          fontSize: 14.0 * _settings.fontScale,
                          fontWeight: FontWeight.w500,
                          color: task.completed ? p.muted : p.onSurface,
                          decoration: task.completed
                              ? TextDecoration.lineThrough
                              : TextDecoration.none,
                        ),
                      ),
                      if (notePreview.isNotEmpty)
                        Padding(
                          padding: EdgeInsets.only(top: 2),
                          child: Text(
                            notePreview,
                            maxLines: 1,
                            overflow: TextOverflow.ellipsis,
                            style: TextStyle(
                              fontSize: 11.8 * _settings.fontScale,
                              color: p.onSurfaceVariant,
                            ),
                          ),
                        ),
                      if (task.dueAt != null ||
                          task.priority == Priority.high ||
                          task.hasTag ||
                          task.recurrence != Recurrence.none ||
                          task.subtasks.isNotEmpty ||
                          task.images.isNotEmpty ||
                          task.links.isNotEmpty)
                        Padding(
                          padding: EdgeInsets.only(top: 5),
                          child: Wrap(
                            spacing: 5,
                            runSpacing: 3,
                            children: [
                              if (task.dueAt != null && task.dueAt!.isNotEmpty)
                                _miniPill(
                                  overdue
                                      ? 'Overdue · ${formatFriendlyDue(task.dueAt!, now)}'
                                      : formatFriendlyDue(task.dueAt!, now),
                                  task.completed
                                      ? p.surfaceContainer
                                      : (overdue ? p.errorContainer : p.primaryContainer),
                                  task.completed
                                      ? p.muted
                                      : (overdue ? p.onErrorContainer : p.onPrimaryContainer),
                                ),
                              if (!task.completed && task.priority == Priority.high)
                                _miniPill('High', p.errorContainer, p.onErrorContainer),
                              if (task.hasTag)
                                _miniPill(
                                  task.category,
                                  p.tagColorsForName(task.category, _settings.customTags)[0],
                                  p.tagColorsForName(task.category, _settings.customTags)[1],
                                ),
                              if (task.recurrence != Recurrence.none)
                                _miniPill(
                                  task.recurrence.shortLabel,
                                  p.surfaceContainer,
                                  p.onSurfaceVariant,
                                ),
                              if (task.subtasks.isNotEmpty)
                                _miniPill(
                                  '${task.subtasksDone}/${task.subtasks.length}',
                                  task.subtasksDone == task.subtasks.length
                                      ? p.successContainer
                                      : p.surfaceContainer,
                                  task.subtasksDone == task.subtasks.length
                                      ? p.success
                                      : p.onSurfaceVariant,
                                ),
                              if (task.images.isNotEmpty)
                                _miniPill(
                                  '${task.images.length} img',
                                  p.surfaceContainer,
                                  p.onSurfaceVariant,
                                ),
                              if (task.links.isNotEmpty)
                                _miniPill(
                                  '${task.links.length} link${task.links.length == 1 ? '' : 's'}',
                                  p.primaryContainer,
                                  p.onPrimaryContainer,
                                ),
                            ],
                          ),
                        ),
                    ],
                  ),
                ),
                IconButton(
                  icon: Icon(Icons.article_outlined, size: 19, color: p.onSurfaceVariant),
                  tooltip: 'Open in Ongoing',
                  visualDensity: VisualDensity.compact,
                  onPressed: () => _openOngoing(task),
                ),
                IconButton(
                  icon: Icon(Icons.edit_outlined, size: 18, color: p.muted),
                  tooltip: 'Edit',
                  visualDensity: VisualDensity.compact,
                  onPressed: () => _showEditSheet(task),
                ),
              ],
            ),
            if (expanded) ...[
              SizedBox(height: 6),
              for (final sub in task.subtasks)
                Row(
                  children: [
                    Checkbox(
                      value: sub.completed,
                      activeColor: p.primary,
                      visualDensity: VisualDensity.compact,
                      onChanged: (v) {
                        setState(() => sub.completed = v == true);
                        _persistTasks();
                      },
                    ),
                    Expanded(
                      child: Text(
                        sub.text,
                        style: TextStyle(
                          fontSize: 12.5,
                          color: sub.completed ? p.muted : p.onSurface,
                          decoration: sub.completed
                              ? TextDecoration.lineThrough
                              : TextDecoration.none,
                        ),
                      ),
                    ),
                  ],
                ),
            ],
          ],
        ),
      ),
    );
  }

  Widget _miniPill(String text, Color bg, Color fg) {
    return Container(
      padding: EdgeInsets.symmetric(horizontal: 7, vertical: 2),
      decoration: BoxDecoration(
        color: bg,
        borderRadius: BorderRadius.circular(8),
      ),
      child: Text(
        text,
        style: TextStyle(fontSize: 10.5, fontWeight: FontWeight.w600, color: fg),
      ),
    );
  }
}
