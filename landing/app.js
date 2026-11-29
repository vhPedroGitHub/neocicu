// Neocicu landing — progressive enhancement.
// Core content works without JS. This detects OS, highlights the right download,
// and (best-effort) wires links to the latest GitHub Release assets.
(function () {
  'use strict';

  var REPO = 'vhPedroGitHub/neocicu';
  var RELEASES = 'https://github.com/' + REPO + '/releases';
  var LATEST = 'https://github.com/' + REPO + '/releases/latest';

  function osLabel() {
    var ua = (navigator.userAgent || '').toLowerCase();
    var plat = (navigator.platform || '').toLowerCase();
    var s = ua + ' ' + plat;
    if (s.indexOf('win') >= 0) return 'windows';
    if (s.indexOf('mac') >= 0 || s.indexOf('darwin') >= 0) {
      // Apple Silicon heuristic
      if (s.indexOf('arm') >= 0 || s.indexOf('aarch64') >= 0) return 'macos-arm';
      return 'macos-arm'; // default modern Mac
    }
    return 'linux';
  }

  function label(os) {
    return {
      windows: 'Get Windows archive',
      'macos-arm': 'Get macOS archive',
      'macos-intel': 'Get macOS archive',
      linux: 'Get Linux archive'
    }[os] || 'Get portable archive';
  }

  function setHref(id, url) {
    var el = document.getElementById(id);
    if (el && url) el.href = url;
  }

  // Static defaults point at Releases; OS detection just relabels the primary button.
  var os = osLabel();
  var primary = document.getElementById('download-primary');
  if (primary) {
    primary.setAttribute('data-os', os);
    primary.textContent = label(os);
    primary.href = LATEST;
  }

  // Best-effort: wire per-platform buttons to the latest release assets.
  fetch('https://api.github.com/repos/' + REPO + '/releases/latest', { headers: { Accept: 'application/vnd.github+json' } })
    .then(function (r) { return r.ok ? r.json() : null; })
    .then(function (rel) {
      if (!rel || !rel.tag_name) return;
      var tag = rel.tag_name;
      var base = 'https://github.com/' + REPO + '/releases/download/' + tag + '/';
      // artifact names produced by .github/workflows/release.yml
      setHref('dl-windows', base + 'neocicu-' + tag + '-windows-x86_64.tar.gz');
      setHref('dl-macos-arm', base + 'neocicu-' + tag + '-macos-aarch64.tar.gz');
      setHref('dl-macos-intel', base + 'neocicu-' + tag + '-macos-x86_64.tar.gz');
      setHref('dl-linux', base + 'neocicu-' + tag + '-linux-x86_64.tar.gz');
      var ver = document.getElementById('latest-version');
      if (ver) {
        ver.textContent = 'Latest: ' + tag + ' · Portable archives + SHA-256 + SBOM · ' +
          'No installers or signatures yet · ' + RELEASES;
      }
      // also rewire primary
      if (primary) {
        var map = { windows: 'neocicu-' + tag + '-windows-x86_64.tar.gz', 'macos-arm': 'neocicu-' + tag + '-macos-aarch64.tar.gz', 'macos-intel': 'neocicu-' + tag + '-macos-x86_64.tar.gz', linux: 'neocicu-' + tag + '-linux-x86_64.tar.gz' };
        primary.href = base + (map[os] || map.linux);
      }
    })
    .catch(function () { /* offline: keep static Releases links */ });
})();
