import 'dart:math' as math;
import 'package:flutter/material.dart';
import 'theme.dart';

enum CatMood { happy, sleep, hurry }

class AnimatedCatBadge extends StatelessWidget {
  final CatMood mood;
  final M3Palette palette;
  final double size;
  final double time;

  const AnimatedCatBadge({
    Key? key,
    required this.mood,
    required this.palette,
    required this.size,
    required this.time,
  }) : super(key: key);

  @override
  Widget build(BuildContext context) {
    Color bg;
    switch (mood) {
      case CatMood.hurry:
        bg = palette.error;
        break;
      case CatMood.happy:
        bg = palette.success;
        break;
      case CatMood.sleep:
        bg = palette.primary;
        break;
    }
    return Container(
      width: size,
      height: size,
      decoration: BoxDecoration(
        color: bg,
        borderRadius: BorderRadius.circular(size * 0.28),
      ),
      padding: EdgeInsets.all(size * 0.12),
      child: CustomPaint(
        painter: _CatFacePainter(
          mood: mood,
          bodyColor: Colors.white,
          earInnerColor: Color(0xFFF48FB1),
          inkColor: Color(0xFF162644),
          accentColor: Color(0xFFFFF08A),
          time: time,
        ),
      ),
    );
  }
}

class CatStatusButton extends StatelessWidget {
  final CatMood mood;
  final M3Palette palette;
  final double size;
  final double time;
  final VoidCallback onTap;

  const CatStatusButton({
    Key? key,
    required this.mood,
    required this.palette,
    required this.size,
    required this.time,
    required this.onTap,
  }) : super(key: key);

  @override
  Widget build(BuildContext context) {
    Color halo, body, earInner, ink, accent;
    switch (mood) {
      case CatMood.happy:
        halo = palette.successContainer;
        body = palette.dark ? Color(0xFFBAE8C8) : Color(0xFFD0F0DA);
        earInner = Color(0xFFF48FB1);
        ink = Color(0xFF143E26);
        accent = palette.success;
        break;
      case CatMood.sleep:
        halo = palette.primaryContainer;
        body = palette.dark ? Color(0xFFB0BED6) : Color(0xFFDAE4F6);
        earInner = Color(0xFFEBB2C4);
        ink = Color(0xFF1C2A44);
        accent = palette.primary;
        break;
      case CatMood.hurry:
        halo = palette.errorContainer;
        body = palette.error;
        earInner = Color(0xFFFCC8D0);
        ink = Color(0xFF380C0C);
        accent = palette.error;
        break;
    }

    return GestureDetector(
      onTap: onTap,
      behavior: HitTestBehavior.opaque,
      child: Container(
        width: size,
        height: size,
        decoration: BoxDecoration(
          shape: BoxShape.circle,
          color: halo.withOpacity(0.65),
        ),
        padding: EdgeInsets.all(size * 0.08),
        child: CustomPaint(
          painter: _CatFacePainter(
            mood: mood,
            bodyColor: body,
            earInnerColor: earInner,
            inkColor: ink,
            accentColor: accent,
            time: time,
          ),
        ),
      ),
    );
  }
}

class _CatFacePainter extends CustomPainter {
  final CatMood mood;
  final Color bodyColor;
  final Color earInnerColor;
  final Color inkColor;
  final Color accentColor;
  final double time;

  _CatFacePainter({
    required this.mood,
    required this.bodyColor,
    required this.earInnerColor,
    required this.inkColor,
    required this.accentColor,
    required this.time,
  });

  @override
  void paint(Canvas canvas, Size size) {
    final u = math.min(size.width, size.height) / 32.0;
    final wiggleX =
        mood == CatMood.hurry ? math.sin(time * 10.0) * 0.9 * u : 0.0;
    final breatheY = mood == CatMood.sleep
        ? math.sin(time * 2.0) * 0.55 * u
        : (mood == CatMood.happy ? -math.sin(time * 3.6).abs() * 0.7 * u : 0.0);

    final cx = size.width / 2.0 + wiggleX;
    final cy = size.height / 2.0 + breatheY;
    Offset pt(double dx, double dy) => Offset(cx + dx * u, cy + dy * u);

    final earTilt = mood == CatMood.hurry ? 1.3 : 0.0;
    final bodyPaint = Paint()..color = bodyColor;
    final earPaint = Paint()..color = earInnerColor;

    // Ears
    final leftEar = Path()
      ..moveTo(pt(-10.5, 1.0).dx, pt(-10.5, 1.0).dy)
      ..lineTo(pt(-9.6 - earTilt, -10.8).dx, pt(-9.6 - earTilt, -10.8).dy)
      ..lineTo(pt(-1.8, -3.6).dx, pt(-1.8, -3.6).dy)
      ..close();
    final rightEar = Path()
      ..moveTo(pt(10.5, 1.0).dx, pt(10.5, 1.0).dy)
      ..lineTo(pt(9.6 + earTilt, -10.8).dx, pt(9.6 + earTilt, -10.8).dy)
      ..lineTo(pt(1.8, -3.6).dx, pt(1.8, -3.6).dy)
      ..close();
    canvas.drawPath(leftEar, bodyPaint);
    canvas.drawPath(rightEar, bodyPaint);

    final leftIn = Path()
      ..moveTo(pt(-8.2, -1.6).dx, pt(-8.2, -1.6).dy)
      ..lineTo(pt(-7.8 - earTilt * 0.7, -7.8).dx, pt(-7.8 - earTilt * 0.7, -7.8).dy)
      ..lineTo(pt(-3.8, -4.0).dx, pt(-3.8, -4.0).dy)
      ..close();
    final rightIn = Path()
      ..moveTo(pt(8.2, -1.6).dx, pt(8.2, -1.6).dy)
      ..lineTo(pt(7.8 + earTilt * 0.7, -7.8).dx, pt(7.8 + earTilt * 0.7, -7.8).dy)
      ..lineTo(pt(3.8, -4.0).dx, pt(3.8, -4.0).dy)
      ..close();
    canvas.drawPath(leftIn, earPaint);
    canvas.drawPath(rightIn, earPaint);

    // Head
    final headRect = Rect.fromCenter(
      center: pt(0.0, 2.2),
      width: 22.4 * u,
      height: 17.6 * u,
    );
    canvas.drawRRect(
      RRect.fromRectAndRadius(headRect, Radius.circular(8.8 * u)),
      bodyPaint,
    );

    final inkStroke = Paint()
      ..color = inkColor
      ..strokeWidth = math.max(1.5 * u, 1.1)
      ..strokeCap = StrokeCap.round
      ..style = PaintingStyle.stroke;
    final inkFill = Paint()..color = inkColor;

    switch (mood) {
      case CatMood.happy:
        for (final sx in [-4.6, 4.6]) {
          canvas.drawLine(pt(sx - 2.3, 2.2), pt(sx, 0.2), inkStroke);
          canvas.drawLine(pt(sx, 0.2), pt(sx + 2.3, 2.2), inkStroke);
        }
        canvas.drawCircle(pt(-7.1, 3.6), math.max(1.55 * u, 1.0), earPaint);
        canvas.drawCircle(pt(7.1, 3.6), math.max(1.55 * u, 1.0), earPaint);
        final nose = Path()
          ..moveTo(pt(-1.4, 3.3).dx, pt(-1.4, 3.3).dy)
          ..lineTo(pt(1.4, 3.3).dx, pt(1.4, 3.3).dy)
          ..lineTo(pt(0.0, 4.7).dx, pt(0.0, 4.7).dy)
          ..close();
        canvas.drawPath(nose, earPaint);
        canvas.drawLine(pt(0.0, 4.7), pt(-1.6, 6.2), inkStroke);
        canvas.drawLine(pt(-1.6, 6.2), pt(-3.1, 5.2), inkStroke);
        canvas.drawLine(pt(0.0, 4.7), pt(1.6, 6.2), inkStroke);
        canvas.drawLine(pt(1.6, 6.2), pt(3.1, 5.2), inkStroke);
        final pulse = 0.75 + 0.25 * math.sin(time * 4.5);
        final sp = pt(11.0, -8.5);
        final sr = 2.6 * u * pulse;
        final spPaint = Paint()
          ..color = accentColor
          ..strokeWidth = math.max(1.15 * u, 0.9)
          ..strokeCap = StrokeCap.round;
        canvas.drawLine(Offset(sp.dx - sr, sp.dy), Offset(sp.dx + sr, sp.dy), spPaint);
        canvas.drawLine(Offset(sp.dx, sp.dy - sr), Offset(sp.dx, sp.dy + sr), spPaint);
        break;

      case CatMood.sleep:
        for (final sx in [-4.5, 4.5]) {
          canvas.drawLine(pt(sx - 2.2, 0.8), pt(sx, 2.2), inkStroke);
          canvas.drawLine(pt(sx, 2.2), pt(sx + 2.2, 0.8), inkStroke);
        }
        canvas.drawCircle(pt(0.0, 4.4), math.max(1.1 * u, 0.9), earPaint);
        final drift = (time * 1.4) % 1.0;
        final alpha = (1.0 - (drift - 0.5).abs() * 1.6).clamp(0.35, 1.0);
        final zPaint = Paint()
          ..color = accentColor.withOpacity(alpha)
          ..strokeWidth = math.max(1.25 * u, 0.95)
          ..strokeCap = StrokeCap.round;
        final oy = -drift * 3.0;
        final ox = drift * 1.5;
        final z0 = pt(8.0 + ox, -9.8 + oy);
        final z1 = pt(11.8 + ox, -9.8 + oy);
        final z2 = pt(8.0 + ox, -5.8 + oy);
        final z3 = pt(11.8 + ox, -5.8 + oy);
        canvas.drawLine(z0, z1, zPaint);
        canvas.drawLine(z1, z2, zPaint);
        canvas.drawLine(z2, z3, zPaint);
        break;

      case CatMood.hurry:
        for (final sx in [-4.8, 4.8]) {
          canvas.drawCircle(pt(sx, 1.0), math.max(2.35 * u, 1.4), inkFill);
          canvas.drawCircle(
            pt(sx - 0.7, 0.25),
            math.max(0.85 * u, 0.6),
            Paint()..color = Colors.white,
          );
        }
        canvas.drawCircle(pt(0.0, 5.8), math.max(1.7 * u, 1.1), inkFill);
        canvas.drawCircle(pt(0.0, 6.2), math.max(0.85 * u, 0.6), earPaint);
        final pulse = 0.8 + 0.2 * math.sin(time * 8.0);
        final bangPaint = Paint()
          ..color = accentColor
          ..strokeWidth = math.max(2.1 * u * pulse, 1.3)
          ..strokeCap = StrokeCap.round;
        canvas.drawLine(pt(12.2, -12.0), pt(12.2, -6.4), bangPaint);
        canvas.drawCircle(
          pt(12.2, -3.6),
          math.max(1.25 * u * pulse, 0.9),
          Paint()..color = accentColor,
        );
        break;
    }
  }

  @override
  bool shouldRepaint(covariant _CatFacePainter old) =>
      old.mood != mood || old.time != time || old.bodyColor != bodyColor;
}
