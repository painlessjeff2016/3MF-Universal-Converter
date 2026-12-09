import unittest

from enum_compatibility import normalize_enum
from settings_policy import merge_settings


class TestEnumCompatibility(unittest.TestCase):

    def test_vertical_shell_thickness(self):
        self.assertEqual(
            normalize_enum(
                "ensure_vertical_shell_thickness",
                "enabled",
            ),
            "ensure_all",
        )

    def test_valid_value_unchanged(self):
        self.assertEqual(
            normalize_enum(
                "ensure_vertical_shell_thickness",
                "ensure_all",
            ),
            "ensure_all",
        )

    def test_unrelated_setting_unchanged(self):
        self.assertEqual(
            normalize_enum("unrelated", "enabled"),
            "enabled",
        )

    def test_vector_values(self):
        self.assertEqual(
            normalize_enum(
                "ensure_vertical_shell_thickness",
                ["enabled", "ensure_all"],
            ),
            ["ensure_all", "ensure_all"],
        )

    def test_settings_integration(self):
        result, report = merge_settings(
            {"ensure_vertical_shell_thickness": "enabled"},
            {"ensure_vertical_shell_thickness": "ensure_all"},
        )

        self.assertEqual(
            result["ensure_vertical_shell_thickness"],
            "ensure_all",
        )

        self.assertIn(
            "ensure_vertical_shell_thickness",
            report["adapted"],
        )


if __name__ == "__main__":
    unittest.main()
