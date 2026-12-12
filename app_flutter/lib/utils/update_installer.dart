import 'dart:async';
import 'dart:io';

import 'package:crypto/crypto.dart';

import 'update_checker.dart';

/// A download that failed, or whose bytes did not match the published
/// SHA-256 (the file is deleted then).
class UpdateDownloadException implements Exception {
  const UpdateDownloadException(this.message);

  final String message;

  @override
  String toString() => 'UpdateDownloadException: $message';
}

/// Installs a release from inside the app: downloads the Windows installer,
/// checks it against the SHA-256 GitHub publishes for it, and runs it.
abstract class UpdateInstaller {
  /// Whether this copy can update itself. Only a Windows install made by the
  /// Inno Setup installer can; the portable zip, Linux and macOS open the
  /// release page instead.
  bool get supported;

  /// Downloads the installer of [info], reporting progress from 0 to 1.
  Future<File> download(
    UpdateInfo info, {
    required void Function(double progress) onProgress,
  });

  /// Starts [installer] detached. It installs silently (a progress window,
  /// no wizard pages), closes ComicRD if it is still running, and opens it
  /// again when it has finished.
  Future<void> launch(File installer);
}

/// The real [UpdateInstaller]; everything that touches the machine can be
/// swapped for tests.
class WindowsUpdateInstaller implements UpdateInstaller {
  WindowsUpdateInstaller({
    String? executable,
    Directory? tempDir,
    HttpClient Function()? httpClient,
    bool? isWindows,
  }) : _executable = executable ?? Platform.resolvedExecutable,
       _tempDir = tempDir ?? Directory.systemTemp,
       _httpClient = httpClient ?? HttpClient.new,
       _isWindows = isWindows ?? Platform.isWindows;

  final String _executable;
  final Directory _tempDir;
  final HttpClient Function() _httpClient;
  final bool _isWindows;

  static const _idleTimeout = Duration(seconds: 30);

  /// Checked once: the install does not move while the app runs.
  @override
  late final bool supported =
      _isWindows && isInstalledCopy(File(_executable).parent);

  /// Inno Setup leaves its uninstaller (`unins000.exe`) next to the app; a
  /// portable copy has none.
  static bool isInstalledCopy(Directory appDir) {
    final uninstaller = RegExp(r'^unins\d{3}\.exe$', caseSensitive: false);
    try {
      return appDir.listSync().whereType<File>().any(
        (file) => uninstaller.hasMatch(file.uri.pathSegments.last),
      );
    } on FileSystemException {
      return false;
    }
  }

  /// Folder the installer is downloaded to; emptied before each download so
  /// old installers do not pile up.
  Directory get downloadDir =>
      Directory('${_tempDir.path}${Platform.pathSeparator}comicrd-update');

  @override
  Future<File> download(
    UpdateInfo info, {
    required void Function(double progress) onProgress,
  }) async {
    final expected = info.installerSha256;
    if (expected == null || info.installerName.isEmpty) {
      throw const UpdateDownloadException('the release has no checksum');
    }
    final dir = downloadDir;
    try {
      if (dir.existsSync()) dir.deleteSync(recursive: true);
    } on FileSystemException {
      // A previous installer that is still open; overwrite what we can.
    }
    dir.createSync(recursive: true);
    final file = File(
      '${dir.path}${Platform.pathSeparator}${info.installerName}',
    );

    final client = _httpClient();
    try {
      final request = await client
          .getUrl(Uri.parse(info.downloadUrl))
          .timeout(_idleTimeout);
      final response = await request.close().timeout(_idleTimeout);
      if (response.statusCode != HttpStatus.ok) {
        throw UpdateDownloadException('HTTP ${response.statusCode}');
      }
      final total = response.contentLength > 0
          ? response.contentLength
          : info.installerSize;
      final digest = _DigestSink();
      final hasher = sha256.startChunkedConversion(digest);
      final sink = file.openWrite();
      var received = 0;
      try {
        await for (final chunk in response.timeout(_idleTimeout)) {
          sink.add(chunk);
          hasher.add(chunk);
          received += chunk.length;
          if (total > 0) onProgress((received / total).clamp(0.0, 1.0));
        }
      } finally {
        await sink.close();
      }
      hasher.close();
      if (digest.value.toString() != expected) {
        throw const UpdateDownloadException('checksum mismatch');
      }
      onProgress(1);
      return file;
    } catch (error) {
      if (file.existsSync()) {
        try {
          file.deleteSync();
        } on FileSystemException {
          // Left in the temp folder; the next download empties it.
        }
      }
      if (error is UpdateDownloadException) rethrow;
      throw UpdateDownloadException(error.toString());
    } finally {
      client.close(force: true);
    }
  }

  /// Arguments for a silent Inno Setup run. `/RELAUNCH=1` is read by the
  /// installer script, which opens ComicRD again once the files are in.
  static List<String> installerArguments(String logPath) => [
    '/SILENT',
    '/SUPPRESSMSGBOXES',
    '/NORESTART',
    '/CLOSEAPPLICATIONS',
    '/RELAUNCH=1',
    '/LOG=$logPath',
  ];

  @override
  Future<void> launch(File installer) async {
    final log = '${installer.parent.path}${Platform.pathSeparator}install.log';
    await Process.start(
      installer.path,
      installerArguments(log),
      mode: ProcessStartMode.detached,
    );
  }
}

class _DigestSink implements Sink<Digest> {
  Digest? _value;

  Digest get value => _value!;

  @override
  void add(Digest data) => _value = data;

  @override
  void close() {}
}
