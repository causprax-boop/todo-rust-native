import 'package:flutter/material.dart';
import 'model.dart';

class M3Palette {
  final bool dark;
  final Color primary;
  final Color onPrimary;
  final Color primaryContainer;
  final Color onPrimaryContainer;

  final Color surface;
  final Color surfaceContainerLow;
  final Color surfaceContainer;
  final Color surfaceContainerHigh;
  final Color surfaceContainerLowest;

  final Color onSurface;
  final Color onSurfaceVariant;
  final Color muted;
  final Color outline;
  final Color outlineVariant;

  final Color error;
  final Color errorContainer;
  final Color onErrorContainer;

  final Color success;
  final Color successContainer;

  const M3Palette({
    required this.dark,
    required this.primary,
    required this.onPrimary,
    required this.primaryContainer,
    required this.onPrimaryContainer,
    required this.surface,
    required this.surfaceContainerLow,
    required this.surfaceContainer,
    required this.surfaceContainerHigh,
    required this.surfaceContainerLowest,
    required this.onSurface,
    required this.onSurfaceVariant,
    required this.muted,
    required this.outline,
    required this.outlineVariant,
    required this.error,
    required this.errorContainer,
    required this.onErrorContainer,
    required this.success,
    required this.successContainer,
  });

  static Color accentPreview(AccentColor accent) {
    switch (accent) {
      case AccentColor.blue:
        return Color(0xFF1A73E8);
      case AccentColor.violet:
        return Color(0xFF6750A4);
      case AccentColor.teal:
        return Color(0xFF00796B);
      case AccentColor.green:
        return Color(0xFF2E7D32);
      case AccentColor.amber:
        return Color(0xFFE65100);
    }
  }

  factory M3Palette.fromConfig(bool dark, AccentColor accent) {
    Color p, onP, pCont, onPCont;
    if (dark) {
      onP = Color(0xFF08224A);
      switch (accent) {
        case AccentColor.blue:
          p = Color(0xFFA8C7FA);
          pCont = Color(0xFF1B3A6B);
          onPCont = Color(0xFFD3E3FD);
          break;
        case AccentColor.violet:
          p = Color(0xFFD0BCFF);
          onP = Color(0xFF381E72);
          pCont = Color(0xFF4F378B);
          onPCont = Color(0xFFEADDFF);
          break;
        case AccentColor.teal:
          p = Color(0xFF80CBC4);
          onP = Color(0xFF003732);
          pCont = Color(0xFF004F47);
          onPCont = Color(0xFFB2DFDB);
          break;
        case AccentColor.green:
          p = Color(0xFFA5D6A7);
          onP = Color(0xFF0B3A15);
          pCont = Color(0xFF1E4E25);
          onPCont = Color(0xFFC8E6C9);
          break;
        case AccentColor.amber:
          p = Color(0xFFFFCC80);
          onP = Color(0xFF462200);
          pCont = Color(0xFF5D3400);
          onPCont = Color(0xFFFFE0B2);
          break;
      }
      return M3Palette(
        dark: true,
        primary: p,
        onPrimary: onP,
        primaryContainer: pCont,
        onPrimaryContainer: onPCont,
        surface: Color(0xFF111318),
        surfaceContainerLow: Color(0xFF1A1D24),
        surfaceContainer: Color(0xFF21252E),
        surfaceContainerHigh: Color(0xFF2A2F3A),
        surfaceContainerLowest: Color(0xFF161920),
        onSurface: Color(0xFFE4E7EE),
        onSurfaceVariant: Color(0xFFB5BCC9),
        muted: Color(0xFF838B9B),
        outline: Color(0xFF485060),
        outlineVariant: Color(0xFF2F3542),
        error: Color(0xFFF2B8B5),
        errorContainer: Color(0xFF5C1E1C),
        onErrorContainer: Color(0xFFF9DEDC),
        success: Color(0xFF81C995),
        successContainer: Color(0xFF1B3A26),
      );
    } else {
      onP = Colors.white;
      switch (accent) {
        case AccentColor.blue:
          p = Color(0xFF1A73E8);
          pCont = Color(0xFFD3E3FD);
          onPCont = Color(0xFF0842A0);
          break;
        case AccentColor.violet:
          p = Color(0xFF6750A4);
          pCont = Color(0xFFEADDFF);
          onPCont = Color(0xFF21005D);
          break;
        case AccentColor.teal:
          p = Color(0xFF00796B);
          pCont = Color(0xFFB2DFDB);
          onPCont = Color(0xFF003732);
          break;
        case AccentColor.green:
          p = Color(0xFF2E7D32);
          pCont = Color(0xFFC8E6C9);
          onPCont = Color(0xFF0B3A15);
          break;
        case AccentColor.amber:
          p = Color(0xFFE65100);
          pCont = Color(0xFFFFE0B2);
          onPCont = Color(0xFF4A2500);
          break;
      }
      return M3Palette(
        dark: false,
        primary: p,
        onPrimary: onP,
        primaryContainer: pCont,
        onPrimaryContainer: onPCont,
        surface: Color(0xFFF4F6FA),
        surfaceContainerLow: Color(0xFFEAEEF5),
        surfaceContainer: Color(0xFFE2E7F0),
        surfaceContainerHigh: Color(0xFFD8DFEB),
        surfaceContainerLowest: Colors.white,
        onSurface: Color(0xFF1A1C20),
        onSurfaceVariant: Color(0xFF4A5260),
        muted: Color(0xFF727A8A),
        outline: Color(0xFFC0C7D4),
        outlineVariant: Color(0xFFDDE2EC),
        error: Color(0xFFB3261E),
        errorContainer: Color(0xFFFCE8E6),
        onErrorContainer: Color(0xFF601410),
        success: Color(0xFF1E8E3E),
        successContainer: Color(0xFFE6F4EA),
      );
    }
  }

  List<Color> tagColorsByIndex(int index) {
    final i = index % 6;
    if (dark) {
      switch (i) {
        case 0:
          return [Color(0xFF1B3A6B), Color(0xFFA8C7FA)];
        case 1:
          return [Color(0xFF4A2545), Color(0xFFF4B8E4)];
        case 2:
          return [Color(0xFF1E4638), Color(0xFF8BD5B6)];
        case 3:
          return [Color(0xFF4E3410), Color(0xFFFFD080)];
        case 4:
          return [Color(0xFF3E2A64), Color(0xFFD0BCFF)];
        default:
          return [Color(0xFF164352), Color(0xFF84D3EC)];
      }
    } else {
      switch (i) {
        case 0:
          return [Color(0xFFDCE8FC), Color(0xFF0E4A9E)];
        case 1:
          return [Color(0xFFFCE4EC), Color(0xFFA31545)];
        case 2:
          return [Color(0xFFDCF2E6), Color(0xFF17663C)];
        case 3:
          return [Color(0xFFFFF0D4), Color(0xFF8F4D00)];
        case 4:
          return [Color(0xFFEBE4FA), Color(0xFF4F2B9A)];
        default:
          return [Color(0xFFD8F0F8), Color(0xFF0B5C78)];
      }
    }
  }

  List<Color> tagColorsForName(String name, List<CustomTag> tags) {
    for (final t in tags) {
      if (t.name.toLowerCase() == name.toLowerCase()) {
        return tagColorsByIndex(t.colorIndex);
      }
    }
    return [surfaceContainer, onSurfaceVariant];
  }
}
