#!/usr/bin/env python3
"""Validate the current 12-crate boundary from Cargo metadata, including target/dev deps."""
import json
from pathlib import Path
import re
import subprocess

# Allowed edges, not required imports: feature PRs own additive edges within this boundary.
ALLOWED = {
    'domain': set(), 'core': {'domain'},
    'storage': {'domain', 'core'}, 'search': {'domain', 'core'},
    'pdf': {'domain', 'core'}, 'metadata': {'domain', 'core'},
    'protocol': {'domain', 'core'}, 'desktop': {'protocol'},
    'daemon': {'core', 'protocol', 'storage', 'search', 'pdf', 'metadata'},
    'cli': {'protocol', 'mcp'}, 'mcp': {'protocol'}, 'native-host': {'protocol'},
}
# Test-only features: enabled only on dev-dependency edges and never by any feature table, so
# a normal or release build of a binary cannot contain them (resolver 2+ keeps dev features
# out of non-test builds).
TEST_ONLY_FEATURES = {'cm-metadata': {'loopback-test-server'}, 'cm-storage': {'test-support'}}
ROOT = Path(__file__).resolve().parents[1]

def validate_test_only_features(members):
    for name, package in members.items():
        for feature, enables in package.get('features', {}).items():
            for item in enables:
                owner, _, enabled = item.replace('?/', '/').rpartition('/')
                owner = owner.removeprefix('dep:') or name
                if enabled in TEST_ONLY_FEATURES.get(owner, set()) and not (owner == name and feature == enabled):
                    raise ValueError(f'test-only feature {owner}/{enabled} enabled by {name}/{feature}')
        for dep in package['dependencies']:
            test_only = TEST_ONLY_FEATURES.get(dep['name'], set())
            if test_only & set(dep.get('features', [])) and dep.get('kind') != 'dev':
                raise ValueError(f'test-only feature of {dep["name"]} enabled outside dev-dependencies: {name}')
# GPUI's native lane builds only on these desktop targets (Metal on macOS, X11/Wayland on Linux).
NATIVE_TARGET = 'cfg(any(target_os = "macos", target_os = "linux"))'

def validate(metadata):
    packages = {p['id']: p for p in metadata['packages']}
    members = {packages[i]['name']: packages[i] for i in metadata['workspace_members']}
    expected = {'cm-' + name for name in ALLOWED}
    if set(members) != expected:
        raise ValueError(f'workspace must contain exactly the 12 planned crates: {set(members) ^ expected}')
    validate_test_only_features(members)
    for name, package in members.items():
        short = name.removeprefix('cm-')
        for dep in package['dependencies']:
            target = dep['name']
            if short == 'daemon' and target == 'cm-desktop':
                features = package.get('features', {})
                bootstrap = features.get('desktop-bootstrap', [])
                enabled = list(features.get('default', []))
                visited = set()
                while enabled:
                    feature = enabled.pop()
                    if feature not in visited:
                        visited.add(feature)
                        enabled.extend(features.get(feature, []))
                if (not dep.get('optional') or dep.get('target') != NATIVE_TARGET
                        or dep.get('kind') is not None
                        or set(bootstrap) != {'dep:cm-desktop', 'cm-desktop/native-gpui', 'pdf-metadata'}
                        or features.get('pdf-metadata') != ['cm-pdf/runtime']
                        or visited & {'desktop-bootstrap', 'dep:cm-desktop', 'cm-desktop/native-gpui', 'pdf-metadata', 'cm-pdf/runtime'}):
                    raise ValueError('daemon desktop bootstrap must be optional, native-desktop-only and disabled by default')
                continue
            if target.startswith('cm-'):
                if target not in members or target.removeprefix('cm-') not in ALLOWED[short]:
                    raise ValueError(f'forbidden dependency: {name} -> {target}')
            elif short in {'domain', 'core', 'protocol'}:
                # Core/protocol must not inherit an implementation framework via feature/dev deps.
                allowed_external = {'serde', 'serde_json', 'uuid'}
                if target not in allowed_external:
                    raise ValueError(f'implementation dependency in {name}: {target}')
            if target in {'gpui', 'gpui_platform'} and short != 'desktop':
                raise ValueError(f'GPUI must stay in desktop: {name}')
            if target == 'rusqlite' and short != 'storage':
                raise ValueError(f'SQLite driver must stay in storage: {name}')
            if target == 'pdfium-render' and short != 'pdf':
                raise ValueError(f'PDFium must stay in pdf: {name}')
        if short == 'desktop':
            for dep in package['dependencies']:
                if dep['name'] in {'gpui', 'gpui_platform'}:
                    expected_source = 'git+https://github.com/zed-industries/zed?rev=4a6121bb0f10c6e8037b741b7dc0a4cd639ae289'
                    if dep['source'] != expected_source or not dep['optional'] or dep['target'] != NATIVE_TARGET:
                        raise ValueError('GPUI must use the pinned optional native desktop lane')

# #20: the workspace forbids `unsafe`; the single audited exception is the PDFium appearance
# FFI module. Any other `unsafe` block/fn/impl or `allow(unsafe_code)` fails the check, and only
# cm-pdf may replace the inherited `forbid` with `deny`.
UNSAFE_ALLOWED = {'crates/pdf/src/appearance.rs'}
UNSAFE_CODE = re.compile(r'\bunsafe\s*(\{|fn\b|impl\b|trait\b|extern\b)|allow\s*\(\s*unsafe_code\s*\)')

def check_unsafe(root):
    root = Path(root)
    offenders = []
    for path in sorted(root.rglob('*.rs')):
        relative = path.relative_to(root).as_posix()
        if relative.split('/')[0] in {'target', '.git'} or '/target/' in f'/{relative}':
            continue
        code = '\n'.join(line.split('//', 1)[0] for line in path.read_text(encoding='utf-8').splitlines())
        if UNSAFE_CODE.search(code) and relative not in UNSAFE_ALLOWED:
            offenders.append(relative)
    if offenders:
        raise ValueError(f'unsafe code outside {sorted(UNSAFE_ALLOWED)}: {offenders}')
    workspace = (root / 'Cargo.toml').read_text(encoding='utf-8')
    if not re.search(r'\[workspace\.lints\.rust\][^\[]*unsafe_code\s*=\s*"forbid"', workspace):
        raise ValueError('workspace must forbid unsafe_code')
    for manifest in sorted((root / 'crates').glob('*/Cargo.toml')):
        text = manifest.read_text(encoding='utf-8')
        crate = manifest.parent.name
        inherits = re.search(r'\[lints\]\s*workspace\s*=\s*true', text)
        denies = re.search(r'\[lints\.rust\][^\[]*unsafe_code\s*=\s*"deny"', text)
        if not (inherits or (crate == 'pdf' and denies)):
            raise ValueError(f'{crate} must inherit the workspace lints (only pdf may deny instead)')

# #88: screen code draws colours from the #87 tokens only (`tok()` / `ui::theme`). A colour
# literal in a view is a design drift the tokens and the contrast test (`theme::PAIRINGS`)
# cannot see. Exceptions go through tokens (e.g. `theme::ANNOTATION_FILL_ALPHA`); the colours
# people choose for their annotations are content and are mapped outside these paths
# (`crate::annotations::rgb`).
COLOR_SCOPES = ('crates/desktop/src/native/', 'crates/desktop/src/ui/components/',
                'crates/desktop/src/gallery.rs')
COLOR_CALL = re.compile(r'\b(rgb|rgba|hsla|hsl)\s*\(')
NUMBER = re.compile(r'(?<![\w.])(0x[0-9a-fA-F_]+|\d[\d_]*(\.\d*)?(e-?\d+)?)(f32|f64|u8|u32)?(?![\w])')
HEX_COLOR = re.compile(r'(?<![\w])0x[0-9a-fA-F]{6}(?:[0-9a-fA-F]{2})?(?![\w])')
COLOR_STRUCT = re.compile(r'\b(Hsla|Rgba)\s*\{')
NAMED_COLOR = re.compile(r'\b(black|white|red|green|blue|yellow|transparent_black|transparent_white|opaque_grey)\s*\(\s*\)')

def strip_code(text):
    """Source without comments and string/char literal contents (so prose never counts)."""
    out, i, n = [], 0, len(text)
    while i < n:
        c = text[i]
        if text.startswith('//', i):
            j = text.find('\n', i)
            i = n if j < 0 else j
        elif text.startswith('/*', i):
            j = text.find('*/', i + 2)
            i = n if j < 0 else j + 2
        elif c == 'r' and re.match(r'r#*"', text[i:]):
            hashes = re.match(r'r(#*)"', text[i:]).group(1)
            end = text.find('"' + hashes, i + 2 + len(hashes))
            out.append('""')
            i = n if end < 0 else end + 1 + len(hashes)
        elif c == '"':
            j = i + 1
            while j < n and text[j] != '"':
                j += 2 if text[j] == '\\' else 1
            out.append('""')
            i = j + 1
        elif c == "'" and re.match(r"'(\\.|[^'\\])'", text[i:]):
            m = re.match(r"'(\\.|[^'\\])'", text[i:])
            out.append("' '")
            i += len(m.group(0))
        else:
            out.append(c)
            i += 1
    return ''.join(out)

def call_arguments(code, start):
    """Text between the parenthesis that opens at `start` and its match."""
    depth, i = 0, start
    while i < len(code):
        if code[i] == '(':
            depth += 1
        elif code[i] == ')':
            depth -= 1
            if depth == 0:
                return code[start + 1:i]
        i += 1
    return code[start + 1:]

def top_level_items(args):
    """Arguments of a call split at its own commas (not those of nested calls)."""
    items, depth, current = [], 0, []
    for c in args:
        if c in '([{':
            depth += 1
        elif c in ')]}':
            depth -= 1
        if c == ',' and depth == 0:
            items.append(''.join(current))
            current = []
        else:
            current.append(c)
    items.append(''.join(current))
    return items

def literal_argument(item):
    """An argument made only of numbers (`255`, `0.5`, `1. - 0.2`): a colour written by
    hand. Arithmetic on names (`index % 2 == 1` choosing between tokens) is not."""
    if not NUMBER.search(item):
        return False
    return not re.search(r'[A-Za-z_]', NUMBER.sub('', item))

def color_literals(text):
    """(line, snippet) of every colour written as a literal in `text` (Rust source)."""
    code = strip_code(text)
    found = []
    def line_of(pos):
        return code.count('\n', 0, pos) + 1
    for m in COLOR_CALL.finditer(code):
        args = call_arguments(code, m.end() - 1)
        hex_inside = re.search(r'(?<![\w])0x[0-9a-fA-F_]+', args)
        if hex_inside or any(literal_argument(a) for a in top_level_items(args)):
            found.append((line_of(m.start()), f'{m.group(1)}({" ".join(args.split())})'))
    for pattern in (HEX_COLOR, COLOR_STRUCT, NAMED_COLOR):
        for m in pattern.finditer(code):
            found.append((line_of(m.start()), m.group(0)))
    return sorted(set(found))

def check_color_tokens(root):
    root = Path(root)
    offenders = []
    for path in sorted(root.rglob('*.rs')):
        relative = path.relative_to(root).as_posix()
        if not relative.startswith(COLOR_SCOPES):
            continue
        for line, snippet in color_literals(path.read_text(encoding='utf-8')):
            offenders.append(f'{relative}:{line}: {snippet}')
    if offenders:
        raise ValueError('colour literals in screen code (use ui::theme tokens): ' + '; '.join(offenders))

if __name__ == '__main__':
    result = subprocess.run(['cargo', 'metadata', '--locked', '--no-deps', '--format-version', '1'],
                            cwd=ROOT, check=True, text=True, capture_output=True)
    validate(json.loads(result.stdout))
    check_unsafe(ROOT)
    check_color_tokens(ROOT)
    print('Architecture: 12 crates, allowed dependency direction and platform isolation passed')
    print('Unsafe: confined to ' + ', '.join(sorted(UNSAFE_ALLOWED)))
    print('Colours: screen code uses theme tokens only (' + ', '.join(COLOR_SCOPES) + ')')
