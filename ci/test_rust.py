"""Check that the Rust stages reject real defects in a small fixture crate."""

import os
from pathlib import Path
import subprocess
import tempfile
import unittest


RUNNER = Path(__file__).resolve().with_name("run.sh")


class RustGateTest(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        scratch = tempfile.TemporaryDirectory(dir=os.environ.get("LEASH_BUILD_ROOT") or None)
        cls.addClassCleanup(scratch.cleanup)
        cls.root = Path(scratch.name)
        cls.env = {
            **os.environ,
            "CARGO_TARGET_DIR": str(cls.root / "target"),
            "CARGO_INCREMENTAL": "0",
        }
        cls.source = cls.root / "src" / "lib.rs"
        cls.source.parent.mkdir()
        (cls.root / "Cargo.toml").write_text(
            '[package]\nname = "leash-ci-fixture"\nversion = "0.1.0"\n'
            'edition = "2021"\nlicense = "MIT"\n'
            '[lints.clippy]\ntodo = "deny"\n',
            encoding="utf-8",
        )
        cls.source.touch()
        cls.command("git", "init", "-q", check=True)
        cls.command("cargo", "generate-lockfile", "--offline", check=True)

    @classmethod
    def command(cls, *args, check=False):
        return subprocess.run(
            args, cwd=cls.root, env=cls.env, check=check, capture_output=True, text=True
        )

    def setUp(self):
        self.source.write_text("pub fn fixture() {}\n", encoding="utf-8")

    def assert_rejected(self, stage, diagnostic, *args):
        result = self.command(RUNNER, stage, *args)
        self.assertNotEqual(result.returncode, 0, f"{stage} accepted a planted defect")
        self.assertIn(
            diagnostic, result.stdout + result.stderr, f"{stage} failed for another reason"
        )

    def test_formatting(self):
        self.source.write_text("pub fn fixture( ){ }\n", encoding="utf-8")
        self.assert_rejected("fmt", "Diff in ")

    def test_warning_is_an_error(self):
        self.source.write_text(
            "pub fn fixture() {\n    let unused = 1;\n}\n", encoding="utf-8"
        )
        self.assert_rejected("lint", "unused variable")

    def test_unfinished_macro_is_an_error(self):
        self.source.write_text(
            "pub fn fixture() {\n    todo!();\n}\n", encoding="utf-8"
        )
        self.assert_rejected("lint", "clippy::todo")

    def test_dependency_policy(self):
        (self.root / "deny.toml").write_text(
            '[licenses]\nallow = ["MIT"]\n'
            '[bans]\ndeny = [{ name = "leash-ci-fixture" }]\n',
            encoding="utf-8",
        )
        self.assert_rejected("deny", "explicitly banned", "bans")

    def test_build_failure(self):
        self.source.write_text(
            'pub fn fixture() -> u8 {\n    "wrong type"\n}\n', encoding="utf-8"
        )
        self.assert_rejected("build", "error[E0308]")

    def test_failing_assertion(self):
        self.source.write_text(
            "#[test]\nfn fixture() {\n    assert_eq!(0, 1);\n}\n", encoding="utf-8"
        )
        self.assert_rejected("test", "fixture --- FAILED")


if __name__ == "__main__":
    unittest.main()
