import 'dart:io' show File, Platform;

import 'package:dynamic_color/dynamic_color.dart';
import 'package:flutter/material.dart';

import 'expressive.dart';
import 'qollqe_motion.dart';

/// Phone layout switch; tests set it to render the Android UI on a computer.
/// Android or iOS: the phone's own app (on iOS Alero is only a client of the computer).
final bool isMobileOs = Platform.isAndroid || Platform.isIOS;

bool isPhone = isMobileOs;

/// The phone UI with Android's extras (notification access, SMS, calls, shared files, vault, permissions).
/// An iPhone is only a client of the computer and has none of them.
bool get isAndroidUi => isPhone && !Platform.isIOS;

/// A phone with little memory (the 2 GB class, like a ZTE Blade A5): it gets one layer instead of two in page
/// changes and shorter motion, so it moves as smoothly as a fast phone instead of dropping frames.
bool lowEnd = Platform.isAndroid && lowMemory(_meminfo());

String _meminfo() {
  try {
    return File('/proc/meminfo').readAsStringSync();
  } catch (_) {
    return '';
  }
}

/// True below 3 GB of RAM (`MemTotal` in /proc/meminfo, in kB). Unknown means a normal phone.
bool lowMemory(String meminfo) {
  final kb = int.tryParse(
    RegExp(r'MemTotal:\s+(\d+)').firstMatch(meminfo)?.group(1) ?? '',
  );
  return kb != null && kb < 3 * 1024 * 1024;
}

/// Neutral graphite surfaces with the user's system accent on actions and status.
/// Text/background pairs are verified in light, dark and AMOLED modes.
class Palette extends ThemeExtension<Palette> {
  const Palette({
    required this.bg,
    required this.surface,
    required this.alt,
    required this.ink,
    required this.muted,
    required this.line,
    required this.accent,
    required this.onAccent,
    required this.signal,
    required this.danger,
    required this.primary,
    required this.onPrimary,
  });

  factory Palette.of(ColorScheme s) => Palette(
    bg: s.surface,
    surface: s.surfaceContainerLow,
    alt: s.surfaceContainerHighest,
    ink: s.onSurface,
    muted: s.onSurfaceVariant,
    line: s.outlineVariant,
    accent: s.primaryContainer,
    onAccent: s.onPrimaryContainer,
    signal: s.brightness == Brightness.light
        ? Tokens.light.success
        : Tokens.dark.success,
    danger: s.error,
    primary: s.primary,
    onPrimary: s.onPrimary,
  );

  final Color bg, surface, alt, ink, muted, line;

  /// Tonal accent fill (selected nav, highlights) and the text/icon color that goes on it.
  final Color accent, onAccent;

  /// Accent readable on surfaces: connected dot, progress, success icons.
  final Color signal;
  final Color danger;
  final Color primary, onPrimary;

  @override
  Palette copyWith() => this;

  @override
  Palette lerp(Palette? other, double t) =>
      t < 0.5 || other == null ? this : other;
}

/// Spacing (4/8 rhythm), radii and sizes.
class Gap {
  static const xs = 4.0, s = 8.0, m = 12.0, l = 16.0, xl = 24.0, xxl = 32.0;
}

class Radii {
  static const card = 16.0,
      tile = 12.0,
      chip = 10.0,
      button = 10.0,
      dialog = 20.0,
      pill = 999.0;
}

/// Wider than this: side navigation (desktop, tablets). Narrower: floating bottom bar.
const wideLayout = 840.0;

/// Used when the system offers no color (older Android, Linux without a portal).
const brandGraphite = Color(0xFF1B1B1D);
const fallbackSeed = Color(0xFF50565E);

/// Reads the system color once (and again when the app comes back to the front).
class SystemColor extends ValueNotifier<(Color, DynamicSchemeVariant)> {
  SystemColor() : super((fallbackSeed, DynamicSchemeVariant.tonalSpot));

  Future<void> load() async {
    try {
      final core = await DynamicColorPlugin.getCorePalette();
      if (core != null) {
        // Android 12+: the system palette's key color, expanded the way the system does it.
        value = (Color(core.primary.get(40)), DynamicSchemeVariant.tonalSpot);
        return;
      }
      final accent = await DynamicColorPlugin.getAccentColor();
      // Windows: the accent's hue, expanded like Material You (fidelity made saturated accents garish).
      if (accent != null) value = (accent, DynamicSchemeVariant.tonalSpot);
    } on Exception {
      // keep the fallback (also iOS, where the plugin has no implementation)
    }
  }
}

const font = 'GoogleSansFlex';

/// Variable font: weight must also be passed as an axis.
TextStyle? weight(TextStyle? s, int w) => s?.copyWith(
  fontWeight: FontWeight.values[(w ~/ 100 - 1).clamp(0, 8)],
  fontVariations: [FontVariation('wght', w.toDouble())],
);

/// Alero Fluent Identity tokens (light, dark, AMOLED): neutral surfaces and a monochrome accent, black on light
/// and white on dark. Status keeps its own colors; the system accent is not used, so the app looks the same
/// everywhere.
class Tokens {
  const Tokens({
    required this.bg,
    required this.surface,
    required this.elevated,
    required this.secondary,
    required this.border,
    required this.borderStrong,
    required this.text,
    required this.text2,
    required this.accent,
    required this.onAccent,
    required this.success,
    required this.error,
  });
  final Color bg, surface, elevated, secondary, border, borderStrong;
  final Color text, text2, accent, onAccent, success, error;

  /// The same tokens with [c] mixed into the background, surfaces and borders: a colored background that keeps
  /// the text's contrast (light mixes less, so it stays pastel).
  Tokens tinted(Color c, Brightness b) {
    final k = b == Brightness.light ? .7 : 1.0;
    Color mix(Color base, double a) =>
        Color.alphaBlend(c.withValues(alpha: a * k), base);
    return Tokens(
      bg: mix(bg, .14),
      surface: mix(surface, .16),
      elevated: mix(elevated, .18),
      secondary: mix(secondary, .18),
      border: mix(border, .20),
      borderStrong: mix(borderStrong, .22),
      text: text,
      text2: text2,
      accent: accent,
      onAccent: onAccent,
      success: success,
      error: error,
    );
  }

  static const light = Tokens(
    bg: Color(0xFFF2F2F2),
    surface: Color(0xFFFFFFFF),
    elevated: Color(0xFFFFFFFF),
    secondary: Color(0xFFF4F4F4),
    border: Color(0xFFE3E3E3),
    borderStrong: Color(0xFFCFCFCF),
    text: Color(0xFF111111),
    text2: Color(0xFF5B5B5B),
    accent: Color(0xFF111111),
    onAccent: Color(0xFFFFFFFF),
    success: Color(0xFF1B7A3D),
    error: Color(0xFFC42B1C),
  );
  static const dark = Tokens(
    bg: Color(0xFF1B1B1B),
    surface: Color(0xFF262626),
    elevated: Color(0xFF2E2E2E),
    secondary: Color(0xFF2F2F2F),
    border: Color(0xFF383838),
    borderStrong: Color(0xFF4A4A4A),
    text: Color(0xFFF4F4F4),
    text2: Color(0xFFA9A9A9),
    accent: Color(0xFFF4F4F4),
    onAccent: Color(0xFF111111),
    success: Color(0xFF4CC27A),
    error: Color(0xFFFF7B72),
  );
  static const amoled = Tokens(
    bg: Color(0xFF000000),
    surface: Color(0xFF141414),
    elevated: Color(0xFF222222),
    secondary: Color(0xFF1F1F1F),
    border: Color(0xFF242424),
    borderStrong: Color(0xFF3A3A3A),
    text: Color(0xFFFFFFFF),
    text2: Color(0xFFA6A6A6),
    accent: Color(0xFFFFFFFF),
    onAccent: Color(0xFF000000),
    success: Color(0xFF52D184),
    error: Color(0xFFFF8078),
  );
}

/// The color scheme for a brightness. [amoled] (dark only) uses pure black and near-black steps.
/// [seed] only tints the roles Alero does not set (tertiary), the accent stays monochrome.
/// [expressive]: the Material 3 Expressive color style instead, a tonal palette from [seed] (the wallpaper's
/// color or a fixed one); it follows light/dark and AMOLED the same way.
/// [background] tints Alero's neutral surfaces (text keeps its contrast); [accent] replaces the monochrome
/// accent, toned for the brightness so it stays readable. Neither applies to the Expressive style.
ColorScheme schemeFor(
  Color seed,
  DynamicSchemeVariant variant,
  Brightness b, {
  bool amoled = false,
  bool expressive = false,
  Color? background,
  Color? accent,
}) {
  if (expressive) return expressiveScheme(seed, b, amoled: amoled);
  final base = b == Brightness.light
      ? Tokens.light
      : (amoled ? Tokens.amoled : Tokens.dark);
  final k = background == null ? base : base.tinted(background, b);
  final scheme = ColorScheme.fromSeed(
    seedColor: seed,
    brightness: b,
    dynamicSchemeVariant: DynamicSchemeVariant.monochrome,
  ).copyWith(
    primary: k.accent,
    onPrimary: k.onAccent,
    primaryContainer: k.secondary,
    onPrimaryContainer: k.text,
    secondary: k.text2,
    onSecondary: k.bg,
    // Tonal buttons and selections: one step off the card (white on white was invisible in light).
    secondaryContainer: b == Brightness.light ? k.border : k.elevated,
    onSecondaryContainer: k.text,
    inversePrimary: k.bg,
    surface: k.bg,
    surfaceDim: k.bg,
    surfaceBright: k.elevated,
    surfaceContainerLowest: k.bg,
    surfaceContainerLow: k.surface,
    surfaceContainer: k.secondary,
    surfaceContainerHigh: k.elevated,
    surfaceContainerHighest: k.borderStrong.withValues(alpha: 0.45),
    onSurface: k.text,
    onSurfaceVariant: k.text2,
    outline: k.borderStrong,
    outlineVariant: k.border,
    inverseSurface: k.text,
    onInverseSurface: k.bg,
    error: k.error,
    surfaceTint: Colors.transparent,
  );
  if (accent == null) return scheme;
  // The chosen color as is while it stands out from the background (3:1, as controls need); otherwise its
  // tone for this brightness. Text on it: black or white, whichever reads better.
  final toned = ColorScheme.fromSeed(
    seedColor: accent,
    brightness: b,
    dynamicSchemeVariant: DynamicSchemeVariant.fidelity,
  );
  final primary = contrast(accent, k.bg) >= 3 ? accent : toned.primary;
  const black = Color(0xFF000000), white = Color(0xFFFFFFFF);
  return scheme.copyWith(
    primary: primary,
    onPrimary: contrast(black, primary) > contrast(white, primary)
        ? black
        : white,
    inversePrimary: toned.inversePrimary,
  );
}

/// WCAG contrast ratio of two colors (1 to 21).
double contrast(Color a, Color b) {
  final (x, y) = (a.computeLuminance() + .05, b.computeLuminance() + .05);
  return x > y ? x / y : y / x;
}

/// Material 3 Expressive color style: the system's tonal palette from [seed]. With [amoled] in dark, the
/// background turns pure black and the containers are near-black steps tinted by the seed.
ColorScheme expressiveScheme(Color seed, Brightness b, {bool amoled = false}) {
  final scheme = ColorScheme.fromSeed(
    seedColor: seed,
    brightness: b,
    dynamicSchemeVariant: DynamicSchemeVariant.tonalSpot,
  );
  if (b == Brightness.light || !amoled) {
    return scheme.copyWith(surfaceTint: Colors.transparent);
  }
  const black = Color(0xFF000000);
  Color step(double a) =>
      Color.alphaBlend(scheme.primary.withValues(alpha: a), black);
  return scheme.copyWith(
    surface: black,
    surfaceDim: black,
    surfaceContainerLowest: black,
    surfaceContainerLow: step(.08),
    surfaceContainer: step(.14),
    surfaceContainerHigh: step(.17),
    surfaceContainerHighest: step(.21),
    surfaceBright: step(.23),
    surfaceTint: Colors.transparent,
  );
}

ThemeData buildTheme(
  Color seed,
  DynamicSchemeVariant variant,
  Brightness b, {
  bool amoled = false,
  bool expressive = false,
  Color? background,
  Color? accent,
}) {
  final scheme = schemeFor(
    seed,
    variant,
    b,
    amoled: amoled,
    expressive: expressive,
    background: background,
    accent: accent,
  );
  final p = Palette.of(scheme);
  final base = ThemeData(
    useMaterial3: true,
    colorScheme: scheme,
    brightness: b,
    fontFamily: font,
  );
  final t = base.textTheme;
  // Material 3 type scale (not enlarged); emphasis comes from weight, as in M3 Expressive.
  final text = t
      .copyWith(
        displaySmall: weight(t.displaySmall, 600),
        headlineMedium: weight(t.headlineMedium, 600),
        headlineSmall: weight(t.headlineSmall, 600),
        titleLarge: weight(t.titleLarge, 600),
        titleMedium: weight(t.titleMedium, 600),
        titleSmall: weight(t.titleSmall, 600),
        labelLarge: weight(t.labelLarge, 600),
        labelMedium: weight(t.labelMedium, 500),
        bodyLarge: weight(t.bodyLarge, 400),
        bodyMedium: weight(t.bodyMedium, 400),
        bodySmall: weight(t.bodySmall, 400),
      )
      .apply(bodyColor: p.ink, displayColor: p.ink, fontFamily: font);
  // Every button's corners round a little on hover and into a pill while pressed.
  final corner = _morph(Radii.button, 14, 24);
  const tap = Size(48, 48);
  // Hover and press colors fade over 120 ms (Material's 200 ms feels slow next to Linear/Raycast).
  const fade = Duration(milliseconds: 120);
  return base.copyWith(
    extensions: [p],
    scaffoldBackgroundColor: p.bg,
    textTheme: text,
    iconTheme: IconThemeData(
      color: p.ink,
      size: 20,
      weight: 400,
      fill: 0,
      opticalSize: 20,
    ),
    dividerTheme: DividerThemeData(color: p.line, space: 1, thickness: 1),
    // Every bar in the app: a hairline rounded track and a small accent dot, no step dots.
    sliderTheme: SliderThemeData(
      trackHeight: 2,
      activeTrackColor: scheme.primary,
      inactiveTrackColor: scheme.surfaceContainerHighest,
      disabledActiveTrackColor: scheme.onSurface.withValues(alpha: .28),
      disabledInactiveTrackColor: scheme.onSurface.withValues(alpha: .08),
      trackShape: const RoundedRectSliderTrackShape(),
      tickMarkShape: SliderTickMarkShape.noTickMark,
      thumbShape: const DotThumb(),
      thumbColor: scheme.primary,
      disabledThumbColor: scheme.onSurface.withValues(alpha: .38),
      overlayShape: const RoundSliderOverlayShape(overlayRadius: 14),
      overlayColor: scheme.primary.withValues(alpha: .10),
      showValueIndicator: ShowValueIndicator.onDrag,
    ),
    cardTheme: CardThemeData(
      color: p.surface,
      elevation: 0,
      margin: EdgeInsets.zero,
      // No border: the card stands out from the background by tone alone.
      shape: RoundedRectangleBorder(
        borderRadius: BorderRadius.circular(Radii.card),
      ),
    ),
    filledButtonTheme: FilledButtonThemeData(
      style: FilledButton.styleFrom(
        animationDuration: fade,
        minimumSize: tap,
        padding: const EdgeInsets.symmetric(horizontal: Gap.l + 4),
        textStyle: text.labelLarge,
      ).copyWith(shape: corner, foregroundBuilder: _dip),
    ),
    outlinedButtonTheme: OutlinedButtonThemeData(
      style: OutlinedButton.styleFrom(
        animationDuration: fade,
        minimumSize: tap,
        padding: const EdgeInsets.symmetric(horizontal: Gap.l + 4),
        foregroundColor: p.ink,
        backgroundColor: scheme.surfaceContainer,
        side: BorderSide.none,
        textStyle: text.labelLarge,
      ).copyWith(shape: corner, foregroundBuilder: _dip),
    ),
    textButtonTheme: TextButtonThemeData(
      style: TextButton.styleFrom(
        animationDuration: fade,
        minimumSize: tap,
        textStyle: text.labelLarge,
      ).copyWith(shape: corner, foregroundBuilder: _dip),
    ),
    iconButtonTheme: IconButtonThemeData(
      style: IconButton.styleFrom(
        animationDuration: fade,
        minimumSize: tap,
        foregroundColor: p.ink,
      ).copyWith(
        // Round at rest, squarer under the finger.
        shape: _morph(24, 16, 12),
        foregroundBuilder: _dip,
      ),
    ),
    inputDecorationTheme: InputDecorationTheme(
      filled: true,
      fillColor: p.alt,
      border: OutlineInputBorder(
        borderRadius: BorderRadius.circular(Radii.tile),
        borderSide: BorderSide.none,
      ),
      focusedBorder: OutlineInputBorder(
        borderRadius: BorderRadius.circular(Radii.tile),
        borderSide: BorderSide(color: p.primary, width: 2),
      ),
      contentPadding: const EdgeInsets.symmetric(
        horizontal: Gap.l,
        vertical: Gap.m,
      ),
    ),
    listTileTheme: ListTileThemeData(
      iconColor: p.ink,
      titleTextStyle: text.bodyLarge,
      subtitleTextStyle: text.bodyMedium?.copyWith(color: p.muted),
    ),
    progressIndicatorTheme: ProgressIndicatorThemeData(
      color: p.primary,
      linearTrackColor: p.alt,
      linearMinHeight: 6,
      borderRadius: BorderRadius.circular(Radii.pill),
    ),
    dialogTheme: DialogThemeData(
      backgroundColor: scheme.surfaceContainerHigh,
      shape: RoundedRectangleBorder(
        borderRadius: BorderRadius.circular(Radii.dialog),
      ),
    ),
    snackBarTheme: SnackBarThemeData(
      behavior: SnackBarBehavior.floating,
      backgroundColor: scheme.inverseSurface,
      contentTextStyle: text.bodyMedium?.copyWith(
        color: scheme.onInverseSurface,
      ),
      actionTextColor: scheme.inversePrimary,
      shape: RoundedRectangleBorder(
        borderRadius: BorderRadius.circular(Radii.tile),
      ),
    ),
    tooltipTheme: TooltipThemeData(
      waitDuration: const Duration(milliseconds: 500),
      textStyle: text.bodySmall?.copyWith(color: scheme.onInverseSurface),
    ),
    chipTheme: ChipThemeData(
      side: BorderSide.none,
      backgroundColor: scheme.surfaceContainer,
      selectedColor: scheme.secondaryContainer,
      shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(Radii.chip)),
    ),
    segmentedButtonTheme: SegmentedButtonThemeData(
      style: ButtonStyle(
        side: const WidgetStatePropertyAll(BorderSide.none),
        backgroundColor: WidgetStateProperty.resolveWith(
          (st) => st.contains(WidgetState.selected)
              ? scheme.primary
              : scheme.surfaceContainerHighest,
        ),
        // Same look as AleroSegments: the chosen one is filled with primary.
        foregroundColor: WidgetStateProperty.resolveWith(
          (st) => st.contains(WidgetState.selected)
              ? scheme.onPrimary
              : scheme.onSurface,
        ),
      ),
    ),
    navigationBarTheme: NavigationBarThemeData(
      backgroundColor: Colors.transparent,
      indicatorColor: p.alt,
      height: 68,
      elevation: 0,
      labelTextStyle: WidgetStatePropertyAll(text.labelMedium),
      iconTheme: WidgetStateProperty.resolveWith(
        (s) => IconThemeData(
          size: 22,
          color: s.contains(WidgetState.selected) ? p.ink : p.muted,
          fill: s.contains(WidgetState.selected) ? 1 : 0,
        ),
      ),
    ),
    pageTransitionsTheme: const PageTransitionsTheme(
      builders: {
        TargetPlatform.android: PredictiveBackPageTransitionsBuilder(),
        TargetPlatform.windows: IslandPageTransitionsBuilder(),
        TargetPlatform.linux: IslandPageTransitionsBuilder(),
      },
    ),
  );
}

WidgetStateProperty<OutlinedBorder> _morph(
  double rest,
  double hover,
  double down,
) => WidgetStateProperty.resolveWith(
  (s) => RoundedRectangleBorder(
    borderRadius: BorderRadius.circular(
      s.contains(WidgetState.pressed)
          ? down
          : s.contains(WidgetState.hovered)
          ? hover
          : rest,
    ),
  ),
);

/// A button's icon and label sink a little while it is pressed.
Widget _dip(BuildContext context, Set<WidgetState> states, Widget? child) =>
    AnimatedScale(
      scale: states.contains(WidgetState.pressed) ? .92 : 1,
      duration: QollqeMotion.micro(context, Fluent.d167),
      curve: Fluent.enter,
      child: child,
    );

extension PaletteOf on BuildContext {
  Palette get pal => Theme.of(this).extension<Palette>()!;
}

/// The handle of every bar: a small accent dot that grows a little while it is held.
class DotThumb extends SliderComponentShape {
  const DotThumb();

  static const _radius = 6.0;

  @override
  Size getPreferredSize(bool enabled, bool discrete) =>
      const Size.fromRadius(_radius);

  @override
  void paint(
    PaintingContext context,
    Offset center, {
    required Animation<double> activationAnimation,
    required Animation<double> enableAnimation,
    required bool isDiscrete,
    required TextPainter labelPainter,
    required RenderBox parentBox,
    required SliderThemeData sliderTheme,
    required TextDirection textDirection,
    required double value,
    required double textScaleFactor,
    required Size sizeWithOverflow,
  }) {
    context.canvas.drawCircle(
      center,
      4 + 2 * activationAnimation.value,
      Paint()
        ..color = Color.lerp(
          sliderTheme.disabledThumbColor,
          sliderTheme.thumbColor,
          enableAnimation.value,
        )!,
    );
  }
}
