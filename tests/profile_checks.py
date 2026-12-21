import runpy
import unittest

controller = runpy.run_path(".agents/skills/verify/scripts/control-lumenfin")
evaluate = controller["evaluate_profile_predicate"]
checks = controller["PROFILE_CHECKS"]


class ProfileChecks(unittest.TestCase):
    def test_profile_transitions(self) -> None:
        profile = {
            "addons": [{"name": "Fixture Nightly"}],
            "library": [{"id": "tt0903747"}],
            "history": [
                {"meta": {"id": "tt0903747"}, "watched": True},
                {"video_id": "tt0133093", "watched": True, "times_watched": 1},
            ],
            "nav_style": "Standard",
            "ui_scale": 120,
            "search_history": ["matrix"],
        }
        reset = {"addons": [], "ui_scale": 100}
        for name, expr in checks.items():
            with self.subTest(name=name):
                expected = name not in {"addon-removed", "zoom-reset"}
                self.assertEqual(evaluate(expr, profile), expected)
                self.assertEqual(evaluate(expr, reset), not expected)


if __name__ == "__main__":
    unittest.main()
