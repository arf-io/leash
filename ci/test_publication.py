"""Exercise the publication gate with disposable Git histories."""

import os
from pathlib import Path
import subprocess
import tempfile
import unittest


RUNNER = Path(__file__).resolve().with_name("run.sh")


class PublicationTest(unittest.TestCase):
    def setUp(self):
        scratch = tempfile.TemporaryDirectory(dir=os.environ.get("LEASH_BUILD_ROOT") or None)
        self.addCleanup(scratch.cleanup)
        self.repo = Path(scratch.name) / "repo"
        self.repo.mkdir()
        self.env = {
            **os.environ,
            "GIT_CONFIG_GLOBAL": os.devnull,
            "GIT_CONFIG_NOSYSTEM": "1",
            "GIT_AUTHOR_NAME": "Publication test",
            "GIT_COMMITTER_NAME": "Publication test",
            "GIT_AUTHOR_EMAIL": "fixture@ci.invalid",
            "GIT_COMMITTER_EMAIL": "fixture@ci.invalid",
            "LEASH_PUBLIC_DENYLIST": str(Path(scratch.name) / "absent-denylist"),
        }
        self.git("init", "-q", "-b", "main")
        self.git("commit", "-qm", "Clean starting point.", "--allow-empty")

    def git(self, *args):
        return subprocess.run(
            ["git", *args], cwd=self.repo, env=self.env, check=True, capture_output=True
        ).stdout.decode().strip()

    def commit_file(self, name, content):
        (self.repo / name).write_text(content + "\n", encoding="utf-8")
        self.git("add", name)
        self.git("commit", "-qm", "Add fixture data.")

    def gate(self, span):
        return subprocess.run(
            [RUNNER, "publication", "--range", span],
            cwd=self.repo,
            env=self.env,
            capture_output=True,
            text=True,
        )

    def assert_rejected(self, result, diagnostic, hidden):
        output = result.stdout + result.stderr
        self.assertEqual(result.returncode, 1)
        self.assertTrue(diagnostic in output, f"gate did not report {diagnostic}")
        self.assertFalse(hidden in output, "gate output disclosed the planted value")

    def test_clean_history_passes(self):
        self.commit_file("note.txt", "Synthetic publication fixture.")
        result = self.gate("HEAD")
        self.assertEqual(result.returncode, 0)

    def test_secret_removed_by_later_commit_still_fails(self):
        base = self.git("rev-parse", "HEAD")
        synthetic = "g" + "hp_" + "A" * 36
        self.commit_file("note.txt", synthetic)
        self.commit_file("note.txt", "The fixture was updated.")
        self.assert_rejected(self.gate(f"{base}..HEAD"), "note.txt:1: secret:", synthetic)

    def test_gitleaks_catches_its_own_rule(self):
        base = self.git("rev-parse", "HEAD")
        synthetic = "npm" + "_" + "86K2cshm6Qz1YxGjbTN75ZdwBfVrxDgEpAqU"
        self.commit_file("note.txt", synthetic)
        self.assert_rejected(self.gate(f"{base}..HEAD"), "gitleaks: secret:", synthetic)

    def test_merge_only_defects_fail(self):
        base = self.git("rev-parse", "HEAD")
        self.git("switch", "-qc", "side")
        self.commit_file("side.txt", "A clean side branch.")
        self.git("switch", "-q", "main")
        self.commit_file("main.txt", "A clean main branch.")
        self.git("merge", "--no-ff", "--no-commit", "side")
        private_path = "/Users/" + "sandboxperson/notes"
        synthetic = "npm" + "_" + "86K2cshm6Qz1YxGjbTN75ZdwBfVrxDgEpAqU"
        self.commit_file("merge.txt", f"{private_path}\n{synthetic}")
        result = self.gate(f"{base}..HEAD")
        self.assert_rejected(result, "merge.txt:1: path:", private_path)
        self.assert_rejected(result, "gitleaks: secret:", synthetic)

    def test_merge_with_unlisted_forge_author_fails(self):
        base = self.git("rev-parse", "HEAD")
        self.git("switch", "-qc", "side")
        self.commit_file("side.txt", "A clean side branch.")
        self.git("switch", "-q", "main")
        self.git("merge", "--no-ff", "--no-commit", "side")
        forge_email = "1042+merge-fixture@users.noreply.github.com"
        self.git("commit", "-qm", "Merge the reviewed changes.",
                 f"--author=Merge fixture <{forge_email}>")

        self.assert_rejected(self.gate(f"{base}..HEAD"),
                             "identity: author email is not an allowed public identity", forge_email)

        self.git("commit", "--amend", "--no-edit", "--reset-author")
        self.assertEqual(self.gate(f"{base}..HEAD").returncode, 0)


if __name__ == "__main__":
    unittest.main()
