import 'dart:io';

import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:window_manager/window_manager.dart';

import '../utils/update_checker.dart';
import '../utils/update_installer.dart';

enum UpdateStatus {
  idle,
  checking,
  available,
  upToDate,
  error,

  /// The installer is being downloaded and checked ([UpdateState.progress]).
  downloading,

  /// The installer is downloaded and verified; installing restarts the app.
  ready,
  downloadFailed,
}

class UpdateState {
  const UpdateState({
    this.status = UpdateStatus.idle,
    this.info,
    this.progress = 0,
    this.installer,
    this.prompted = false,
  });

  final UpdateStatus status;
  final UpdateInfo? info;

  /// Download progress, 0 to 1.
  final double progress;

  /// The verified installer, once [status] is [UpdateStatus.ready].
  final File? installer;

  /// Whether the "ready to install" dialog was already shown for [installer].
  final bool prompted;

  UpdateState copyWith({
    UpdateStatus? status,
    UpdateInfo? info,
    double? progress,
    File? installer,
    bool? prompted,
  }) => UpdateState(
    status: status ?? this.status,
    info: info ?? this.info,
    progress: progress ?? this.progress,
    installer: installer ?? this.installer,
    prompted: prompted ?? this.prompted,
  );
}

/// The release lookup; tests override it to avoid the network.
final updateCheckerProvider = Provider<Future<UpdateInfo?> Function()>(
  (ref) => UpdateChecker.check,
);

/// Downloads and runs the installer; tests override it.
final updateInstallerProvider = Provider<UpdateInstaller>(
  (ref) => WindowsUpdateInstaller(),
);

/// Closes the app the way the window's close button does, so the shell's
/// bounded cleanup (reader progress, bridge shutdown) still runs.
final appCloserProvider = Provider<Future<void> Function()>(
  (ref) =>
      () async => WindowManager.instance.getCurrent()?.close(),
);

class UpdateNotifier extends Notifier<UpdateState> {
  @override
  UpdateState build() => const UpdateState();

  /// Whether the available update can be installed from inside the app.
  bool get canInstall =>
      state.info?.installerSha256 != null &&
      ref.read(updateInstallerProvider).supported;

  Future<void> checkForUpdates() async {
    state = state.copyWith(status: UpdateStatus.checking);
    final info = await ref.read(updateCheckerProvider)();
    if (!ref.mounted) return;
    if (info != null) {
      state = UpdateState(status: UpdateStatus.available, info: info);
    } else {
      state = state.copyWith(status: UpdateStatus.upToDate);
    }
  }

  /// Downloads and verifies the installer of the available update.
  Future<void> download() async {
    final info = state.info;
    if (info == null || state.status == UpdateStatus.downloading) return;
    state = UpdateState(status: UpdateStatus.downloading, info: info);
    try {
      final installer = await ref
          .read(updateInstallerProvider)
          .download(
            info,
            onProgress: (progress) {
              if (ref.mounted && state.status == UpdateStatus.downloading) {
                state = state.copyWith(progress: progress);
              }
            },
          );
      if (!ref.mounted) return;
      state = UpdateState(
        status: UpdateStatus.ready,
        info: info,
        progress: 1,
        installer: installer,
      );
    } catch (_) {
      if (!ref.mounted) return;
      state = UpdateState(status: UpdateStatus.downloadFailed, info: info);
    }
  }

  /// Records that the "ready to install" dialog was shown.
  void markPrompted() {
    state = state.copyWith(prompted: true);
  }

  /// Starts the installer and closes the app; the installer opens ComicRD
  /// again when it is done.
  Future<void> installAndRestart() async {
    final installer = state.installer;
    if (state.status != UpdateStatus.ready || installer == null) return;
    try {
      await ref.read(updateInstallerProvider).launch(installer);
    } catch (_) {
      if (ref.mounted) {
        state = UpdateState(
          status: UpdateStatus.downloadFailed,
          info: state.info,
        );
      }
      return;
    }
    await ref.read(appCloserProvider)();
  }

  void dismiss() {
    state = const UpdateState(status: UpdateStatus.idle);
  }
}

final updateProvider = NotifierProvider<UpdateNotifier, UpdateState>(
  UpdateNotifier.new,
);
