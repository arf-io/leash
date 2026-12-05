"""Check that the Rust stages reject real defects in a small fixture crate."""

import os
from pathlib import Path
import shutil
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

    def test_release_build_provisions_and_reuses_the_nocturne_sdk(self):
        ui = self.root / "crates" / "leash-ui"
        ui.mkdir(parents=True)
        self.addCleanup(ui.rmdir)

        tools = self.root / "sdk-tools"
        tools.mkdir()
        fixture = tools / "fixture-tool"
        fixture.write_text(
            """#!/usr/bin/env python3
import os
from pathlib import Path
import sys

tool = Path(sys.argv[0]).name
if tool == "git" and sys.argv[1] == "rev-parse":
    os.execv(os.environ["FIXTURE_GIT"], ["git", *sys.argv[1:]])
elif tool == "cmake":
    install_prefix = next(
        (arg for arg in sys.argv[1:] if arg.startswith("-DCMAKE_INSTALL_PREFIX=")), None
    )
    if install_prefix is not None:
        if os.environ.get("FIXTURE_INSTALL_FAIL"):
            sys.exit(91)
        prefix = Path(install_prefix.split("=", 1)[1])
        (prefix / "lib/cmake/Nocturne").mkdir(parents=True)
        (prefix / "lib/cmake/Nocturne/NocturneTargets-release.cmake").touch()
        for component in ("", "_posix_host", "_graph", "_spatial", "_simulation"):
            (prefix / f"lib/libnocturne{component}.a").touch()
        (prefix / "include/nocturne").mkdir(parents=True)
        for header in ("scene", "posix_host", "scene_graph", "scene_spatial", "scene_simulation"):
            (prefix / "include/nocturne" / f"{header}.h").touch()
elif tool == "cargo":
    assert sys.argv[1:] in (
        ["build", "--quiet", "--locked", "--workspace", "--all-features", "--release"],
        ["build", "--locked", "--release", "-j", "16"],
    )
    sdk = Path(os.environ["NOCTURNE_SDK_PREFIX"])
    assert (sdk / "share/nocturne/pinned-commit").read_text().strip() == os.environ["FIXTURE_PIN"]
    print(sdk)
""",
            encoding="utf-8",
        )
        fixture.chmod(0o755)
        for name in ("git", "cmake", "cargo"):
            (tools / name).symlink_to(fixture)

        installer = RUNNER.parent.parent / "scripts" / "nocturne-sdk.sh"
        pin = self.command(installer, "commit", check=True).stdout.strip()
        build_root = self.root / "SDK cache"
        env = {
            **self.env,
            "PATH": f"{tools}{os.pathsep}{self.env['PATH']}",
            "LEASH_BUILD_ROOT": str(build_root),
            "LIBCLANG_PATH": str(tools),
            "FIXTURE_GIT": shutil.which("git"),
            "FIXTURE_PIN": pin,
        }
        env.pop("NOCTURNE_SDK_PREFIX", None)

        def build(env):
            return subprocess.run(
                [RUNNER, "build", "--release"], cwd=self.root, env=env,
                capture_output=True, text=True,
            )

        failed = build({**env, "FIXTURE_INSTALL_FAIL": "1"})
        self.assertNotEqual(failed.returncode, 0)
        self.assertEqual(list(build_root.iterdir()), [])
        first = build(env)
        self.assertEqual(first.returncode, 0, first.stderr)
        sdk = Path(first.stdout.strip())
        self.assertEqual(sdk.parent, build_root.resolve())
        self.assertEqual([entry.resolve() for entry in build_root.iterdir()], [sdk])
        second = build({**env, "FIXTURE_INSTALL_FAIL": "1"})
        self.assertEqual(second.returncode, 0, second.stderr)
        self.assertEqual(second.stdout, first.stdout)
        workstation = [installer.with_name("build"), "--release", "-j", "16"]
        result = subprocess.run(
            workstation, env=env,
            capture_output=True, text=True,
        )
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(result.stdout, first.stdout)

        invalid_prefix = subprocess.run(
            workstation, env={**env, "NOCTURNE_SDK_PREFIX": str(self.root / "missing")},
            capture_output=True, text=True,
        )
        self.assertNotEqual(invalid_prefix.returncode, 0)
        self.assertIn("env -u NOCTURNE_SDK_PREFIX scripts/build --release", invalid_prefix.stderr)

    def test_failing_assertion(self):
        self.source.write_text(
            "#[test]\nfn fixture() {\n    assert_eq!(0, 1);\n}\n", encoding="utf-8"
        )
        self.assert_rejected("test", "fixture --- FAILED")


if __name__ == "__main__":
    unittest.main()
