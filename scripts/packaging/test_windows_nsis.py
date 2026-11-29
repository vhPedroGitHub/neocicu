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

    def test_rejects_invalid_tag(self):
        with self.assertRaisesRegex(ValueError, "tag must have"):
            windows_nsis.build(self.binaries, self.root / "out.exe", "latest", "makensis")

    def test_compiles_with_isolated_staging_and_explicit_payload(self):
        output = self.root / "out.exe"

        def fake_makensis(command, cwd, check):
            self.assertTrue(Path(cwd, "payload", "neocicu.exe").is_file())
            self.assertIn(f"/DOUTPUT={output.resolve()}", command)
            self.assertTrue(any(item.startswith("/DPAYLOAD=") for item in command))
            self.assertIn("/DVERSION=1.2.3", command)
            output.write_bytes(b"unsigned fixture installer")

        with patch.object(windows_nsis.subprocess, "run", side_effect=fake_makensis):
            windows_nsis.build(self.binaries, output, "v1.2.3", "makensis")
        self.assertGreater(output.stat().st_size, 0)
        self.assertFalse(any(self.root.glob("neocicu-nsis-*")))


if __name__ == "__main__":
    unittest.main()
