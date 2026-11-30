"""#88: screen code must not write colours by hand (`check_architecture.check_color_tokens`),
and the gallery screenshot harness covers every group, scheme and density."""
from pathlib import Path
import tempfile
import unittest

import check_architecture as architecture
import gallery_screenshots as gallery


class ColorTokenRuleTests(unittest.TestCase):
    def check(self, files):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            for relative, text in files.items():
                path = root / relative
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_text(text, encoding='utf-8')
            architecture.check_color_tokens(root)

    def test_tokens_pass(self):
        self.check({'crates/desktop/src/native/view.rs': '''
            fn v() {
                div().bg(rgb(tok().surface)).text_color(rgb(if on { tok().text } else { tok().muted }))
                    .bg(rgb(if selected { tok().accent_soft } else if index % 2 == 1 { tok().row_alt } else { tok().surface }))
                    .bg(rgba(tok().scrim_rgba))
                    .bg(rgba(theme::with_alpha(color, theme::ANNOTATION_FILL_ALPHA)))
                    .bg(rgb(crate::annotations::rgb(Some(color))))
                    .w(px(18.)).border_2();
                let rgba = rotate_rgba(page.width, page.height, rgba, v.turns);
            }
        '''})

    def test_literals_in_screen_code_fail(self):
        bad = [
            'div().bg(rgb(0xffffff));',
            'div().bg(rgba(0x0000_0066));',
            'div().bg(rgba((color << 8) | 0x66));',
            'div().bg(hsla(0., 0., 1., 1.));',
            'div().bg(rgb(16777215));',
            'let c = Hsla { h: 0., s: 0., l: 0., a: 1. };',
            'let base = 0x3b73d9;',
            'div().bg(gpui::white());',
            'div().text_color(black());',
        ]
        for line in bad:
            for scope in ['crates/desktop/src/native/x.rs', 'crates/desktop/src/ui/components/x.rs',
                          'crates/desktop/src/gallery.rs']:
                with self.subTest(line=line, scope=scope):
                    with self.assertRaisesRegex(ValueError, 'colour literals in screen code'):
                        self.check({scope: f'fn f() {{ {line} }}\n'})

    def test_comments_strings_and_other_paths_are_ignored(self):
        self.check({
            'crates/desktop/src/native/doc.rs': '''
                // rgb(0xffffff) in a comment
                /* hsla(0., 0., 0., 1.) in a block comment */
                const HELP: &str = "rgb(0xff0000) and 0x3b73d9 in prose";
                const RAW: &str = r#"rgba(0x00000066)"#;
                fn f<'a>(x: &'a str) -> char { 'x' }
            ''',
            # Tokens themselves and user-chosen annotation colours live outside screen code.
            'crates/desktop/src/ui/theme/mod.rs': 'pub const LIGHT: u32 = 0xf5f6f8;\n',
            'crates/desktop/src/annotations/mod.rs': '"yellow" => 0xffd84d,\n',
        })

    def test_reports_file_line_and_snippet(self):
        with self.assertRaises(ValueError) as caught:
            self.check({'crates/desktop/src/native/a.rs': 'fn f() {\n    x();\n    div().bg(rgb(0x123456));\n}\n'})
        self.assertIn('crates/desktop/src/native/a.rs:3: rgb(0x123456)', str(caught.exception))

    def test_repository_screen_code_uses_tokens(self):
        architecture.check_color_tokens(architecture.ROOT)


class GalleryScreenshotPlanTests(unittest.TestCase):
    def test_every_group_in_both_schemes_and_densities(self):
        shots = gallery.plan(gallery.GROUPS, gallery.SCHEMES, gallery.DENSITIES)
        self.assertEqual(len(shots), len(gallery.GROUPS) * 4)
        self.assertEqual(len(set(shots)), len(shots))
        self.assertEqual({s for _, s, _ in shots}, {'light', 'dark'})
        self.assertEqual(gallery.screen_name('menus', 'dark', 'compact'), 'menus-dark-compact.png')

    def test_groups_match_the_gallery_binary(self):
        source = (architecture.ROOT / 'crates/desktop/src/gallery.rs').read_text(encoding='utf-8')
        for group in gallery.GROUPS:
            self.assertIn(f'=> "{group}"', source)

    def test_fixed_screen_size_matches_the_gallery_default(self):
        source = (architecture.ROOT / 'crates/desktop/src/gallery.rs').read_text(encoding='utf-8')
        self.assertIn(f'width: {gallery.WIDTH}.', source)
        self.assertIn(f'height: {gallery.HEIGHT}.', source)


if __name__ == '__main__':
    unittest.main()
