import 'dart:async';
import 'dart:io';

import 'package:comicrd_flutter/utils/update_checker.dart';
import 'package:comicrd_flutter/utils/update_installer.dart';

/// An in-memory [UpdateInstaller]: reports progress, hands back a fake file
/// (or fails), and records what was launched.
class FakeUpdateInstaller implements UpdateInstaller {
  FakeUpdateInstaller({this.supported = true, this.failDownload = false});

  @override
  final bool supported;
  final bool failDownload;

  /// Completes the download when set; otherwise it finishes at once.
  Completer<void>? gate;
  final List<double> progress = [];
  final List<String> launched = [];
  final File installerFile = File('fake-comicrd-setup.exe');

  @override
  Future<File> download(
    UpdateInfo info, {
    required void Function(double progress) onProgress,
  }) async {
    onProgress(0.5);
    progress.add(0.5);
    await gate?.future;
    if (failDownload) {
      throw const UpdateDownloadException('checksum mismatch');
    }
    onProgress(1);
    progress.add(1);
    return installerFile;
  }

  @override
  Future<void> launch(File installer) async {
    launched.add(installer.path);
  }
}

/// A release with a verifiable installer.
const installableUpdate = UpdateInfo(
  latestVersion: '9.9.9',
  downloadUrl: 'https://example.invalid/comicrd-9.9.9-windows-x86_64-setup.exe',
  releaseNotes: 'Faster scans',
  releaseUrl: 'https://example.invalid/release',
  installerName: 'comicrd-9.9.9-windows-x86_64-setup.exe',
  installerSize: 4,
  installerSha256:
      '9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08',
);
