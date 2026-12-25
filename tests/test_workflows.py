import pathlib
import re
import unittest


PROJECT_ROOT = pathlib.Path(__file__).resolve().parents[1]
WORKFLOWS = PROJECT_ROOT / ".github" / "workflows"
PINNED_ACTION = re.compile(r"^\s*uses:\s*[^@\s]+@([0-9a-f]{40})\s*$")


class WorkflowPolicyTests(unittest.TestCase):
    def test_all_external_actions_are_pinned_to_full_commit_shas(self):
        workflow_files = sorted(WORKFLOWS.glob("*.yml"))
        self.assertGreaterEqual(len(workflow_files), 2)
        for workflow in workflow_files:
            for line_number, line in enumerate(
                workflow.read_text(encoding="utf-8").splitlines(), start=1
            ):
                if re.match(r"^\s*uses:", line):
                    self.assertRegex(
                        line,
                        PINNED_ACTION,
                        f"{workflow.name}:{line_number} must pin an action to a full SHA",
                    )

    def test_release_evidence_is_manual_and_does_not_publish_a_release(self):
        workflow = (WORKFLOWS / "release-evidence.yml").read_text(encoding="utf-8")
        self.assertIn("workflow_dispatch:", workflow)
        self.assertIn("GENERATE EVIDENCE", workflow)
        self.assertIn("git archive", workflow)
        self.assertIn("Attest build provenance", workflow)
        self.assertIn("Upload review artifacts (no GitHub release)", workflow)
        self.assertNotIn("softprops/action-gh-release", workflow)

    def test_ci_has_least_privilege_and_runs_functional_checks(self):
        workflow = (WORKFLOWS / "ci.yml").read_text(encoding="utf-8")
        self.assertIn("permissions:\n  contents: read", workflow)
        self.assertIn("shellcheck", workflow)
        self.assertIn("python3 -m unittest discover -s tests -v", workflow)
        self.assertIn("./scripts/build-image.sh", workflow)


if __name__ == "__main__":
    unittest.main(verbosity=2)
