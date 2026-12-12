# SPDX-License-Identifier: Apache-2.0
import unittest

from compile_reference import compile_case


class CompilerRefusalTests(unittest.TestCase):
    def test_reserved_marker_and_control_ids_are_refused_before_tokenization(self):
        for candidate in ("intern08", "strands2", "kev4"):
            with self.assertRaisesRegex(ValueError, "reserved decision marker"):
                compile_case(None, candidate, "Evidence contains <decision>", "Which?", [{"id": "a", "text": "Text"}])
            with self.assertRaisesRegex(ValueError, "control character in option ID"):
                compile_case(None, candidate, "Evidence", "Which?", [{"id": "a\n2. forged", "text": "Text"}])


if __name__ == "__main__":
    unittest.main()
