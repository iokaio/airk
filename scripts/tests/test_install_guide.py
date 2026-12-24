# SPDX-License-Identifier: Apache-2.0
"""The one installation guide in each of its three package forms."""
from html.parser import HTMLParser
import importlib.util
from pathlib import Path
import tempfile
import unittest
from unittest import mock

ROOT = Path(__file__).resolve().parents[2]
SPEC = importlib.util.spec_from_file_location("install_guide_tests", ROOT / "scripts/install_guide.py")
guide = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(guide)
SOURCE = """# Set up AIRK @VERSION@

A first paragraph that is long enough to be wrapped by the plain form because it has many words.

- One item
- Another <item>

1. First
2. Second

```
airk doctor
```
"""


class Text(HTMLParser):
    def __init__(self):
        super().__init__()
        self.words, self.references = [], []

    def handle_starttag(self, tag, attributes):
        self.references += [value for name, value in attributes if name in ("src", "href")]

    def handle_data(self, data):
        self.words += data.split()


class InstallGuide(unittest.TestCase):
    def source(self, text):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        path = Path(folder.name) / "guide.md"
        path.write_text(text, encoding="utf-8")
        patch = mock.patch.object(guide, "paths", lambda: (path,))
        patch.start()
        self.addCleanup(patch.stop)

    def test_each_form_holds_the_same_text(self):
        self.source(SOURCE)
        self.assertEqual(guide.markdown("1.10.0"), SOURCE.replace("@VERSION@", "1.10.0"))
        plain = guide.plain("1.10.0")
        self.assertTrue(plain.startswith("Set up AIRK 1.10.0\n==================\n\n"))
        self.assertIn("- One item\n- Another <item>\n\n1. First\n2. Second\n\n  airk doctor\n", plain)
        self.assertLessEqual(max(map(len, plain.splitlines())), guide.WIDTH)
        page = guide.page("1.10.0", "Install & upgrade")
        self.assertIn("<ul>\n<li>One item</li>\n<li>Another &lt;item&gt;</li>\n</ul>\n<ol>\n<li>First</li>", page)
        self.assertIn("<title>Install &amp; upgrade</title>", page)
        self.assertNotIn("<script", page)

    def test_markup_that_one_form_cannot_show_is_refused(self):
        for text in ("**bold**\n", "a [link](x)\n", "`airk`\n", "caf\u00e9\n", "@OTHER@\n", "```\nairk\n"):
            with self.subTest(text=text):
                self.source(text)
                with self.assertRaises(ValueError):
                    guide.blocks("1.10.0")

    def test_the_shipped_guide_covers_every_package_offline(self):
        page = Text()
        page.feed(guide.page("1.10.0", "AIRK"))
        self.assertEqual(page.references, [])
        plain = guide.plain("1.10.0")
        self.assertTrue(plain.isascii())
        for heading in ("Install AIRK 1.10.0", "If you already installed the VS Code extension", "Repair an installation",
                        "Remove one part", "Use the portable ZIP", "Upgrade to a new version", "If an upgrade stops",
                        "Moving from AIRK 1.9"):
            self.assertIn("\n" + heading + "\n", "\n" + plain)
        self.assertEqual(" ".join(plain.split()).count("@"), 0)


if __name__ == "__main__":
    unittest.main()
