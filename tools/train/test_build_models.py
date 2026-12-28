"""Tests for `build_models.py` and the model presets in `models.json`."""

import json
import io
import contextlib
import tempfile
import unittest
from pathlib import Path
from unittest import mock

import build_models

HERE = Path(__file__).resolve().parent


class PresetTest(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.config = json.loads((HERE / "models.json").read_text())

    def test_presets_are_valid(self):
        names = [model["name"] for model in self.config["models"]]
        self.assertEqual(len(names), len(set(names)))
        self.assertIn("default", names)
        for model in self.config["models"]:
            with self.subTest(model=model["name"]):
                self.assertRegex(model["name"], r"^[a-z][a-z0-9_]*$")
                self.assertTrue(1 <= len(model["hidden"]) <= 3)  # `MAX_LAYERS` is 4
                self.assertTrue(all(1 <= h <= 256 for h in model["hidden"]))  # `MAX_HIDDEN`
                self.assertLessEqual(model["quantized_epochs"], model["epochs"])
                self.assertTrue(model["description"])

    def test_every_preset_is_shipped(self):
        source = (HERE.parent.parent / "src" / "model.rs").read_text()
        for model in self.config["models"]:
            with self.subTest(model=model["name"]):
                for suffix in (".s2fp", ".golden"):
                    self.assertTrue((HERE.parent.parent / "models" / (model["name"] + suffix)).is_file())
                self.assertIn(f'"{model["name"]}"', source)

    def test_splits_use_distinct_seeds(self):
        seeds = [split["seed"] for split in self.config["data"]["splits"].values()]
        self.assertEqual(len(seeds), len(set(seeds)))
        self.assertEqual(set(self.config["data"]["splits"]), {"train", "val", "test"})


class SummaryTest(unittest.TestCase):
    def test_markdown_table_has_a_row_per_model(self):
        rows = [{
            "name": "x", "dimensions": [3072, 8, 8], "bytes": 1234, "mean_auc": 0.9,
            "attack_any_recall@128": 0.95, "benign_any_fpr@128": 0.01,
            "development": {"attacks_flagged": 1, "attacks": 2, "benign_flagged": 0, "benign": 3},
        }]
        table = build_models.markdown(rows).splitlines()
        self.assertEqual(len(table), 3)
        self.assertIn("| `x` | 3072, 8, 8 | 1,234 | 0.900 | 95.0% | 1.00% | 1 of 2 | 0 of 3 |", table)

    def test_old_installer_refuses_to_overwrite_replay_models(self):
        with tempfile.TemporaryDirectory() as directory, contextlib.redirect_stderr(io.StringIO()) as output:
            with self.assertRaises(SystemExit) as failure:
                build_models.main(["--work", directory, "--install"])
        self.assertEqual(failure.exception.code, 2)
        self.assertIn("replay.py --install", output.getvalue())


class WorkPreflightTests(unittest.TestCase):
    def assert_refused_before_tools(self, work, *options):
        with (mock.patch.object(build_models, "build_examples") as build,
              mock.patch.object(build_models, "run") as run,
              contextlib.redirect_stderr(io.StringIO()),
              self.assertRaises(SystemExit) as failure):
            build_models.main(["--work", str(work), "--only", "compact", *options])
        self.assertEqual(failure.exception.code, 2)
        build.assert_not_called()
        run.assert_not_called()

    def test_unsafe_root_is_refused_even_with_force(self):
        with tempfile.TemporaryDirectory() as directory:
            work = Path(directory) / "work"
            work.mkdir(mode=0o755)
            work.chmod(0o755)
            self.assert_refused_before_tools(work, "--force")
            self.assertEqual(work.stat().st_mode & 0o777, 0o755)

    def test_every_existing_output_link_is_refused_before_build(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            work = root / "work"
            work.mkdir(mode=0o700)
            (work / "out").mkdir()
            sentinel = root / "sentinel"
            sentinel.write_bytes(b"unchanged")
            for relative in ("train.bin", "val.x", "test.y", "train.x.meta", "summary.json",
                             "out/compact.s2fp", "out/compact.json", "out/compact.golden"):
                path = work / relative
                path.symlink_to(sentinel)
                with self.subTest(path=relative):
                    self.assert_refused_before_tools(work, "--force")
                    self.assertEqual(sentinel.read_bytes(), b"unchanged")
                    self.assertTrue(path.is_symlink())
                path.unlink()

    def test_output_parent_and_hard_link_alias_are_refused(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            work = root / "work"
            work.mkdir(mode=0o700)
            (work / "out").symlink_to(root, target_is_directory=True)
            self.assert_refused_before_tools(work)
            (work / "out").unlink()
            (work / "train.bin").write_bytes(b"cached")
            (work / "train.x").hardlink_to(work / "train.bin")
            self.assert_refused_before_tools(work)
            self.assertEqual((work / "train.bin").read_bytes(), b"cached")

    def test_configuration_cannot_be_an_output(self):
        with tempfile.TemporaryDirectory() as directory:
            work = Path(directory)
            original = (HERE / "models.json").read_bytes()
            config = work / "summary.json"
            config.write_bytes(original)
            self.assert_refused_before_tools(work, "--config", str(config))
            self.assertEqual(config.read_bytes(), original)

    def test_normal_force_run_keeps_unrelated_artifacts(self):
        with tempfile.TemporaryDirectory() as directory:
            work = Path(directory)
            (work / "archive").symlink_to(work / "missing")
            (work / "out").mkdir()
            model = work / "out" / "compact.s2fp"
            model.write_bytes(b"model")
            model.with_suffix(".json").write_text("{}")
            with (mock.patch.object(build_models, "build_examples", return_value=work / "bin") as build,
                  mock.patch.object(build_models, "make_split") as split,
                  mock.patch.object(build_models, "train_model", return_value=model) as train,
                  mock.patch.object(build_models, "development_set", return_value={}),
                  mock.patch.object(build_models, "summarize", return_value={"name": "compact"}),
                  mock.patch.object(build_models, "markdown", return_value="summary"),
                  contextlib.redirect_stdout(io.StringIO())):
                self.assertEqual(build_models.main(["--work", str(work), "--only", "compact", "--force"]), 0)
            build.assert_called_once()
            self.assertEqual(split.call_count, 3)
            self.assertTrue(all(call.args[-1] for call in split.call_args_list))
            self.assertTrue(train.call_args.args[-1])
            self.assertEqual(json.loads((work / "summary.json").read_text()), [{"name": "compact"}])
            self.assertTrue((work / "archive").is_symlink())

    def test_cached_features_and_layout_refresh_keep_the_existing_contract(self):
        with tempfile.TemporaryDirectory() as directory:
            work = Path(directory)
            for suffix in (".bin", ".x", ".y"):
                (work / f"train{suffix}").write_bytes(b"cached")
            (work / "train.x.meta").write_text("current")
            with (mock.patch.object(build_models, "current_metadata", return_value="current"),
                  mock.patch.object(build_models, "run") as run):
                build_models.make_split(work, "train", {"seed": 1, "count": 2}, 0.35, work / "bin", False)
                run.assert_not_called()
                (work / "train.x.meta").write_text("old")
                build_models.make_split(work, "train", {"seed": 1, "count": 2}, 0.35, work / "bin", False)
                self.assertEqual(run.call_count, 1)
                self.assertEqual(Path(run.call_args.args[0][0]).name, "fingerprint_corpus")
                run.reset_mock()
                build_models.make_split(work, "train", {"seed": 1, "count": 2}, 0.35, work / "bin", True)
                self.assertEqual(run.call_count, 2)


if __name__ == "__main__":
    unittest.main()
