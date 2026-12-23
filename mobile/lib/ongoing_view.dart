import 'dart:io';
import 'package:flutter/material.dart';
import 'cat_icons.dart';
import 'model.dart';
import 'theme.dart';

class OngoingNotepadView extends StatelessWidget {
  final Task? task;
  final String dataDir;
  final M3Palette palette;
  final double fontScale;
  final List<CustomTag> customTags;
  final double time;
  final TextEditingController noteController;
  final TextEditingController subtaskController;
  final TextEditingController linkUrlController;
  final TextEditingController linkTitleController;
  final bool showAddLink;
  final String? linkError;
  final bool isSaving;
  final VoidCallback onBack;
  final VoidCallback onToggleTask;
  final VoidCallback onEditTask;
  final VoidCallback onDeleteTask;
  final ValueChanged<int> onSnooze;
  final VoidCallback onPickImage;
  final ValueChanged<TaskImage> onOpenImage;
  final ValueChanged<TaskImage> onRemoveImage;
  final VoidCallback onToggleAddLink;
  final VoidCallback onSubmitLink;
  final ValueChanged<TaskLink> onRemoveLink;
  final ValueChanged<String> onOpenUrl;
  final ValueChanged<String> onCopyUrl;
  final VoidCallback onNoteChanged;
  final VoidCallback onAddSubtask;
  final Function(Subtask, bool) onToggleSubtask;
  final ValueChanged<Subtask> onDeleteSubtask;

  const OngoingNotepadView({
    Key? key,
    required this.task,
    required this.dataDir,
    required this.palette,
    required this.fontScale,
    required this.customTags,
    required this.time,
    required this.noteController,
    required this.subtaskController,
    required this.linkUrlController,
    required this.linkTitleController,
    required this.showAddLink,
    required this.linkError,
    required this.isSaving,
    required this.onBack,
    required this.onToggleTask,
    required this.onEditTask,
    required this.onDeleteTask,
    required this.onSnooze,
    required this.onPickImage,
    required this.onOpenImage,
    required this.onRemoveImage,
    required this.onToggleAddLink,
    required this.onSubmitLink,
    required this.onRemoveLink,
    required this.onOpenUrl,
    required this.onCopyUrl,
    required this.onNoteChanged,
    required this.onAddSubtask,
    required this.onToggleSubtask,
    required this.onDeleteSubtask,
  }) : super(key: key);

  @override
  Widget build(BuildContext context) {
    final p = palette;
    final t = task;
    if (t == null) {
      return Center(
        child: Container(
          margin: EdgeInsets.all(20),
          padding: EdgeInsets.all(28),
          decoration: BoxDecoration(
            color: p.surfaceContainerLowest,
            borderRadius: BorderRadius.circular(18),
            border: Border.all(color: p.outlineVariant),
          ),
          child: Column(
            mainAxisSize: MainAxisSize.min,
            children: [
              Container(
                width: 68,
                height: 68,
                decoration: BoxDecoration(
                  shape: BoxShape.circle,
                  color: p.primaryContainer,
                ),
                child: AnimatedCatBadge(
                  mood: CatMood.sleep,
                  palette: p,
                  size: 68,
                  time: time,
                ),
              ),
              SizedBox(height: 14),
              Text(
                'No ongoing task selected',
                style: TextStyle(
                  fontSize: 16,
                  fontWeight: FontWeight.w600,
                  color: p.onSurface,
                ),
              ),
              SizedBox(height: 6),
              Text(
                'Double-tap any task in the Tasks tab to open its notepad here.',
                textAlign: TextAlign.center,
                style: TextStyle(fontSize: 13, color: p.muted),
              ),
              SizedBox(height: 16),
              ElevatedButton(
                onPressed: onBack,
                style: ElevatedButton.styleFrom(
                  primary: p.primary,
                  onPrimary: p.onPrimary,
                  shape: RoundedRectangleBorder(
                    borderRadius: BorderRadius.circular(14),
                  ),
                ),
                child: Text('Go to Tasks'),
              ),
            ],
          ),
        ),
      );
    }

    final now = DateTime.now();
    final overdue = t.isOverdue(now);
    final mood = t.completed
        ? CatMood.happy
        : (overdue || t.priority == Priority.high ? CatMood.hurry : CatMood.sleep);

    final savedLower = t.links.map((l) => l.url.toLowerCase()).toSet();
    final autoUrls = extractUrlsFromText(noteController.text)
        .where((u) => !savedLower.contains(u.toLowerCase()))
        .toList();
    final words = noteController.text.trim().isEmpty
        ? 0
        : noteController.text.trim().split(RegExp(r'\s+')).length;

    String statusLabel;
    Color statusBg, statusFg;
    if (t.completed) {
      statusLabel = 'Done';
      statusBg = p.successContainer;
      statusFg = p.success;
    } else if (overdue) {
      statusLabel = 'Overdue';
      statusBg = p.errorContainer;
      statusFg = p.onErrorContainer;
    } else if (t.priority == Priority.high) {
      statusLabel = 'High priority';
      statusBg = p.errorContainer;
      statusFg = p.onErrorContainer;
    } else {
      statusLabel = 'Ongoing';
      statusBg = p.primaryContainer;
      statusFg = p.onPrimaryContainer;
    }

    return ListView(
      padding: EdgeInsets.fromLTRB(16, 4, 16, 90),
      children: [
        Container(
          padding: EdgeInsets.all(16),
          decoration: BoxDecoration(
            color: p.surfaceContainerLowest,
            borderRadius: BorderRadius.circular(18),
            border: Border.all(
              color: overdue ? p.error : p.outlineVariant,
              width: overdue ? 1.3 : 1.0,
            ),
          ),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              // Top action strip
              Row(
                children: [
                  _tinyPillButton(
                    label: '← Back',
                    bg: p.surfaceContainerLow,
                    fg: p.onSurfaceVariant,
                    border: p.outlineVariant,
                    onTap: onBack,
                  ),
                  SizedBox(width: 6),
                  _statusPill(statusLabel, statusBg, statusFg),
                  Spacer(),
                  IconButton(
                    icon: Icon(Icons.edit_outlined, size: 20, color: p.onSurfaceVariant),
                    tooltip: 'Edit task details',
                    onPressed: onEditTask,
                    visualDensity: VisualDensity.compact,
                  ),
                  IconButton(
                    icon: Icon(Icons.delete_outline, size: 20, color: p.error),
                    tooltip: 'Delete task',
                    onPressed: onDeleteTask,
                    visualDensity: VisualDensity.compact,
                  ),
                ],
              ),
              SizedBox(height: 10),

              // Hero row
              Row(
                crossAxisAlignment: CrossAxisAlignment.center,
                children: [
                  CatStatusButton(
                    mood: mood,
                    palette: p,
                    size: 46,
                    time: time,
                    onTap: onToggleTask,
                  ),
                  SizedBox(width: 12),
                  Expanded(
                    child: Column(
                      crossAxisAlignment: CrossAxisAlignment.start,
                      children: [
                        Text(
                          t.text,
                          style: TextStyle(
                            fontSize: 17.5 * fontScale,
                            fontWeight: FontWeight.w700,
                            color: t.completed ? p.muted : p.onSurface,
                            decoration: t.completed
                                ? TextDecoration.lineThrough
                                : TextDecoration.none,
                          ),
                        ),
                        if (t.dueAt != null || t.hasTag || t.recurrence != Recurrence.none)
                          Padding(
                            padding: EdgeInsets.only(top: 5),
                            child: Wrap(
                              spacing: 5,
                              runSpacing: 4,
                              children: [
                                if (t.dueAt != null && t.dueAt!.isNotEmpty)
                                  _statusPill(
                                    overdue
                                        ? 'Overdue · ${formatFriendlyDue(t.dueAt!, now)}'
                                        : formatFriendlyDue(t.dueAt!, now),
                                    t.completed
                                        ? p.surfaceContainer
                                        : (overdue ? p.errorContainer : p.primaryContainer),
                                    t.completed
                                        ? p.muted
                                        : (overdue ? p.onErrorContainer : p.onPrimaryContainer),
                                  ),
                                if (t.hasTag)
                                  _statusPill(
                                    t.category,
                                    p.tagColorsForName(t.category, customTags)[0],
                                    p.tagColorsForName(t.category, customTags)[1],
                                  ),
                                if (t.recurrence != Recurrence.none)
                                  _statusPill(
                                    t.recurrence.shortLabel,
                                    p.surfaceContainer,
                                    p.onSurfaceVariant,
                                  ),
                                if (overdue) ...[
                                  _tinyPillButton(
                                    label: '+15m',
                                    bg: p.surfaceContainerLow,
                                    fg: p.onSurface,
                                    border: p.outlineVariant,
                                    onTap: () => onSnooze(15),
                                  ),
                                  _tinyPillButton(
                                    label: '+1h',
                                    bg: p.surfaceContainerLow,
                                    fg: p.onSurface,
                                    border: p.outlineVariant,
                                    onTap: () => onSnooze(60),
                                  ),
                                ],
                              ],
                            ),
                          ),
                      ],
                    ),
                  ),
                ],
              ),
              SizedBox(height: 14),

              // Notepad toolbar
              Wrap(
                spacing: 6,
                runSpacing: 6,
                crossAxisAlignment: WrapCrossAlignment.center,
                children: [
                  _tinyPillButton(
                    label: '+ Image',
                    bg: p.primaryContainer,
                    fg: p.onPrimaryContainer,
                    onTap: onPickImage,
                  ),
                  _tinyPillButton(
                    label: '+ Link / YouTube',
                    bg: showAddLink ? p.primary : p.primaryContainer,
                    fg: showAddLink ? p.onPrimary : p.onPrimaryContainer,
                    onTap: onToggleAddLink,
                  ),
                  SizedBox(width: 4),
                  Text(
                    isSaving ? 'Saving...' : 'Saved ✓',
                    style: TextStyle(
                      fontSize: 11.5,
                      fontWeight: FontWeight.w600,
                      color: isSaving ? p.primary : p.success,
                    ),
                  ),
                  Text(
                    '· ${words}w',
                    style: TextStyle(fontSize: 11.5, color: p.muted),
                  ),
                ],
              ),

              if (showAddLink) ...[
                SizedBox(height: 8),
                Container(
                  padding: EdgeInsets.all(10),
                  decoration: BoxDecoration(
                    color: p.surfaceContainerLow,
                    borderRadius: BorderRadius.circular(12),
                    border: Border.all(color: p.outlineVariant),
                  ),
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: [
                      Text(
                        'Embed a YouTube or web link',
                        style: TextStyle(
                          fontSize: 12,
                          fontWeight: FontWeight.w600,
                          color: p.onSurfaceVariant,
                        ),
                      ),
                      SizedBox(height: 6),
                      _styledInput(
                        controller: linkUrlController,
                        hint: 'https://youtu.be/... or any link',
                        palette: p,
                      ),
                      SizedBox(height: 6),
                      Row(
                        children: [
                          Expanded(
                            child: _styledInput(
                              controller: linkTitleController,
                              hint: 'Optional label / title',
                              palette: p,
                              onSubmitted: (_) => onSubmitLink(),
                            ),
                          ),
                          SizedBox(width: 6),
                          _tinyPillButton(
                            label: 'Embed',
                            bg: p.primary,
                            fg: p.onPrimary,
                            onTap: onSubmitLink,
                          ),
                          SizedBox(width: 4),
                          _tinyPillButton(
                            label: 'Cancel',
                            bg: p.surfaceContainer,
                            fg: p.onSurfaceVariant,
                            onTap: onToggleAddLink,
                          ),
                        ],
                      ),
                      if (linkError != null) ...[
                        SizedBox(height: 5),
                        Text(
                          linkError!,
                          style: TextStyle(
                            fontSize: 11.5,
                            fontWeight: FontWeight.w600,
                            color: p.error,
                          ),
                        ),
                      ],
                    ],
                  ),
                ),
              ],

              // Multiline notepad area
              SizedBox(height: 10),
              Container(
                padding: EdgeInsets.symmetric(horizontal: 14, vertical: 10),
                decoration: BoxDecoration(
                  color: p.dark ? Color(0xFF181B22) : Color(0xFFFCFCF9),
                  borderRadius: BorderRadius.circular(14),
                  border: Border.all(color: p.outlineVariant),
                ),
                child: TextField(
                  controller: noteController,
                  onChanged: (_) => onNoteChanged(),
                  maxLines: null,
                  minLines: 8,
                  style: TextStyle(
                    fontSize: 14.0 * fontScale,
                    color: p.onSurface,
                    height: 1.45,
                  ),
                  decoration: InputDecoration(
                    border: InputBorder.none,
                    isCollapsed: true,
                    hintText:
                        'Start writing notes, drafts, or ideas...\nTip: Paste any URL or YouTube link here to embed it below.',
                    hintStyle: TextStyle(fontSize: 13.0, color: p.muted),
                  ),
                ),
              ),

              // Embedded Links & YouTube cards
              if (t.links.isNotEmpty || autoUrls.isNotEmpty) ...[
                SizedBox(height: 16),
                Row(
                  children: [
                    Text(
                      'Embedded Links & Videos',
                      style: TextStyle(
                        fontSize: 12.5,
                        fontWeight: FontWeight.w600,
                        color: p.onSurfaceVariant,
                      ),
                    ),
                    SizedBox(width: 6),
                    _statusPill(
                      '${t.links.length + autoUrls.length}',
                      p.primaryContainer,
                      p.onPrimaryContainer,
                    ),
                  ],
                ),
                SizedBox(height: 8),
                ...t.links.map((link) => _buildLinkItem(
                      url: link.url,
                      title: link.title,
                      isSaved: true,
                      onRemove: () => onRemoveLink(link),
                      p: p,
                    )),
                ...autoUrls.map((url) => _buildLinkItem(
                      url: url,
                      title: '',
                      isSaved: false,
                      onRemove: null,
                      p: p,
                    )),
              ],

              // Attached Images gallery
              if (t.images.isNotEmpty) ...[
                SizedBox(height: 16),
                Row(
                  children: [
                    Text(
                      'Images',
                      style: TextStyle(
                        fontSize: 12.5,
                        fontWeight: FontWeight.w600,
                        color: p.onSurfaceVariant,
                      ),
                    ),
                    SizedBox(width: 6),
                    _statusPill(
                      '${t.images.length}',
                      p.surfaceContainer,
                      p.onSurfaceVariant,
                    ),
                  ],
                ),
                SizedBox(height: 8),
                ...t.images.map((img) {
                  final imgFile = File('$dataDir/attachments/${img.file}');
                  return Container(
                    margin: EdgeInsets.only(bottom: 8),
                    padding: EdgeInsets.all(10),
                    decoration: BoxDecoration(
                      color: p.surfaceContainerLow,
                      borderRadius: BorderRadius.circular(14),
                      border: Border.all(color: p.outlineVariant),
                    ),
                    child: Column(
                      crossAxisAlignment: CrossAxisAlignment.start,
                      children: [
                        if (imgFile.existsSync())
                          GestureDetector(
                            onTap: () => onOpenImage(img),
                            child: ClipRRect(
                              borderRadius: BorderRadius.circular(10),
                              child: ConstrainedBox(
                                constraints: BoxConstraints(maxHeight: 260),
                                child: Image.file(
                                  imgFile,
                                  width: double.infinity,
                                  fit: BoxFit.contain,
                                ),
                              ),
                            ),
                          )
                        else
                          Text(
                            'Image file missing: ${img.name}',
                            style: TextStyle(color: p.error, fontSize: 12),
                          ),
                        SizedBox(height: 6),
                        Row(
                          children: [
                            Expanded(
                              child: Text(
                                img.name,
                                overflow: TextOverflow.ellipsis,
                                style: TextStyle(
                                  fontSize: 11.5,
                                  color: p.onSurfaceVariant,
                                ),
                              ),
                            ),
                            _tinyPillButton(
                              label: 'Open',
                              bg: p.surfaceContainerLowest,
                              fg: p.primary,
                              border: p.outlineVariant,
                              onTap: () => onOpenImage(img),
                            ),
                            SizedBox(width: 5),
                            _tinyPillButton(
                              label: 'Remove',
                              bg: p.errorContainer,
                              fg: p.onErrorContainer,
                              onTap: () => onRemoveImage(img),
                            ),
                          ],
                        ),
                      ],
                    ),
                  );
                }),
              ],

              // Subtasks Checklist
              SizedBox(height: 16),
              Row(
                children: [
                  Text(
                    'Checklist',
                    style: TextStyle(
                      fontSize: 12.5,
                      fontWeight: FontWeight.w600,
                      color: p.onSurfaceVariant,
                    ),
                  ),
                  if (t.subtasks.isNotEmpty) ...[
                    SizedBox(width: 6),
                    _statusPill(
                      '${t.subtasksDone}/${t.subtasks.length}',
                      t.subtasksDone == t.subtasks.length
                          ? p.successContainer
                          : p.surfaceContainer,
                      t.subtasksDone == t.subtasks.length
                          ? p.success
                          : p.onSurfaceVariant,
                    ),
                  ],
                ],
              ),
              SizedBox(height: 6),
              ...t.subtasks.map((sub) => Row(
                    children: [
                      Checkbox(
                        value: sub.completed,
                        activeColor: p.primary,
                        onChanged: (v) => onToggleSubtask(sub, v == true),
                        visualDensity: VisualDensity.compact,
                      ),
                      Expanded(
                        child: Text(
                          sub.text,
                          style: TextStyle(
                            fontSize: 13.0 * fontScale,
                            color: sub.completed ? p.muted : p.onSurface,
                            decoration: sub.completed
                                ? TextDecoration.lineThrough
                                : TextDecoration.none,
                          ),
                        ),
                      ),
                      IconButton(
                        icon: Icon(Icons.close, size: 16, color: p.muted),
                        onPressed: () => onDeleteSubtask(sub),
                        visualDensity: VisualDensity.compact,
                      ),
                    ],
                  )),
              SizedBox(height: 4),
              Row(
                children: [
                  Expanded(
                    child: _styledInput(
                      controller: subtaskController,
                      hint: 'Add a subtask step...',
                      palette: p,
                      onSubmitted: (_) => onAddSubtask(),
                    ),
                  ),
                  SizedBox(width: 6),
                  _tinyPillButton(
                    label: 'Add',
                    bg: p.primaryContainer,
                    fg: p.onPrimaryContainer,
                    onTap: onAddSubtask,
                  ),
                ],
              ),
            ],
          ),
        ),
      ],
    );
  }

  Widget _buildLinkItem({
    required String url,
    required String title,
    required bool isSaved,
    required VoidCallback? onRemove,
    required M3Palette p,
  }) {
    final ytId = extractYoutubeId(url);
    if (ytId != null) {
      return Container(
        margin: EdgeInsets.only(bottom: 8),
        padding: EdgeInsets.all(10),
        decoration: BoxDecoration(
          color: p.surfaceContainerLow,
          borderRadius: BorderRadius.circular(14),
          border: Border.all(color: p.outlineVariant),
        ),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            GestureDetector(
              onTap: () => onOpenUrl(url),
              child: ClipRRect(
                borderRadius: BorderRadius.circular(10),
                child: AspectRatio(
                  aspectRatio: 16 / 9,
                  child: Stack(
                    fit: StackFit.expand,
                    children: [
                      Container(color: Color(0xFF14161E)),
                      Image.network(
                        'https://img.youtube.com/vi/$ytId/hqdefault.jpg',
                        fit: BoxFit.cover,
                        errorBuilder: (_, __, ___) => Center(
                          child: Text(
                            'youtube.com · $ytId',
                            style: TextStyle(
                              fontSize: 12,
                              color: Color(0xFFA5ACBE),
                              fontFamily: 'monospace',
                            ),
                          ),
                        ),
                      ),
                      Container(color: Colors.black26),
                      Center(
                        child: Container(
                          width: 56,
                          height: 38,
                          decoration: BoxDecoration(
                            color: Color(0xEEEC0028),
                            borderRadius: BorderRadius.circular(10),
                          ),
                          child: Icon(
                            Icons.play_arrow_rounded,
                            color: Colors.white,
                            size: 28,
                          ),
                        ),
                      ),
                    ],
                  ),
                ),
              ),
            ),
            SizedBox(height: 8),
            Row(
              children: [
                _statusPill('YouTube', Color(0xFFDC1C2E), Colors.white),
                SizedBox(width: 6),
                Expanded(
                  child: Text(
                    title.trim().isNotEmpty
                        ? title.trim()
                        : (isSaved ? 'YouTube video' : 'YouTube link (from note)'),
                    overflow: TextOverflow.ellipsis,
                    style: TextStyle(
                      fontSize: 12.5,
                      fontWeight: FontWeight.w600,
                      color: p.onSurface,
                    ),
                  ),
                ),
                _tinyPillButton(
                  label: 'Watch',
                  bg: p.surfaceContainerLowest,
                  fg: p.primary,
                  border: p.outlineVariant,
                  onTap: () => onOpenUrl(url),
                ),
                SizedBox(width: 4),
                _tinyPillButton(
                  label: 'Copy',
                  bg: p.surfaceContainerLowest,
                  fg: p.onSurfaceVariant,
                  border: p.outlineVariant,
                  onTap: () => onCopyUrl(url),
                ),
                if (isSaved && onRemove != null) ...[
                  SizedBox(width: 4),
                  _tinyPillButton(
                    label: '×',
                    bg: p.surfaceContainerLowest,
                    fg: p.error,
                    border: p.outlineVariant,
                    onTap: onRemove,
                  ),
                ],
              ],
            ),
            SizedBox(height: 3),
            Text(
              url,
              maxLines: 1,
              overflow: TextOverflow.ellipsis,
              style: TextStyle(fontSize: 11, color: p.muted),
            ),
          ],
        ),
      );
    }

    final domain = urlDomain(url);
    return Container(
      margin: EdgeInsets.only(bottom: 7),
      padding: EdgeInsets.symmetric(horizontal: 10, vertical: 8),
      decoration: BoxDecoration(
        color: p.surfaceContainerLow,
        borderRadius: BorderRadius.circular(12),
        border: Border.all(color: p.outlineVariant),
      ),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Row(
            children: [
              _statusPill(domain, p.primaryContainer, p.onPrimaryContainer),
              SizedBox(width: 6),
              Expanded(
                child: GestureDetector(
                  onTap: () => onOpenUrl(url),
                  child: Text(
                    title.trim().isNotEmpty ? title.trim() : url,
                    overflow: TextOverflow.ellipsis,
                    style: TextStyle(
                      fontSize: 12.5,
                      fontWeight: FontWeight.w600,
                      color: p.onSurface,
                    ),
                  ),
                ),
              ),
              _tinyPillButton(
                label: 'Open',
                bg: p.surfaceContainerLowest,
                fg: p.primary,
                border: p.outlineVariant,
                onTap: () => onOpenUrl(url),
              ),
              SizedBox(width: 4),
              _tinyPillButton(
                label: 'Copy',
                bg: p.surfaceContainerLowest,
                fg: p.onSurfaceVariant,
                border: p.outlineVariant,
                onTap: () => onCopyUrl(url),
              ),
              if (isSaved && onRemove != null) ...[
                SizedBox(width: 4),
                _tinyPillButton(
                  label: '×',
                  bg: p.surfaceContainerLowest,
                  fg: p.error,
                  border: p.outlineVariant,
                  onTap: onRemove,
                ),
              ],
            ],
          ),
          if (title.trim().isNotEmpty)
            Padding(
              padding: EdgeInsets.only(top: 3),
              child: Text(
                url,
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
                style: TextStyle(fontSize: 11, color: p.muted),
              ),
            ),
        ],
      ),
    );
  }

  Widget _styledInput({
    required TextEditingController controller,
    required String hint,
    required M3Palette palette,
    ValueChanged<String>? onSubmitted,
  }) {
    return Container(
      padding: EdgeInsets.symmetric(horizontal: 10, vertical: 7),
      decoration: BoxDecoration(
        color: palette.surfaceContainerLowest,
        borderRadius: BorderRadius.circular(10),
        border: Border.all(color: palette.outlineVariant),
      ),
      child: TextField(
        controller: controller,
        onSubmitted: onSubmitted,
        style: TextStyle(fontSize: 12.5, color: palette.onSurface),
        decoration: InputDecoration(
          border: InputBorder.none,
          isCollapsed: true,
          hintText: hint,
          hintStyle: TextStyle(fontSize: 12.5, color: palette.muted),
        ),
      ),
    );
  }

  Widget _statusPill(String text, Color bg, Color fg) {
    return Container(
      padding: EdgeInsets.symmetric(horizontal: 8, vertical: 3),
      decoration: BoxDecoration(
        color: bg,
        borderRadius: BorderRadius.circular(9),
      ),
      child: Text(
        text,
        style: TextStyle(fontSize: 11, fontWeight: FontWeight.w600, color: fg),
      ),
    );
  }

  Widget _tinyPillButton({
    required String label,
    required Color bg,
    required Color fg,
    Color? border,
    required VoidCallback onTap,
  }) {
    return GestureDetector(
      onTap: onTap,
      child: Container(
        padding: EdgeInsets.symmetric(horizontal: 9, vertical: 5),
        decoration: BoxDecoration(
          color: bg,
          borderRadius: BorderRadius.circular(9),
          border: border != null ? Border.all(color: border) : null,
        ),
        child: Text(
          label,
          style: TextStyle(fontSize: 11.5, fontWeight: FontWeight.w600, color: fg),
        ),
      ),
    );
  }
}
