import 'package:flutter/services.dart';

/// Touch response, light enough to be felt only where something changes (a computer has none: it does nothing there).
/// Android's own "touch feedback" setting applies too. The end of a transfer has its own vibration (Cues.kt).
abstract final class Haptic {
  /// Ajustes › Sonidos y vibración (kept by the Hub).
  static bool on = true;

  /// Something chosen among others: a tab, a segment, a key.
  static void tick() {
    if (on) HapticFeedback.selectionClick();
  }

  /// Something switched or pressed.
  static void tap() {
    if (on) HapticFeedback.lightImpact();
  }

  /// A decision: send, accept.
  static void commit() {
    if (on) HapticFeedback.mediumImpact();
  }
}
