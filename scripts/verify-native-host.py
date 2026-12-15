"""Verify repository-owned pinned host sources; --record refreshes review patches from cached .crate archives."""
import difflib
import hashlib
import json
import os
from pathlib import Path
import sys
import tarfile
import tomllib

ROOT = Path(__file__).resolve().parent.parent
PATCHES = ROOT / 'patches/native-host'
MANIFEST = PATCHES / 'sources.json'
CRATES = ['tao-0.34.8', 'wry-0.53.5', 'dioxus-desktop-0.7.10', 'dioxus-core-0.7.10']

def digest(data):
    # Git checkouts may use CRLF; upstream Rust/Kotlin sources are UTF-8 text.
    return hashlib.sha256(data.replace(b'\r\n', b'\n')).hexdigest()

if '--record' in sys.argv:
    PATCHES.mkdir(parents=True, exist_ok=True)
    metadata = {}
    cache = Path(os.environ.get('CARGO_HOME', Path.home() / '.cargo')) / 'registry/cache'
    for crate in CRATES:
        archive = next(cache.glob(f'*/{crate}.crate'))
        changes = []
        diff = []
        with tarfile.open(archive) as upstream:
            originals = {m.name.split('/', 1)[1]: upstream.extractfile(m).read()
                         for m in upstream.getmembers() if m.isfile()}
        for path in sorted((ROOT / 'vendor' / crate).rglob('*')):
            if not path.is_file():
                continue
            relative = path.relative_to(ROOT / 'vendor' / crate).as_posix()
            before = originals.get(relative, b'')
            after = path.read_bytes()
            if digest(before) != digest(after):
                changes.append(relative)
                diff.extend(difflib.unified_diff(before.decode('utf-8-sig').replace('\r\n', '\n').splitlines(True),
                            after.decode('utf-8-sig').replace('\r\n', '\n').splitlines(True),
                            fromfile=f'a/{relative}', tofile=f'b/{relative}'))
        (PATCHES / f'{crate}.patch').write_text(''.join(diff), encoding='utf-8', newline='\n')
        metadata[crate] = {'archive_sha256': hashlib.sha256(archive.read_bytes()).hexdigest(),
                          'vcs': json.loads((ROOT/'vendor'/crate/'.cargo_vcs_info.json').read_text()),
                          'changed_files': changes}
    files = {p.relative_to(ROOT).as_posix(): digest(p.read_bytes())
             for p in sorted((ROOT/'vendor').rglob('*')) if p.is_file()}
    MANIFEST.write_text(json.dumps({'crates': metadata, 'files': files}, indent=2)+'\n', encoding='utf-8')

manifest = json.loads(MANIFEST.read_text())
actual = {p.relative_to(ROOT).as_posix(): digest(p.read_bytes())
          for p in sorted((ROOT/'vendor').rglob('*')) if p.is_file()}
assert actual == manifest['files'], 'Vendored source differs from recorded review manifest'
lock = tomllib.loads((ROOT/'Cargo.lock').read_text())
config = tomllib.loads((ROOT/'Cargo.toml').read_text())
for crate in CRATES:
    name, version = crate.rsplit('-', 1)
    assert config['patch']['crates-io'][name]['path'] == f'vendor/{crate}'
    entry = next(p for p in lock['package'] if p['name'] == name and p['version'] == version)
    assert 'source' not in entry, f'{crate} resolved from registry'
    print(f'PASS {crate}: repository source; {len(manifest["crates"][crate]["changed_files"])} reviewed files')
print(f'PASS {len(actual)} source/licence files verified; registry contents not used')
