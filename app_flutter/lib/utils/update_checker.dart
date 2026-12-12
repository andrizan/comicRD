import 'dart:convert';
import 'dart:io';

import 'package:package_info_plus/package_info_plus.dart';

class UpdateInfo {
  const UpdateInfo({
    required this.latestVersion,
    required this.downloadUrl,
    required this.releaseNotes,
    required this.releaseUrl,
    this.installerName = '',
    this.installerSize = 0,
    this.installerSha256,
  });

  final String latestVersion;

  /// The Windows installer (`*setup*.exe`) of the release.
  final String downloadUrl;
  final String releaseNotes;
  final String releaseUrl;
  final String installerName;
  final int installerSize;

  /// Lower-case hex SHA-256 GitHub publishes for the installer, or null when
  /// the release has none: then the app does not install it by itself.
  final String? installerSha256;
}

class UpdateChecker {
  static const _repo = 'andrizan/comicRD';
  static const _apiUrl = 'https://api.github.com/repos/$_repo/releases/latest';

  /// Fetches the latest GitHub release; null when offline, on a non-200
  /// response, without a Windows installer asset, or when already current.
  static Future<UpdateInfo?> check() async {
    try {
      final client = HttpClient()
        ..connectionTimeout = const Duration(seconds: 10);
      final request = await client.getUrl(Uri.parse(_apiUrl));
      request.headers.set('Accept', 'application/vnd.github+json');
      final response = await request.close().timeout(
        const Duration(seconds: 15),
      );
      if (response.statusCode != 200) {
        client.close(force: false);
        return null;
      }

      final body = await response.transform(utf8.decoder).join();
      client.close(force: false);

      final current = await PackageInfo.fromPlatform();
      return parseRelease(
        jsonDecode(body) as Map<String, dynamic>,
        currentVersion: current.version,
      );
    } catch (_) {
      return null;
    }
  }

  /// Reads a GitHub release payload; returns an update only when it carries
  /// a `*setup*.exe` asset and its tag is newer than [currentVersion].
  static UpdateInfo? parseRelease(
    Map<String, dynamic> json, {
    required String currentVersion,
  }) {
    final tagName = (json['tag_name'] as String?)?.replaceFirst('v', '') ?? '';
    final releaseNotes = (json['body'] as String?) ?? '';
    final releaseUrl = (json['html_url'] as String?) ?? '';

    final assets = (json['assets'] as List?) ?? [];
    String? downloadUrl;
    var installerName = '';
    var installerSize = 0;
    String? installerSha256;
    for (final asset in assets) {
      final name = (asset['name'] as String?) ?? '';
      if (name.endsWith('.exe') && name.contains('setup')) {
        downloadUrl = asset['browser_download_url'] as String?;
        installerName = name;
        installerSize = (asset['size'] as num?)?.toInt() ?? 0;
        final digest = (asset['digest'] as String?) ?? '';
        final hex = digest.startsWith('sha256:')
            ? digest.substring('sha256:'.length).toLowerCase()
            : '';
        installerSha256 = RegExp(r'^[0-9a-f]{64}$').hasMatch(hex) ? hex : null;
        break;
      }
    }

    if (tagName.isEmpty || downloadUrl == null) return null;
    if (!isNewer(tagName, currentVersion)) return null;
    return UpdateInfo(
      latestVersion: tagName,
      downloadUrl: downloadUrl,
      releaseNotes: releaseNotes,
      releaseUrl: releaseUrl,
      installerName: installerName,
      installerSize: installerSize,
      installerSha256: installerSha256,
    );
  }

  /// Numeric, segment-wise comparison; missing or non-numeric segments
  /// count as 0, so `2.9` > `2.8.3` and `2.8.3-beta` == `2.8.3`.
  static bool isNewer(String latest, String current) {
    final latestSegments = latest.split('.').map(int.tryParse).toList();
    final currentSegments = current.split('.').map(int.tryParse).toList();
    final len = [
      latestSegments.length,
      currentSegments.length,
    ].reduce((a, b) => a > b ? a : b);
    for (var i = 0; i < len; i++) {
      final latestVal = i < latestSegments.length
          ? (latestSegments[i] ?? 0)
          : 0;
      final currentVal = i < currentSegments.length
          ? (currentSegments[i] ?? 0)
          : 0;
      if (latestVal > currentVal) return true;
      if (latestVal < currentVal) return false;
    }
    return false;
  }
}
