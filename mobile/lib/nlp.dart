import 'model.dart';

class NaturalDueResult {
  final String cleanText;
  final String? dueAt;

  NaturalDueResult(this.cleanText, this.dueAt);
}

/// Parses trailing natural-language due hints like:
/// - "call mom in 20m", "standup in 1h 30m", "report in 2d"
/// - "dentist tomorrow 9am", "gym today at 6:30pm", "call sam 6pm"
NaturalDueResult extractNaturalDue(String input, DateTime now) {
  final trimmed = input.trim();
  if (trimmed.isEmpty) return NaturalDueResult('', null);

  // Relative: "... in 20m", "... in 1h 30m", "... in 2d"
  final relRe = RegExp(
    r'^(.*?)\s+in\s+(?:(\d+)\s*d(?:ays?)?\s*)?(?:(\d+)\s*h(?:ours?|rs?)?\s*)?(?:(\d+)\s*m(?:ins?|inutes?)?\s*)?$',
    caseSensitive: false,
  );
  final relMatch = relRe.firstMatch(trimmed);
  if (relMatch != null) {
    final days = int.tryParse(relMatch.group(2) ?? '') ?? 0;
    final hours = int.tryParse(relMatch.group(3) ?? '') ?? 0;
    final mins = int.tryParse(relMatch.group(4) ?? '') ?? 0;
    final clean = (relMatch.group(1) ?? '').trim();
    if ((days > 0 || hours > 0 || mins > 0) && clean.isNotEmpty) {
      final dt = now.add(Duration(days: days, hours: hours, minutes: mins));
      return NaturalDueResult(clean, formatDueDate(dt));
    }
  }

  // Day + optional time: "... tomorrow [at] 9am" / "... today [at] 18:30"
  final dayRe = RegExp(
    r'^(.*?)\s+(today|tomorrow|tmr)(?:\s+(?:at\s+)?(\d{1,2})(?::(\d{2}))?\s*(am|pm)?)?$',
    caseSensitive: false,
  );
  final dayMatch = dayRe.firstMatch(trimmed);
  if (dayMatch != null) {
    final clean = (dayMatch.group(1) ?? '').trim();
    if (clean.isNotEmpty) {
      final isTomorrow = dayMatch.group(2)!.toLowerCase() != 'today';
      var day = DateTime(now.year, now.month, now.day);
      if (isTomorrow) day = day.add(Duration(days: 1));
      final hStr = dayMatch.group(3);
      var h = 9;
      var mi = 0;
      if (hStr != null) {
        final parsed = _parseClock(hStr, dayMatch.group(4), dayMatch.group(5));
        if (parsed == null) return NaturalDueResult(trimmed, null);
        h = parsed[0];
        mi = parsed[1];
      }
      final dt = DateTime(day.year, day.month, day.day, h, mi);
      return NaturalDueResult(clean, formatDueDate(dt));
    }
  }

  // Trailing clock time: "... 6pm" / "... at 6:30pm" / "... 18:30"
  final clockRe = RegExp(
    r'^(.*?)\s+(?:at\s+)?(\d{1,2})(?::(\d{2}))?\s*(am|pm)$',
    caseSensitive: false,
  );
  final clockMatch = clockRe.firstMatch(trimmed);
  if (clockMatch != null) {
    final clean = (clockMatch.group(1) ?? '').trim();
    final parsed = _parseClock(
      clockMatch.group(2)!,
      clockMatch.group(3),
      clockMatch.group(4),
    );
    if (clean.isNotEmpty && parsed != null) {
      var dt = DateTime(now.year, now.month, now.day, parsed[0], parsed[1]);
      if (!dt.isAfter(now)) dt = dt.add(Duration(days: 1));
      return NaturalDueResult(clean, formatDueDate(dt));
    }
  }

  final hhmmRe = RegExp(r'^(.*?)\s+(?:at\s+)?(\d{1,2}):(\d{2})$', caseSensitive: false);
  final hhmmMatch = hhmmRe.firstMatch(trimmed);
  if (hhmmMatch != null) {
    final clean = (hhmmMatch.group(1) ?? '').trim();
    final parsed = _parseClock(hhmmMatch.group(2)!, hhmmMatch.group(3), null);
    if (clean.isNotEmpty && parsed != null) {
      var dt = DateTime(now.year, now.month, now.day, parsed[0], parsed[1]);
      if (!dt.isAfter(now)) dt = dt.add(Duration(days: 1));
      return NaturalDueResult(clean, formatDueDate(dt));
    }
  }

  return NaturalDueResult(trimmed, null);
}

List<int>? _parseClock(String hStr, String? mStr, String? ampm) {
  var h = int.tryParse(hStr);
  final m = mStr != null ? int.tryParse(mStr) : 0;
  if (h == null || m == null || m < 0 || m > 59) return null;
  if (ampm != null) {
    final ap = ampm.toLowerCase();
    if (h < 1 || h > 12) return null;
    if (ap == 'am') {
      if (h == 12) h = 0;
    } else if (ap == 'pm') {
      if (h != 12) h += 12;
    }
  } else if (h < 0 || h > 23) {
    return null;
  }
  return [h, m];
}
