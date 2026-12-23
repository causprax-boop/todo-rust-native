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
  final _searchCtrl = TextEditingController();

  // Ongoing notepad controllers
  final _noteCtrl = TextEditingController();
  final _subtaskCtrl = TextEditingController();
  final _linkUrlCtrl = TextEditingController();
  final _linkTitleCtrl = TextEditingController();
  bool _showAddLink = false;
  String? _linkError;
  Timer? _noteSaveTimer;
  bool _noteDirty = false;

  // Animation clock (~12 fps like desktop — super light battery!)
  Timer? _animTimer;
  double _time = 0.0;

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance?.addObserver(this);
    _composerCtrl.addListener(() => setState(() {}));
    _searchCtrl.addListener(() => setState(() {}));
    _animTimer = Timer.periodic(Duration(milliseconds: 90), (_) {
      if (mounted) {
        setState(() => _time += 0.09);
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
    _composerCtrl.dispose();
    _searchCtrl.dispose();
    _noteCtrl.dispose();
    _subtaskCtrl.dispose();
    _linkUrlCtrl.dispose();
    _linkTitleCtrl.dispose();
    super.dispose();
  }

  Future<void> _initData() async {
    final dir = await NativeBridge.getDataDir();
    final tasks = dir.isNotEmpty ? await loadTasksFile(dir) : <Task>[];
    final settings = dir.isNotEmpty ? await loadSettingsFile(dir) : UiSettings();
    if (!mounted) return;
    setState(() {
      _dataDir = dir;
      _tasks = tasks;
      _settings = settings;
      _loaded = true;
    });
  }

  Future<void> _persistTasks() async {
    if (_dataDir.isEmpty) return;
    await saveTasksFile(_dataDir, _tasks);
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
      _expandedSubtasks.remove(task.id);
      if (_ongoingTaskId == task.id) {
        _ongoingTaskId = null;
        if (_activeTab == AppTab.ongoing) _activeTab = AppTab.tasks;
      }
    });
    _persistTasks();
    _showSnack(
      'Task deleted',
      actionLabel: 'Undo',
      onAction: () {
        setState(() {
          final at = idx.clamp(0, _tasks.length);
          _tasks.insert(at, removed);
        });
        _persistTasks();
      },
    );
  }

  void _clearCompleted() {
    final count = _tasks.where((t) => t.completed).length;
    if (count == 0) return;
    setState(() {
      _tasks.removeWhere((t) => t.completed);
      if (_ongoingTaskId != null && !_tasks.any((t) => t.id == _ongoingTaskId)) {
        _ongoingTaskId = null;
        if (_activeTab == AppTab.ongoing) _activeTab = AppTab.tasks;
      }
    });
    _persistTasks();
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

  Future<void> _showSettingsSheet() async {
    final navCtx = _navKey.currentContext;
    if (navCtx == null) return;
    final tagCtrl = TextEditingController();
    var newTagColor = 4;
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
          final pal = M3Palette.fromConfig(_settings.darkMode, _settings.accent);
          return Padding(
            padding: EdgeInsets.fromLTRB(
              18,
              16,
              18,
              MediaQuery.of(ctx).viewInsets.bottom + 20,
            ),
            child: SingleChildScrollView(
              child: Column(
                mainAxisSize: MainAxisSize.min,
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  Text(
                    'Settings',
                    style: TextStyle(
                      fontSize: 17,
                      fontWeight: FontWeight.w700,
                      color: pal.onSurface,
                    ),
                  ),
                  SwitchListTile(
                    contentPadding: EdgeInsets.zero,
                    title: Text('Dark mode', style: TextStyle(color: pal.onSurface)),
                    value: _settings.darkMode,
                    activeColor: pal.primary,
                    onChanged: (v) {
                      setState(() => _settings.darkMode = v);
                      setSheet(() {});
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
                      setSheet(() {});
                      _persistSettings();
                    },
                  ),
                  Text('Accent color', style: TextStyle(color: pal.onSurfaceVariant, fontSize: 12.5)),
                  SizedBox(height: 8),
                  Row(
                    children: AccentColor.values.map((ac) {
                      final selected = _settings.accent == ac;
                      return GestureDetector(
                        onTap: () {
                          setState(() => _settings.accent = ac);
                          setSheet(() {});
                          _persistSettings();
                        },
                        child: Container(
                          width: 30,
                          height: 30,
                          margin: EdgeInsets.only(right: 10),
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
                  SizedBox(height: 12),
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
                      setSheet(() {});
                      _persistSettings();
                    },
                  ),
                  SizedBox(height: 6),
                  Text('Custom tags', style: TextStyle(color: pal.onSurfaceVariant, fontSize: 12.5)),
                  SizedBox(height: 6),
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
                          setSheet(() {});
                          _persistSettings();
                        },
                      );
                    }).toList(),
                  ),
                  SizedBox(height: 8),
                  Row(
                    children: [
                      Expanded(
                        child: TextField(
                          controller: tagCtrl,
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
                          final name = tagCtrl.text.trim();
                          if (name.isNotEmpty &&
                              !_settings.customTags.any((t) => t.name.toLowerCase() == name.toLowerCase())) {
                            setState(() {
                              _settings.customTags.add(
                                CustomTag(name: name, colorIndex: newTagColor % 6),
                              );
                              newTagColor++;
                              tagCtrl.clear();
                            });
                            setSheet(() {});
                            _persistSettings();
                          }
                        },
                        child: Text('Add'),
                      ),
                    ],
                  ),
                  SizedBox(height: 16),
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
                              Navigator.pop(ctx);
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
                  Center(
                    child: Text(
                      'Tasks Mobile v0.8.0 · Sync-compatible with Desktop JSON',
                      style: TextStyle(fontSize: 11, color: pal.muted),
                    ),
                  ),
                ],
              ),
            ),
          );
        },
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
        builder: (ctx) => Scaffold(
          backgroundColor: p.surface,
          floatingActionButton: (_loaded && _activeTab == AppTab.tasks)
              ? FloatingActionButton(
                  backgroundColor: p.primary,
                  foregroundColor: p.onPrimary,
                  tooltip: 'Add task',
                  onPressed: _showAddTaskSheet,
                  child: Icon(Icons.add, size: 28),
                )
              : null,
          body: SafeArea(
            child: !_loaded
                ? Center(child: CircularProgressIndicator(color: p.primary))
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
                              onPressed: _showSettingsSheet,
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

                      // Workspace Tabs: Tasks | Ongoing
                      Padding(
                        padding: EdgeInsets.symmetric(horizontal: 16),
                        child: Align(
                          alignment: Alignment.centerLeft,
                          child: Container(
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
                                  hasOngoing ? 'Ongoing •' : 'Ongoing',
                                  _activeTab == AppTab.ongoing,
                                  p,
                                  () => setState(() => _activeTab = AppTab.ongoing),
                                ),
                              ],
                            ),
                          ),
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
                                  setState(() => ongoingTask.images.remove(img));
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
                                  setState(() => ongoingTask.links.remove(link));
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
                                    _subtaskCtrl.clear();
                                  });
                                  _persistTasks();
                                },
                                onToggleSubtask: (sub, val) {
                                  setState(() => sub.completed = val);
                                  _persistTasks();
                                },
                                onDeleteSubtask: (sub) {
                                  if (ongoingTask == null) return;
                                  setState(() => ongoingTask.subtasks.remove(sub));
                                  _persistTasks();
                                },
                              )
                            : _buildTasksTab(p, now, total, active, completed),
                      ),
                    ],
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
        // Search + Sort row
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

        // Single-line wrapping Filter bar + Custom Tag chips
        Padding(
          padding: EdgeInsets.symmetric(horizontal: 16),
          child: Align(
            alignment: Alignment.centerLeft,
            child: Wrap(
              spacing: 5,
              runSpacing: 5,
              crossAxisAlignment: WrapCrossAlignment.center,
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
                  Container(width: 1, height: 16, color: p.outlineVariant),
                  _choiceChip(
                    'All tags',
                    _tagFilter == null,
                    p.primaryContainer,
                    p.onPrimaryContainer,
                    p,
                    () => setState(() => _tagFilter = null),
                  ),
                  for (final tag in _settings.customTags)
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
                if (completed > 0)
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
            ),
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
