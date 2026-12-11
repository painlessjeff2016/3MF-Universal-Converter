import json
import unittest
from unittest.mock import patch

from tools import prepare_release


class DraftReleaseTests(unittest.TestCase):
    def test_latest_failed_or_incomplete_run_cannot_use_an_older_success(self):
        for state, conclusion in (("in_progress", None), ("completed", "failure")):
            runs = [{"id": 2, "head_sha": "a" * 40, "head_branch": "main",
                     "status": state, "conclusion": conclusion},
                    {"id": 1, "head_sha": "a" * 40, "head_branch": "main",
                     "status": "completed", "conclusion": "success"}]
            with patch.object(prepare_release, "gh", return_value=json.dumps({"workflow_runs": runs})):
                with self.assertRaisesRegex(ValueError, "must have succeeded"):
                    prepare_release.successful_run("owner/repo", "rust-engine.yml", "a" * 40)

    def test_non_main_or_other_commit_runs_are_rejected(self):
        for branch, commit in (("feature/test", "a" * 40), ("main", "b" * 40)):
            runs = [{"id": 1, "head_sha": commit, "head_branch": branch,
                     "status": "completed", "conclusion": "success"}]
            with patch.object(prepare_release, "gh", return_value=json.dumps({"workflow_runs": runs})):
                with self.assertRaises(ValueError):
                    prepare_release.successful_run("owner/repo", "rust-engine.yml", "a" * 40)

    def test_published_release_and_draft_for_another_commit_are_never_modified(self):
        commit = "a" * 40
        for draft, target in ((False, commit), (True, "b" * 40)):
            with patch.object(prepare_release, "successful_run", return_value="1"), \
                 patch.object(prepare_release, "gh", side_effect=[
                     json.dumps({"sha": commit}),
                     json.dumps({"isDraft": draft, "targetCommitish": target, "url": "draft"})
                 ]) as gh:
                with self.assertRaisesRegex(ValueError, "Refusing to change"):
                    prepare_release.prepare("owner/repo", commit)
                self.assertEqual(gh.call_count, 2)

    def test_main_advancing_prevents_preparation_from_an_old_commit(self):
        with patch.object(prepare_release, "gh", return_value=json.dumps({"sha": "b" * 40})) as gh:
            with self.assertRaisesRegex(ValueError, "current main"):
                prepare_release.prepare("owner/repo", "a" * 40)
            gh.assert_called_once()


if __name__ == "__main__":
    unittest.main()
