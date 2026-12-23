import json
import unittest
from unittest.mock import patch

from tools import prepare_release


class OfficialReleaseTests(unittest.TestCase):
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

    def test_publish_only_after_all_assets_are_staged(self):
        commit = "a" * 40
        assets = ["/tmp/a.deb", "/tmp/SHA256SUMS"]
        staged = {"isDraft": True, "targetCommitish": commit,
                  "assets": [{"name": "a.deb"}, {"name": "SHA256SUMS"}]}
        with patch.object(prepare_release, "gh", side_effect=[
            "", json.dumps(staged), json.dumps({"sha": commit}), "", "release-url"
        ]) as gh:
            prepare_release.publish("owner/repo", "v0.1.1", commit, "notes.md", assets, None)
            self.assertEqual(gh.call_args_list[3].args,
                             ("release", "edit", "v0.1.1", "--repo", "owner/repo",
                              "--draft=false", "--prerelease=false", "--latest"))

    def test_missing_staged_asset_prevents_publication(self):
        commit = "a" * 40
        staged = {"isDraft": True, "targetCommitish": commit, "assets": []}
        with patch.object(prepare_release, "gh", side_effect=["", json.dumps(staged)]) as gh:
            with self.assertRaisesRegex(ValueError, "assets do not match"):
                prepare_release.publish("owner/repo", "v0.1.1", commit, "notes.md", ["/tmp/a.deb"], None)
            self.assertEqual(gh.call_count, 2)

    def test_draft_only_stages_and_verifies_without_publishing_or_changing_latest(self):
        commit = "a" * 40
        assets = ["/tmp/a.deb", "/tmp/SHA256SUMS"]
        staged = {"isDraft": True, "targetCommitish": commit,
                  "assets": [{"name": "a.deb"}, {"name": "SHA256SUMS"}]}
        with patch.object(prepare_release, "gh", side_effect=[
            "", json.dumps(staged), json.dumps({"sha": commit}), "draft-url"
        ]) as gh:
            prepare_release.publish("owner/repo", "v0.3.1", commit, "notes.md", assets, None, draft_only=True)
            self.assertEqual(gh.call_count, 4)
            self.assertIn("--draft", gh.call_args_list[0].args)
            self.assertFalse(any("edit" in call.args or "--latest" in call.args for call in gh.call_args_list))

    def test_draft_only_still_rejects_missing_assets(self):
        commit = "a" * 40
        staged = {"isDraft": True, "targetCommitish": commit, "assets": []}
        with patch.object(prepare_release, "gh", side_effect=["", json.dumps(staged)]) as gh:
            with self.assertRaisesRegex(ValueError, "assets do not match"):
                prepare_release.publish("owner/repo", "v0.3.1", commit, "notes.md", ["/tmp/a.deb"], None, draft_only=True)
            self.assertEqual(gh.call_count, 2)

    def test_main_advancing_prevents_preparation_from_an_old_commit(self):
        with patch.object(prepare_release, "gh", return_value=json.dumps({"sha": "b" * 40})) as gh:
            with self.assertRaisesRegex(ValueError, "current main"):
                prepare_release.prepare("owner/repo", "a" * 40)
            gh.assert_called_once()


if __name__ == "__main__":
    unittest.main()
