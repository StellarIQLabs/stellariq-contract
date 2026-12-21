#!/usr/bin/env python3
"""Validate deployment records using the supported JSON Schema subset."""

import json
import re
import sys
from pathlib import Path


TYPE_CHECKS = {
    "object": lambda value: isinstance(value, dict),
    "array": lambda value: isinstance(value, list),
    "string": lambda value: isinstance(value, str),
    "integer": lambda value: isinstance(value, int) and not isinstance(value, bool),
    "number": lambda value: isinstance(value, (int, float))
    and not isinstance(value, bool),
    "boolean": lambda value: isinstance(value, bool),
    "null": lambda value: value is None,
}


def validate(value, schema, path="$"):
    errors = []
    expected_type = schema.get("type")
    if expected_type is not None:
        type_check = TYPE_CHECKS.get(expected_type)
        if type_check is None:
            return [f"{path}: unsupported schema type {expected_type!r}"]
        if not type_check(value):
            return [f"{path}: expected {expected_type}"]

    if "enum" in schema and value not in schema["enum"]:
        errors.append(f"{path}: value is not one of {schema['enum']!r}")

    if isinstance(value, str) and "pattern" in schema:
        if re.search(schema["pattern"], value) is None:
            errors.append(f"{path}: value does not match {schema['pattern']!r}")

    if isinstance(value, dict):
        properties = schema.get("properties", {})
        for required in schema.get("required", []):
            if required not in value:
                errors.append(f"{path}.{required}: required property is missing")

        for key, item in value.items():
            if key in properties:
                errors.extend(validate(item, properties[key], f"{path}.{key}"))
            elif schema.get("additionalProperties") is False:
                errors.append(f"{path}.{key}: additional property is not allowed")

    if isinstance(value, list) and "items" in schema:
        for index, item in enumerate(value):
            errors.extend(validate(item, schema["items"], f"{path}[{index}]"))

    return errors


def main():
    repo_root = Path(__file__).resolve().parents[1]
    deployments_dir = repo_root / "deployments"
    schema_path = deployments_dir / "schema.json"

    with schema_path.open(encoding="utf-8") as schema_file:
        schema = json.load(schema_file)

    records = sorted(deployments_dir.glob("*-*.json"))
    if not records:
        print(f"ERROR: no deployment records found in {deployments_dir}", file=sys.stderr)
        return 1

    failed = False
    for record_path in records:
        try:
            with record_path.open(encoding="utf-8") as record_file:
                record = json.load(record_file)
        except (OSError, json.JSONDecodeError) as error:
            print(f"ERROR: {record_path.name}: {error}", file=sys.stderr)
            failed = True
            continue

        errors = validate(record, schema)
        if errors:
            for error in errors:
                print(f"ERROR: {record_path.name}: {error}", file=sys.stderr)
            failed = True
        else:
            print(f"OK: {record_path.name}")

    return 1 if failed else 0


if __name__ == "__main__":
    raise SystemExit(main())
