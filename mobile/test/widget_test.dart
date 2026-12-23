import 'package:flutter_test/flutter_test.dart';
import 'package:tasks_mobile/model.dart';
import 'package:tasks_mobile/nlp.dart';

void main() {
  test('parses legacy desktop JSON cleanly', () {
    final task = Task.fromJson({
      'id': 1,
      'text': 'Legacy task',
      'completed': true,
      'status': 'Done',
      'category': 'Work',
    });
    expect(task.completed, true);
    expect(task.priority, Priority.medium);
    expect(task.category, 'Work');
    expect(task.hasTag, true);
    expect(task.images, isEmpty);
    expect(task.links, isEmpty);
  });

  test('extracts YouTube IDs and URLs from notepad text', () {
    expect(
      extractYoutubeId('https://www.youtube.com/watch?v=dQw4w9WgXcQ&t=12s'),
      'dQw4w9WgXcQ',
    );
    expect(
      extractYoutubeId('https://youtu.be/dQw4w9WgXcQ?si=abc'),
      'dQw4w9WgXcQ',
    );
    expect(
      extractYoutubeId('https://www.youtube.com/shorts/dQw4w9WgXcQ'),
      'dQw4w9WgXcQ',
    );
    expect(extractYoutubeId('https://example.com/watch?v=dQw4w9WgXcQ'), null);
    expect(
      normalizeUrl('youtu.be/dQw4w9WgXcQ'),
      'https://youtu.be/dQw4w9WgXcQ',
    );
    final urls = extractUrlsFromText(
      'Check (https://youtu.be/dQw4w9WgXcQ), and https://flutter.dev.',
    );
    expect(urls, ['https://youtu.be/dQw4w9WgXcQ', 'https://flutter.dev']);
  });

  test('parses natural-language due hints', () {
    final now = DateTime(2026, 12, 24, 10, 0);
    final rel = extractNaturalDue('call mom in 20m', now);
    expect(rel.cleanText, 'call mom');
    expect(rel.dueAt, '2026-12-24 10:20');

    final tmr = extractNaturalDue('dentist tomorrow 9am', now);
    expect(tmr.cleanText, 'dentist');
    expect(tmr.dueAt, '2026-12-25 09:00');

    final plain = extractNaturalDue('buy 2 apples', now);
    expect(plain.cleanText, 'buy 2 apples');
    expect(plain.dueAt, null);
  });

  test('tracks streak and weekly stats', () {
    final s = UiSettings();
    final d1 = DateTime(2026, 12, 21);
    final d2 = DateTime(2026, 12, 22);
    final d3 = DateTime(2026, 12, 23);
    s.recordCompletion(d1);
    s.recordCompletion(d2);
    s.recordCompletion(d2);
    s.recordCompletion(d3);
    expect(s.streakDays, 3);
    expect(s.completedThisWeek(d3), 4);
  });
}
