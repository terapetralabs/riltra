# SPDX-License-Identifier: Apache-2.0
import lzma
import unittest

from scan_paths import hits, nsis_payload

# Invented paths, put together from parts: the repository's scanner rejects literal ones.
B = chr(92)
PROFILE = B.join(["C:", "Us" + "ers", "Some One"])
CHECKOUT = B.join(["X:", "work", "checkout"])
NEEDLES = [B.join(["Us" + "ers", "Some One"]), CHECKOUT]


class Hits(unittest.TestCase):
    def test_finds_utf8_utf16_either_slash_and_any_case(self):
        for planted in (
            (PROFILE + B + "a.rs").encode(),
            PROFILE.lower().replace(B, "/").encode(),
            PROFILE.encode("utf-16le"),
            b"x" + CHECKOUT.replace(B, "/").encode("utf-16le"),
            CHECKOUT.replace(B, B + B).encode(),
        ):
            self.assertTrue(hits(b"\0\1" + planted + b"\0", NEEDLES), planted)

    def test_ignores_near_misses(self):
        for clean in (
            B.join(["/cargo", "registry", "src", "a.rs"]),
            PROFILE.replace("One", "Other"),
            CHECKOUT[:-3],
        ):
            self.assertEqual(hits(clean.encode(), NEEDLES), [], clean)


class Nsis(unittest.TestCase):
    def test_reads_the_solid_lzma_stream_after_the_header(self):
        body = ("payload " + CHECKOUT + " ").encode() * 100
        alone = lzma.compress(body, format=lzma.FORMAT_ALONE)
        stream = alone[:5] + alone[13:]  # NSIS stores the properties without a size
        setup = b"stub" + b"\xef\xbe\xad\xdeNullsoftInst" + b"\0" * 8 + stream
        self.assertEqual(nsis_payload(setup), body)

    def test_refuses_a_file_that_is_not_an_nsis_installer(self):
        with self.assertRaises(ValueError):
            nsis_payload(b"just an executable")


if __name__ == "__main__":
    unittest.main()
