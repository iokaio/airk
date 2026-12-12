# SPDX-License-Identifier: Apache-2.0
import importlib.util
from pathlib import Path
import unittest

spec = importlib.util.spec_from_file_location("check_dco", Path(__file__).parents[1] / "check-dco.py")
dco = importlib.util.module_from_spec(spec)
spec.loader.exec_module(dco)


class DcoContracts(unittest.TestCase):
    def commit(self, message):
        return {"commit": {"author": {"name": "Example Author", "email": "author@example.test"}, "message": message}}

    def test_author_needs_a_matching_final_sign_off(self):
        trailer = "Signed-off-by: Example Author <author@example.test>"
        dco.validate(self.commit("Fix a fixture\n\n" + trailer))
        for message in ("Fix a fixture", "Title\n\n" + trailer + "\n\nQuoted body",
                        "Title\n\nSigned-off-by: Another Author <other@example.test>"):
            with self.assertRaises(ValueError):
                dco.validate(self.commit(message))

    def test_any_co_author_trailer_is_rejected(self):
        trailer = "Signed-off-by: Example Author <author@example.test>"
        for message in ("Title\n\n" + trailer + "\nCo-authored-by: Example Coauthor <co@example.test>",
                        "Title\n\n" + trailer + "\nCo-authored-by: Example Coauthor <co@example.test>\n"
                        "Signed-off-by: Example Coauthor <co@example.test>",
                        "Title\n\nco-authored-by: Agent <agent@users.noreply.example>\n\n" + trailer,
                        "Title\n\n" + trailer + "\nCO-AUTHORED-BY: Agent <agent@users.noreply.example>"):
            with self.assertRaises(ValueError):
                dco.validate(self.commit(message))


    def test_local_staging_accepts_only_the_authorized_human_trailer(self):
        trailer = "Signed-off-by: Example Author <author@example.test>"
        human = dco.identity("Example Author <author@example.test>")
        dco.validate_local(self.commit("Fix a fixture\n\n" + trailer), human)
        for tail in (
            trailer + "\nSigned-off-by: An Agent <agent@example.test>",
            trailer + "\nAssisted-by: An Agent <agent@example.test>",
            trailer + "\nCo-authored-by: An Agent <agent@example.test>",
        ):
            with self.subTest(tail=tail), self.assertRaises(ValueError):
                dco.validate_local(self.commit("Fix a fixture\n\n" + tail), human)
        with self.assertRaisesRegex(ValueError, "authorized human"):
            dco.validate_local(self.commit("Fix a fixture\n\n" + trailer), ("another", "other@example.test"))


if __name__ == "__main__":
    unittest.main()
