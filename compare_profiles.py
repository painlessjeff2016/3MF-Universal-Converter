#!/usr/bin/env python3
"""Compare two trusted printer reference configurations."""

import argparse
import json

from printer_profile import PrinterProfile


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("source")
    parser.add_argument("target")
    args = parser.parse_args()

    source = PrinterProfile.load(args.source)
    target = PrinterProfile.load(args.target)

    a = source.settings
    b = target.settings

    shared = set(a) & set(b)

    different = sorted(
        key for key in shared if a[key] != b[key]
    )

    report = {
        "source": source.model,
        "target": target.model,
        "summary": {
            "source_settings": len(a),
            "target_settings": len(b),
            "identical": len(shared) - len(different),
            "different": len(different),
            "source_only": len(set(a) - set(b)),
            "target_only": len(set(b) - set(a)),
        },
        "differences": {
            key: {
                "source": a[key],
                "target": b[key],
            }
            for key in different
        },
        "source_only": {
            key: a[key]
            for key in sorted(set(a) - set(b))
        },
        "target_only": {
            key: b[key]
            for key in sorted(set(b) - set(a))
        },
    }

    print(json.dumps(report, indent=4, ensure_ascii=False))


if __name__ == "__main__":
    main()
