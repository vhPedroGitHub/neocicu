# Windows NSIS smoke test (disposable CI)

Run only on a disposable `windows-latest` runner with `contents: read`, no
secrets, no signing, and no release or artifact publication. Build or provide
the three x86_64 Windows `.exe` files and copy `LICENSE` and `README.md` into
one input directory. The installer is fresh-install-only: it refuses any
existing install directory or Neocicu Start Menu folder, including for GUI
directory selection and silent `/D=...`; it does not upgrade, repair, relocate,
or support parallel installs. The selected install directory's parent must
already exist. The same section preflight runs after the GUI directory page or
for the silent `/D` path. The packager refuses an existing or symlinked final
output path, builds in a same-volume staging directory, and publishes without
overwriting a path created concurrently; symlinked parent directories resolve
to their canonical destination. Install NSIS on the runner, then run:

```powershell
python scripts/packaging/windows-nsis.py `
  --bin-dir $env:RUNNER_TEMP\neocicu-input `
  --output $env:RUNNER_TEMP\neocicu-setup.exe `
  --tag v0.1.0
```

Check the output with `makensis`'s successful exit status and `Get-Item`; do
not treat compilation as installer execution. For an end-to-end smoke, use a
disposable Windows VM/runner account. Verify that both an occupied `/D` path
(including preexisting `README.md` and `LICENSE`) and a preexisting Start Menu
link are rejected without changing their bytes. Then install to a fresh
temporary per-user location, verify the payload, docs, CLI output, and shortcut,
and uninstall. Confirm installed known files and the owned shortcut are
removed, an in-directory sentinel remains, and a replaced unrelated shortcut
survives uninstall. The uninstaller checks both the shortcut's saved SHA-256
and target while holding a delete/write-denying handle, then unlinks through
that same handle; if it cannot prove ownership, it leaves the link in place.
The ownership helper is embedded in the installer and uninstaller, not loaded
from the mutable install directory.
Ownership is content-based, so a byte-identical replacement with the same
target cannot be distinguished from the original link.

Before any uninstall deletion, the embedded helper opens the install directory
and Start Menu directory without sharing write/delete access, and all known
payload files without following reparse points; it verifies canonical
resolved paths remain under the recorded install directory, and holds the
validated file handles through deletion. Unknown files and unsafe/replaced
known paths are preserved. A failure after writes may leave a partial fresh
install for manual inspection; there is no rollback,
upgrade, relocation, registry integration, signing, or automatic cleanup of
user data. A changed/corrupt shortcut or unavailable PowerShell helper is
preserved rather than guessed at; if the embedded helper cannot run, uninstall
fails closed before deleting payloads. Known payload filenames are removed
from the exclusive install directory; unknown files are never recursively
deleted. An empty Start Menu folder may remain. No elevation prompt or system
registry entry is used. Remove the VM/runner rather than relying on that
environment for real work. The NSIS installer is unsigned.

The uninstaller executable itself is not unlinked by PowerShell while running.
NSIS uses its normal temporary self-copy for uninstall and the native `Delete`
instruction removes the installed `uninstall.exe` after the helper exits. A
native Windows CI smoke is required to verify that behavior. The held directory
handles deny write/delete sharing to prevent parent-directory replacement
during helper operations; this contention behavior should also be exercised on
Windows when changing the helper.
