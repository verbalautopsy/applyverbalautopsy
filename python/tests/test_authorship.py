"""The author's name, ORCID and contact agree everywhere they are stated (release rule)."""

import pathlib
import unittest

HERE = pathlib.Path(__file__).resolve().parent.parent  # python/
NAME, ORCID, EMAIL = "Samuel J. Clark", "0000-0002-4929-6231", "work@samclark.net"


class TestAuthorship(unittest.TestCase):
    def test_package_files_agree(self):
        for name in ("pyproject.toml", "README.md", "NOTICE"):
            text = (HERE / name).read_text(encoding="utf-8")
            self.assertIn(NAME, text, name)
            self.assertNotIn("sam" + "@samclark.net", text, name)
        for name in ("README.md", "NOTICE"):
            text = (HERE / name).read_text(encoding="utf-8")
            self.assertIn(ORCID, text, name)
            self.assertIn(EMAIL, text, name)
        self.assertIn(EMAIL, (HERE / "pyproject.toml").read_text(encoding="utf-8"))


if __name__ == "__main__":
    unittest.main()
