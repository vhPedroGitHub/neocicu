"""Unit tests for the bounded Windows NSIS packaging helper."""

import importlib.util
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

SCRIPT = Path(__file__).with_name("windows-nsis.py")
SPEC = importlib.util.spec_from_file_location("windows_nsis", SCRIPT)
assert SPEC and SPEC.loader
windows_nsis = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(windows_nsis)


def pe_fixture(machine=0x8664):
    data = bytearray(72)
    data[:2] = b"MZ"
    data[0x3C:0x40] = (64).to_bytes(4, "little")
    data[64:68] = b"PE\0\0"
    data[68:70] = machine.to_bytes(2, "little")
    return bytes(data)


class WindowsNsisTests(unittest.TestCase):
    def setUp(self):
        self.temporary = tempfile.TemporaryDirectory()
        self.addCleanup(self.temporary.cleanup)
        self.root = Path(self.temporary.name)
        self.binaries = self.root / "input"
        self.binaries.mkdir()
        for name in windows_nsis.PAYLOAD_FILES:
            contents = pe_fixture() if name.endswith(".exe") else b"fixture"
            (self.binaries / name).write_bytes(contents)

    def test_rejects_missing_input(self):
        (self.binaries / "neocicu-mcp.exe").unlink()
        with self.assertRaisesRegex(ValueError, "missing, empty, or non-regular"):
            windows_nsis.validate_inputs(self.binaries)

    def test_rejects_non_pe_executable(self):
        (self.binaries / "neocicu.exe").write_bytes(b"not a PE")
        with self.assertRaisesRegex(ValueError, "MZ header"):
            windows_nsis.validate_inputs(self.binaries)

    def test_rejects_non_x64_executable(self):
        (self.binaries / "neocicu.exe").write_bytes(pe_fixture(machine=0x014C))
        with self.assertRaisesRegex(ValueError, "not x86_64"):
            windows_nsis.validate_inputs(self.binaries)

    def test_rejects_symlinked_input(self):
        target = self.root / "outside.exe"
        target.write_bytes(b"MZexternal")
        (self.binaries / "neocicu.exe").unlink()
        (self.binaries / "neocicu.exe").symlink_to(target)
        with self.assertRaisesRegex(ValueError, "non-regular"):
            windows_nsis.validate_inputs(self.binaries)

    def test_refuses_existing_output_before_invoking_compiler(self):
        output = self.root / "existing.exe"
        output.write_bytes(b"preserve")
        with patch.object(windows_nsis.subprocess, "run") as run:
            with self.assertRaisesRegex(ValueError, "refusing to overwrite"):
                windows_nsis.build(self.binaries, output, "v1.2.3", "makensis")
            run.assert_not_called()
        self.assertEqual(output.read_bytes(), b"preserve")

    def test_refuses_dangling_output_symlink_without_following_it(self):
        output = self.root / "installer.exe"
        target = self.root / "outside.exe"
        try:
            output.symlink_to(target)
        except (OSError, NotImplementedError) as error:
            self.skipTest(f"symlinks unavailable: {error}")
        with patch.object(windows_nsis.subprocess, "run") as run:
            with self.assertRaisesRegex(ValueError, "refusing to overwrite"):
                windows_nsis.build(self.binaries, output, "v1.2.3", "makensis")
            run.assert_not_called()
        self.assertTrue(output.is_symlink())
        self.assertFalse(target.exists())

    def test_resolves_output_parent_symlink_but_not_final_component(self):
        real_parent = self.root / "real-output"
        alias_parent = self.root / "output-alias"
        real_parent.mkdir()
        try:
            alias_parent.symlink_to(real_parent, target_is_directory=True)
        except (OSError, NotImplementedError) as error:
            self.skipTest(f"directory symlinks unavailable: {error}")
        output = alias_parent / "installer.exe"

        def fake_makensis(command, cwd, check):
            staged = Path(next(item.removeprefix("/DOUTPUT=") for item in command if item.startswith("/DOUTPUT=")))
            staged.write_bytes(b"compiled installer")

        with patch.object(windows_nsis.subprocess, "run", side_effect=fake_makensis):
            windows_nsis.build(self.binaries, output, "v1.2.3", "makensis")
        self.assertTrue((real_parent / "installer.exe").is_file())
        self.assertEqual((alias_parent / "installer.exe").read_bytes(), b"compiled installer")

    def test_rejects_invalid_tag(self):
        with self.assertRaisesRegex(ValueError, "tag must have"):
            windows_nsis.build(self.binaries, self.root / "out.exe", "latest", "makensis")

    def test_template_preflights_before_writes_and_uses_bounded_uninstall(self):
        template = SCRIPT.with_name("neocicu.nsi").read_text(encoding="utf-8")
        install_section = template.split('Section "Install"', 1)[1].split("SectionEnd", 1)[0]
        self.assertLess(install_section.index("!insertmacro PreflightInstall"), install_section.index("CreateDirectoryW"))
        self.assertNotIn("RMDir /r", template)
        self.assertNotIn("WriteReg", template)
        self.assertNotIn("DeleteReg", template)
        self.assertNotIn('Delete "$INSTDIR\\neocicu.exe"', template)
        self.assertNotIn('Delete "$INSTDIR\\README.md"', template)
        self.assertNotIn('File "${PAYLOAD}\\remove-owned-shortcut.ps1"', template)
        self.assertIn('!include "${HELPER_EMBED_NSH}"', template)
        helper = SCRIPT.with_name("remove-owned-shortcut.ps1").read_text(encoding="utf-8")
        self.assertIn("$expectedDigest.Trim().ToLowerInvariant() -eq $actualDigest", helper)
        self.assertIn("$link.TargetPath", helper)
        self.assertIn("SetFileInformationByHandle", helper)
        self.assertIn("FILE_FLAG_OPEN_REPARSE_POINT", helper)
        self.assertIn("DeleteByHandle($shortcut)", helper)
        self.assertIn("DeleteByHandle($menu)", helper)
        self.assertIn("Assert-ContainedFile $handle $name $canonicalRoot", helper)
        self.assertIn("FILE_SHARE_READ,", helper)
        uninstall_section = template.split('Section "Uninstall"', 1)[1]
        self.assertNotIn('Delete "$INSTDIR\\', uninstall_section)
        self.assertNotIn('RMDir "$INSTDIR"', uninstall_section)
        self.assertIn('"uninstall.exe"', helper)
        self.assertIn("DeleteByHandle($root)", helper)

    def test_compiles_with_isolated_staging_and_explicit_payload(self):
        output = self.root / "out.exe"

        def fake_makensis(command, cwd, check):
            self.assertTrue(Path(cwd, "payload", "neocicu.exe").is_file())
            helper_include = Path(next(item.removeprefix("/DHELPER_EMBED_NSH=") for item in command if item.startswith("/DHELPER_EMBED_NSH=")))
            self.assertTrue(helper_include.is_file())
            self.assertIn("FileWriteUTF16LE", helper_include.read_text(encoding="ascii"))
            staged = Path(next(item.removeprefix("/DOUTPUT=") for item in command if item.startswith("/DOUTPUT=")))
            self.assertTrue(any(item.startswith("/DPAYLOAD=") for item in command))
            self.assertIn("/DVERSION=1.2.3", command)
            staged.write_bytes(b"unsigned fixture installer")

        with patch.object(windows_nsis.subprocess, "run", side_effect=fake_makensis):
            windows_nsis.build(self.binaries, output, "v1.2.3", "makensis")
        self.assertGreater(output.stat().st_size, 0)
        self.assertFalse(any(self.root.glob(".neocicu-nsis-*")))

    def test_does_not_overwrite_output_created_during_compilation(self):
        output = self.root / "out.exe"

        def fake_makensis(command, cwd, check):
            staged = Path(next(item.removeprefix("/DOUTPUT=") for item in command if item.startswith("/DOUTPUT=")))
            staged.write_bytes(b"compiled installer")
            output.write_bytes(b"concurrent user's file")

        with patch.object(windows_nsis.subprocess, "run", side_effect=fake_makensis):
            with self.assertRaisesRegex(ValueError, "created during packaging"):
                windows_nsis.build(self.binaries, output, "v1.2.3", "makensis")
        self.assertEqual(output.read_bytes(), b"concurrent user's file")


if __name__ == "__main__":
    unittest.main()
