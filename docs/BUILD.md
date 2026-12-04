# Build Alero

Run the commands below from the repository root.

Requirements: Flutter **3.47.8** (Dart 3.13.7), Rust stable, Java 17+, Android SDK with NDK **29.0.14206865**, and Visual Studio C++ desktop tools for Windows. Windows packaging also needs Inno Setup 6. Linux needs the GTK 3, appindicator and D-Bus development packages listed in `tools/build-linux.sh`, plus `rpm` for the `.rpm`.

```powershell
cargo fetch --locked
cargo test --locked --workspace
cd app
flutter pub get --enforce-lockfile
flutter analyze --no-pub
flutter test --no-pub
cd ..
./tools/build-android.ps1 -FlutterRoot C:/src/flutter
./tools/build-windows.ps1 -FlutterRoot C:/src/flutter
bash tools/build-linux.sh   # on Linux
```

The build scripts create packages and SHA-256 files in `dist/`. scrcpy is downloaded from its pinned upstream release and checked against its SHA-256 hash. Third-party notices and source licenses are bundled with both apps.

## Source layout

- `core/`: Rust pairing, TLS and resumable transfers.
- `daemon/`: tray service and native remote control for Windows and Linux.
- `app/`: Flutter UI, Kotlin Android integration, and the Windows and Linux runners.
- `tools/`, `packaging/`: build scripts, installer and notices.
