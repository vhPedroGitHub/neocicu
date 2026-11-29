# Windows NSIS smoke test (disposable CI)

Run only on a disposable `windows-latest` runner with `contents: read`, no
secrets, no signing, and no release or artifact publication. Build or provide
the three x86_64 Windows `.exe` files and copy `LICENSE` and `README.md` into
one input directory. Install NSIS on the runner, then run:

```powershell
python scripts/packaging/windows-nsis.py `
  --bin-dir $env:RUNNER_TEMP\neocicu-input `
  --output $env:RUNNER_TEMP\neocicu-setup.exe `
  --tag v0.1.0
```

Check the output with `makensis`'s successful exit status and `Get-Item`; do
not treat compilation as installer execution. For an end-to-end smoke, use a
disposable Windows VM/runner account: install to a temporary per-user location,
verify the three binaries, docs, and Start Menu shortcut, create an unrelated
sentinel file in the install directory, then uninstall. Confirm the listed
payload and shortcut are removed, the sentinel remains (so the non-empty
directory is preserved), and no elevation prompt or system registry entry was
used. Remove the VM/runner rather than relying on that environment for real
work. The NSIS installer is unsigned.
