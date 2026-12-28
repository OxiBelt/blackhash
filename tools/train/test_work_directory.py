"""Private work roots and the artifact paths that training will use."""

import os
import stat
import tempfile
import unittest
from pathlib import Path
from unittest import mock

from work_directory import check_work_paths, private_work_directory


class WorkDirectoryTests(unittest.TestCase):
    def test_new_and_reused_roots_are_private(self):
        with tempfile.TemporaryDirectory() as directory:
            parent = Path(directory)
            root = parent / "nested" / "work"
            self.assertEqual(private_work_directory(root, parent / "repo"), root)
            self.assertEqual(stat.S_IMODE(root.stat().st_mode), 0o700)
            self.assertEqual(stat.S_IMODE(root.parent.stat().st_mode), 0o700)
            self.assertEqual(private_work_directory(root, parent / "repo"), root)

    def test_existing_nonprivate_roots_are_not_changed(self):
        with tempfile.TemporaryDirectory() as directory:
            parent = Path(directory)
            root = parent / "work"
            root.mkdir()
            for mode in (0o755, 0o770, 0o777, 0o1700):
                root.chmod(mode)
                with self.subTest(mode=mode), self.assertRaisesRegex(ValueError, "owned 0700"):
                    private_work_directory(root, parent / "repo")
                self.assertEqual(stat.S_IMODE(root.stat().st_mode), mode)
            root.chmod(0o700)
            with mock.patch("work_directory.os.geteuid", return_value=os.geteuid() + 1):
                with self.assertRaisesRegex(ValueError, "owned 0700"):
                    private_work_directory(root, parent / "repo")

    def test_root_and_ancestor_symlinks_are_not_resolved_away(self):
        with tempfile.TemporaryDirectory() as directory:
            parent = Path(directory)
            target = parent / "target"
            target.mkdir(mode=0o700)
            link = parent / "link"
            link.symlink_to(target, target_is_directory=True)
            for root in (link, link / "work", link / ".." / "work"):
                with self.subTest(root=root), self.assertRaisesRegex(ValueError, "without symlinks"):
                    private_work_directory(root, parent / "repo")
            self.assertEqual(list(target.iterdir()), [])
            self.assertFalse((parent / "work").exists())

    def test_repository_root_and_descendants_are_rejected_before_creation(self):
        with tempfile.TemporaryDirectory() as directory:
            repo = Path(directory)
            for root in (repo, repo / "work"):
                with self.assertRaisesRegex(ValueError, "outside the repository"):
                    private_work_directory(root, repo)
            self.assertFalse((repo / "work").exists())

    def test_file_links_and_special_files_are_refused_without_writes(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            sentinel = root / "sentinel"
            sentinel.write_bytes(b"unchanged")
            output = root / "output"
            output.symlink_to(sentinel)
            with self.assertRaisesRegex(ValueError, "regular file"):
                check_work_paths(root, ["output"])
            output.unlink()
            output.symlink_to(root / "missing")
            with self.assertRaisesRegex(ValueError, "regular file"):
                check_work_paths(root, ["output"])
            output.unlink()
            output.hardlink_to(sentinel)
            with self.assertRaisesRegex(ValueError, "hard links"):
                check_work_paths(root, ["output"])
            output.unlink()
            os.mkfifo(output)
            with self.assertRaisesRegex(ValueError, "regular file"):
                check_work_paths(root, ["output"])
            self.assertEqual(sentinel.read_bytes(), b"unchanged")

    def test_existing_planned_parents_and_files_are_checked(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            output = root / "out"
            output.mkdir(mode=0o755)
            file = output / "model"
            file.write_bytes(b"cached")
            check_work_paths(root, ["out/model"])
            output.chmod(0o777)
            with self.assertRaisesRegex(ValueError, "work directory"):
                check_work_paths(root, ["out/model"])
            output.chmod(0o755)
            file.chmod(0o666)
            with self.assertRaisesRegex(ValueError, "shared writes"):
                check_work_paths(root, ["out/model"])
            file.chmod(0o600)
            (root / "plain").write_bytes(b"cached")
            with mock.patch("work_directory.os.geteuid", return_value=os.geteuid() + 1):
                with self.assertRaisesRegex(ValueError, "work artifact"):
                    check_work_paths(root, ["plain"])

    def test_read_only_external_inputs_and_unrelated_artifacts_are_preserved(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            external = root / "input"
            external.write_bytes(b"reviewed")
            external.chmod(0o444)
            work = root / "work"
            work.mkdir(mode=0o700)
            (work / "archive").symlink_to(root / "missing")
            check_work_paths(work, ["model"], inputs=[external])
            self.assertTrue((work / "archive").is_symlink())
            self.assertEqual(external.read_bytes(), b"reviewed")
            with self.assertRaisesRegex(ValueError, "read-only input"):
                check_work_paths(root, ["input"], inputs=[external])

    def test_artifact_paths_cannot_escape_or_alias(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            for files in (["../file"], [root / "file"], ["file", "file"]):
                with self.subTest(files=files), self.assertRaises(ValueError):
                    check_work_paths(root, files)


if __name__ == "__main__":
    unittest.main()
