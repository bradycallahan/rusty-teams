"""Validate the complete Windows demo report before printing any of it to CI."""

import argparse
from datetime import datetime
import json
from pathlib import Path
import re


def unique_fields(pairs):
    obj = dict(pairs)
    if len(obj) != len(pairs):
        raise ValueError("duplicate evidence field")
    return obj


def validate(text, digest):
    proof = json.loads(text, object_pairs_hook=unique_fields)
    if not isinstance(proof, dict) or proof.keys() != {
        "schema", "utc", "sha256", "signature", "status", "deploymentApproved",
        "authenticated", "profiles",
    }:
        raise ValueError("unexpected report fields")
    if (type(proof["schema"]) is not int or proof["schema"] != 1
            or proof["signature"] != "NotSigned" or proof["status"] != "DEMO_PASS"
            or proof["authenticated"] is not False or proof["deploymentApproved"] is not False):
        raise ValueError("expected an unsigned, unauthenticated demo only")
    if (not re.fullmatch(r"[a-fA-F0-9]{64}", digest)
            or not isinstance(proof["sha256"], str) or proof["sha256"] != digest.upper()):
        raise ValueError("unexpected executable digest")
    utc = proof["utc"]
    if not isinstance(utc, str) or not re.fullmatch(r"\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d\.\d{7}Z", utc):
        raise ValueError("expected a UTC round-trip timestamp")
    datetime.strptime(utc[:19], "%Y-%m-%dT%H:%M:%S")
    rows = proof["profiles"]
    if not isinstance(rows, list) or len(rows) != 2:
        raise ValueError("expected two demo observations")
    for row, mode in zip(rows, ("--demo", "--demo-personal")):
        expected = dict(mode=mode, snapshots=12, tcp=0, udp=0, window=True, alive=True, blockedFiles=0)
        # Python equality alone treats false as zero and true as one.
        if row != expected or any(type(row[k]) is not type(v) for k, v in expected.items()):
            raise ValueError("missing, extra or failed demo observations")
    return proof


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("report", type=Path)
    parser.add_argument("digest")
    args = parser.parse_args()
    try:
        evidence = validate(args.report.read_text(encoding="utf-8"), args.digest)
    except (ValueError, RecursionError, OSError):
        raise SystemExit("Invalid lab evidence. No report emitted.") from None
    print("LAB_EVIDENCE=" + json.dumps(evidence, separators=(",", ":")))
