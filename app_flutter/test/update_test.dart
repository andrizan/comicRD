import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:comicrd_flutter/state/update_state.dart';
import 'package:comicrd_flutter/utils/update_checker.dart';
import 'package:comicrd_flutter/utils/update_installer.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';

import 'support/fake_update_installer.dart';

Map<String, dynamic> _release({
  String tag = 'v2.9.0',
  bool installer = true,
  String notes = 'Fixes',
  String? digest =
      'sha256:8A13B81815F80AADE12F775FCEE33EABE42B19F96C913D0DE0000B43EC454AAA',
}) {
  return {
    'tag_name': tag,
    'body': notes,
    'html_url': 'https://github.com/andrizan/comicRD/releases/tag/$tag',
    'assets': [
      {
        'name': 'comicrd-linux-x86_64.tar.gz',
        'browser_download_url': 'https://example.invalid/linux.tar.gz',
      },
      if (installer)
        {
          'name': 'comicrd-2.9.0-windows-x86_64-setup.exe',
          'browser_download_url': 'https://example.invalid/setup.exe',
          'size': 15239537,
          'digest': digest,
        },
    ],
  };
}

void main() {
  group('UpdateChecker.isNewer', () {
    test('compares segment by segment', () {
      expect(UpdateChecker.isNewer('2.9.0', '2.8.3'), isTrue);
      expect(UpdateChecker.isNewer('2.8.3', '2.8.3'), isFalse);
      expect(UpdateChecker.isNewer('2.8.2', '2.8.3'), isFalse);
      expect(UpdateChecker.isNewer('3.0.0', '2.99.99'), isTrue);
    });

    test('treats missing and non-numeric segments as zero', () {
      expect(UpdateChecker.isNewer('2.9', '2.8.3'), isTrue);
      expect(UpdateChecker.isNewer('2.8.3.1', '2.8.3'), isTrue);
      expect(UpdateChecker.isNewer('2.8.3-beta', '2.8.3'), isFalse);
    });
  });

  group('UpdateChecker.parseRelease', () {
    test('returns the update when a newer installer release exists', () {
      final info = UpdateChecker.parseRelease(
        _release(),
        currentVersion: '2.8.3',
      );

      expect(info, isNotNull);
      expect(info!.latestVersion, '2.9.0');
      expect(info.downloadUrl, 'https://example.invalid/setup.exe');
      expect(info.releaseNotes, 'Fixes');
      expect(info.releaseUrl, contains('v2.9.0'));
    });

    test('returns null when already up to date', () {
      expect(
        UpdateChecker.parseRelease(_release(), currentVersion: '2.9.0'),
        isNull,
      );
    });

    test('reads the installer name, size and SHA-256', () {
      final info = UpdateChecker.parseRelease(
        _release(),
        currentVersion: '2.8.3',
      )!;

      expect(info.installerName, 'comicrd-2.9.0-windows-x86_64-setup.exe');
      expect(info.installerSize, 15239537);
      expect(
        info.installerSha256,
        '8a13b81815f80aade12f775fcee33eabe42b19f96c913d0de0000b43ec454aaa',
      );
    });

    test(
      'leaves the checksum out when the digest is missing or not SHA-256',
      () {
        for (final digest in [null, 'md5:abc', 'sha256:xyz']) {
          final info = UpdateChecker.parseRelease(
            _release(digest: digest),
            currentVersion: '2.8.3',
          )!;
          expect(info.installerSha256, isNull, reason: '$digest');
        }
      },
    );

    test('returns null without an installer asset or tag', () {
      expect(
        UpdateChecker.parseRelease(
          _release(installer: false),
          currentVersion: '1.0.0',
        ),
        isNull,
      );
      expect(
        UpdateChecker.parseRelease(_release(tag: ''), currentVersion: '1.0.0'),
        isNull,
      );
    });
  });

  group('UpdateNotifier', () {
    test('reports an available update, then dismisses it', () async {
      final container = ProviderContainer(
        overrides: [
          updateCheckerProvider.overrideWithValue(
            () async => const UpdateInfo(
              latestVersion: '9.9.9',
              downloadUrl: 'https://example.invalid/setup.exe',
              releaseNotes: '',
              releaseUrl: '',
            ),
          ),
        ],
      );
      addTearDown(container.dispose);

      final check = container.read(updateProvider.notifier).checkForUpdates();
      expect(container.read(updateProvider).status, UpdateStatus.checking);
      await check;

      expect(container.read(updateProvider).status, UpdateStatus.available);
      expect(container.read(updateProvider).info?.latestVersion, '9.9.9');

      container.read(updateProvider.notifier).dismiss();
      expect(container.read(updateProvider).status, UpdateStatus.idle);
      expect(container.read(updateProvider).info, isNull);
    });

    test('reports up to date when the lookup finds nothing', () async {
      final container = ProviderContainer(
        overrides: [updateCheckerProvider.overrideWithValue(() async => null)],
      );
      addTearDown(container.dispose);

      await container.read(updateProvider.notifier).checkForUpdates();

      expect(container.read(updateProvider).status, UpdateStatus.upToDate);
    });

    test('downloads, then restarts into the update when asked', () async {
      final installer = FakeUpdateInstaller();
      var closed = 0;
      final container = ProviderContainer(
        overrides: [
          updateCheckerProvider.overrideWithValue(
            () async => installableUpdate,
          ),
          updateInstallerProvider.overrideWithValue(installer),
          appCloserProvider.overrideWithValue(() async => closed++),
        ],
      );
      addTearDown(container.dispose);
      final notifier = container.read(updateProvider.notifier);
      await notifier.checkForUpdates();
      expect(notifier.canInstall, isTrue);

      installer.gate = Completer<void>();
      final download = notifier.download();
      expect(container.read(updateProvider).status, UpdateStatus.downloading);
      expect(container.read(updateProvider).progress, 0.5);
      installer.gate!.complete();
      await download;

      final ready = container.read(updateProvider);
      expect(ready.status, UpdateStatus.ready);
      expect(ready.installer, installer.installerFile);
      expect(ready.prompted, isFalse);

      await notifier.installAndRestart();
      expect(installer.launched, [installer.installerFile.path]);
      expect(closed, 1);
    });

    test('a failed download can be retried', () async {
      final container = ProviderContainer(
        overrides: [
          updateCheckerProvider.overrideWithValue(
            () async => installableUpdate,
          ),
          updateInstallerProvider.overrideWithValue(
            FakeUpdateInstaller(failDownload: true),
          ),
        ],
      );
      addTearDown(container.dispose);
      final notifier = container.read(updateProvider.notifier);
      await notifier.checkForUpdates();

      await notifier.download();

      final state = container.read(updateProvider);
      expect(state.status, UpdateStatus.downloadFailed);
      expect(state.info, installableUpdate);
      expect(state.installer, isNull);
    });

    test('installs only where the app can update itself', () async {
      final container = ProviderContainer(
        overrides: [
          updateCheckerProvider.overrideWithValue(
            () async => installableUpdate,
          ),
          updateInstallerProvider.overrideWithValue(
            FakeUpdateInstaller(supported: false),
          ),
        ],
      );
      addTearDown(container.dispose);
      await container.read(updateProvider.notifier).checkForUpdates();

      expect(container.read(updateProvider.notifier).canInstall, isFalse);
    });
  });

  group('WindowsUpdateInstaller', () {
    late Directory temp;
    late HttpServer server;
    late List<int> served;
    late int status;

    setUp(() async {
      temp = await Directory.systemTemp.createTemp('comicrd-update-test');
      served = utf8.encode('test');
      status = HttpStatus.ok;
      server = await HttpServer.bind(InternetAddress.loopbackIPv4, 0);
      server.listen((request) {
        request.response
          ..statusCode = status
          ..contentLength = served.length
          ..add(served);
        request.response.close();
      });
    });

    tearDown(() async {
      await server.close(force: true);
      if (temp.existsSync()) temp.deleteSync(recursive: true);
    });

    UpdateInfo infoFor(String sha256) => UpdateInfo(
      latestVersion: '9.9.9',
      downloadUrl: 'http://127.0.0.1:${server.port}/setup.exe',
      releaseNotes: '',
      releaseUrl: '',
      installerName: 'comicrd-9.9.9-windows-x86_64-setup.exe',
      installerSize: served.length,
      installerSha256: sha256,
    );

    test('keeps a download whose SHA-256 matches', () async {
      final installer = WindowsUpdateInstaller(tempDir: temp);
      final progress = <double>[];

      final file = await installer.download(
        infoFor(installableUpdate.installerSha256!),
        onProgress: progress.add,
      );

      expect(file.readAsStringSync(), 'test');
      expect(file.parent.path, installer.downloadDir.path);
      expect(progress.last, 1);
    });

    test('deletes a download whose SHA-256 does not match', () async {
      final installer = WindowsUpdateInstaller(tempDir: temp);
      served = utf8.encode('tampered');

      await expectLater(
        installer.download(
          infoFor(installableUpdate.installerSha256!),
          onProgress: (_) {},
        ),
        throwsA(isA<UpdateDownloadException>()),
      );
      expect(installer.downloadDir.listSync(), isEmpty);
    });

    test('fails on an HTTP error and without a checksum', () async {
      final installer = WindowsUpdateInstaller(tempDir: temp);
      status = HttpStatus.notFound;
      await expectLater(
        installer.download(
          infoFor(installableUpdate.installerSha256!),
          onProgress: (_) {},
        ),
        throwsA(isA<UpdateDownloadException>()),
      );
      await expectLater(
        installer.download(
          const UpdateInfo(
            latestVersion: '9.9.9',
            downloadUrl: 'https://example.invalid/setup.exe',
            releaseNotes: '',
            releaseUrl: '',
          ),
          onProgress: (_) {},
        ),
        throwsA(isA<UpdateDownloadException>()),
      );
    });

    test('is supported only for a Windows copy the installer put in place', () {
      final exe = File('${temp.path}${Platform.pathSeparator}ComicRD.exe')
        ..writeAsStringSync('');
      expect(
        WindowsUpdateInstaller(executable: exe.path, isWindows: true).supported,
        isFalse,
        reason: 'portable copy: no uninstaller',
      );

      File('${temp.path}${Platform.pathSeparator}unins000.exe')
          .writeAsStringSync('');
      expect(
        WindowsUpdateInstaller(executable: exe.path, isWindows: true).supported,
        isTrue,
      );
      expect(
        WindowsUpdateInstaller(
          executable: exe.path,
          isWindows: false,
        ).supported,
        isFalse,
      );
    });

    test('runs the installer silently and asks it to reopen ComicRD', () {
      expect(WindowsUpdateInstaller.installerArguments('C:\\t\\install.log'), [
        '/SILENT',
        '/SUPPRESSMSGBOXES',
        '/NORESTART',
        '/CLOSEAPPLICATIONS',
        '/RELAUNCH=1',
        '/LOG=C:\\t\\install.log',
      ]);
    });
  });
}
