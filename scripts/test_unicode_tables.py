"""#91: the committed NFKC tables of `cm_core::search::normalize` are what the generator
produces (checked when the running Python has the recorded Unicode version)."""
from pathlib import Path
import re
import sys
import unicodedata
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parent / 'unicode'))
import generate_nfkc_tables as tables  # noqa: E402


class UnicodeTableTests(unittest.TestCase):
    def recorded_version(self):
        text = tables.TARGET.read_text(encoding='utf-8')
        return re.search(r'UNICODE_VERSION: &str = "([0-9.]+)"', text).group(1)

    def test_committed_tables_match_the_generator(self):
        recorded = self.recorded_version()
        if unicodedata.unidata_version != recorded:
            self.skipTest(f'Python has Unicode {unicodedata.unidata_version}, tables are {recorded}')
        self.assertEqual(tables.TARGET.read_text(encoding='utf-8'), tables.render())

    def test_tables_contain_the_variant_classes_of_issue_91(self):
        text = tables.TARGET.read_text(encoding='utf-8')
        for entry in ['2086:36;', 'FF2C:4C;', 'FF76:30AB;', 'FB01:66 69;', 'B5:3BC;',
                      '304B 3099:304C;', '300-314:E6;']:
            self.assertIn(entry, text)


if __name__ == '__main__':
    unittest.main()
