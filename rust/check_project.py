#!/usr/bin/env python3
"""Compare a local project's native conversion against the unchanged Python engine.

Project contents stay local. No private fixture is copied into the repository.
"""
import argparse
import hashlib
import itertools
import json
import math
from pathlib import Path
import subprocess
import sys
import tempfile
import time
import xml.etree.ElementTree as ET
import zipfile

ROOT = Path(__file__).resolve().parents[1]


def digest(stream):
    value = hashlib.sha256()
    for chunk in iter(lambda: stream.read(1024 * 1024), b''):
        value.update(chunk)
    return value.digest()


def xml_events(stream):
    stack = []
    for event, node in ET.iterparse(stream, events=('start', 'end')):
        if event == 'start':
            stack.append(node)
            yield event, node.tag, dict(node.attrib)
        else:
            yield event, node.tag, (node.text or '').strip(), (node.tail or '').strip()
            stack.pop()
            if stack:
                stack[-1].remove(node)
            node.clear()


def compare_xml(a, b, name):
    missing = object()
    for left, right in itertools.zip_longest(xml_events(a), xml_events(b), fillvalue=missing):
        if left == right:
            continue
        if left is missing or right is missing or left[:2] != right[:2]:
            raise AssertionError(f'XML structure differs: {name}')
        if left[0] != 'start':
            raise AssertionError(f'XML text differs: {name}')
        la, ra = left[2].copy(), right[2].copy()
        lt, rt = la.pop('transform', None), ra.pop('transform', None)
        if la != ra or (lt is None) != (rt is None):
            raise AssertionError(f'XML attributes differ: {name}')
        if lt is not None:
            lv, rv = [float(v) for v in lt.split()], [float(v) for v in rt.split()]
            if len(lv) != len(rv) or not all(math.isclose(x, y, rel_tol=1e-10, abs_tol=1e-9) for x, y in zip(lv, rv)):
                raise AssertionError(f'XML transform differs: {name}')


def compare_archives(python_path, rust_path, source_path):
    with zipfile.ZipFile(python_path) as a, zipfile.ZipFile(rust_path) as b, zipfile.ZipFile(source_path) as source:
        if a.namelist() != b.namelist() or a.comment != b.comment:
            raise AssertionError('Archive membership/order or comment differs')
        for name in a.namelist():
            ai, bi = a.getinfo(name), b.getinfo(name)
            for field in ('date_time', 'external_attr', 'internal_attr', 'comment'):
                if getattr(ai, field) != getattr(bi, field):
                    # Python's ZIP writer fills unspecified attributes with
                    # 0600. Rust deliberately retains the source's zero value.
                    if (field == 'external_attr' and source.getinfo(name).external_attr == 0
                            and ai.external_attr == 0o600 << 16 and bi.external_attr == 0):
                        continue
                    raise AssertionError(f'ZIP {field} differs: {name}')
            if name == 'Metadata/project_settings.config':
                if json.loads(a.read(name)) != json.loads(b.read(name)):
                    raise AssertionError('Project settings differ')
            else:
                with a.open(name) as left, b.open(name) as right:
                    same = digest(left) == digest(right)
                if not same:
                    if name.endswith('.model') or name == 'Metadata/model_settings.config':
                        with a.open(name) as left, b.open(name) as right:
                            compare_xml(left, right, name)
                    else:
                        raise AssertionError(f'Payload differs: {name}')
        return len(a.namelist())


def check_project(source, reference, binary):
    source, reference, binary = [Path(p).expanduser().resolve() for p in (source, reference, binary)]
    original = {}
    for p in (source, reference):
        with p.open('rb') as f:
            original[p] = digest(f)
    with tempfile.TemporaryDirectory(prefix='3mf-project-parity-') as directory:
        directory = Path(directory)
        pyout, rsout = directory/'python.3mf', directory/'rust.3mf'
        command = "import sys,json; sys.path.insert(0,sys.argv[1]); from universal_converter import convert; print(json.dumps(convert(*sys.argv[2:])))"
        start = time.perf_counter()
        oracle = subprocess.run([sys.executable, '-c', command, str(ROOT), str(source), str(reference), str(pyout)], capture_output=True, text=True, check=True)
        python_seconds = time.perf_counter() - start
        start = time.perf_counter()
        native = subprocess.run([str(binary), str(source), '--reference', str(reference), '-o', str(rsout), '--json'], capture_output=True, text=True, check=True)
        rust_seconds = time.perf_counter() - start
        left, right = json.loads(oracle.stdout), json.loads(native.stdout)
        if {k: sorted(v) for k, v in left.items()} != {k: sorted(v) for k, v in right.items()}:
            raise AssertionError('Conversion audit reports differ')
        members = compare_archives(pyout, rsout, source)
    for p, before in original.items():
        with p.open('rb') as f:
            if digest(f) != before:
                raise AssertionError(f'Input modified: {p}')
    return dict(parity='passed', members=members, python_seconds=round(python_seconds, 3), rust_seconds=round(rust_seconds, 3))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('source', type=Path)
    parser.add_argument('--reference', type=Path, required=True)
    parser.add_argument('--binary', type=Path, default=ROOT/'target/release'/('3mf-convert.exe' if sys.platform == 'win32' else '3mf-convert'))
    args = parser.parse_args()
    print(json.dumps(check_project(args.source, args.reference, args.binary), indent=2))


if __name__ == '__main__':
    main()
