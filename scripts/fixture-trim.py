#!/usr/bin/env python3
"""Trims a recorded HAFAS response to a small fixture.

Usage: fixture-trim.py <response.json> [--keep N]

Every list keeps its first N - 1 items and its last one, N being 3 by
default, plus up to two items that report a cancellation or an unreachable
stop, so the fixtures still show those. Lists of the top level are where the
results are; nested lists are stops, notes and messages. The result is
printed as indented JSON.

The fixtures are a tiny part of what the API returns: the terms of use of the
RMV forbid storing or publishing a substantial part of its results.
"""

import argparse
import json
import sys

SIGNALS = ("cancelled", "partCancelled", "cancelledDeparture", "cancelledArrival")


def notable(item):
    """Whether an item, or anything in it, reports a cancellation or an
    unreachable stop."""
    if isinstance(item, dict):
        if (
            any(item.get(key) is True for key in SIGNALS)
            or item.get("reachable") is False
        ):
            return True
        return any(notable(value) for value in item.values())
    if isinstance(item, list):
        return any(notable(value) for value in item)
    return False


def trim(value, keep):
    if isinstance(value, dict):
        return {key: trim(child, keep) for key, child in value.items()}
    if isinstance(value, list):
        if len(value) > keep:
            picked = set(range(keep - 1)) | {len(value) - 1}
            extra = [
                i for i, item in enumerate(value) if i not in picked and notable(item)
            ]
            picked |= set(extra[:2])
            value = [value[i] for i in sorted(picked)]
        return [trim(child, keep) for child in value]
    return value


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("path")
    parser.add_argument("--keep", type=int, default=3)
    args = parser.parse_args()
    with open(args.path, encoding="utf-8") as file:
        value = json.load(file)
    json.dump(trim(value, args.keep), sys.stdout, ensure_ascii=False, indent=1)
    sys.stdout.write("\n")


if __name__ == "__main__":
    main()
