# SPDX-FileCopyrightText: The Foliolight Contributors
# SPDX-License-Identifier: Apache-2.0
"""Minimal offline JSON Schema Draft 2020-12 checker using Python stdlib only."""

from __future__ import annotations

import datetime as dt
import json
import re
from pathlib import Path
from typing import Any

URI_RE = re.compile(r"^[a-zA-Z][a-zA-Z0-9+.-]*://[^\s]+$")
EMAIL_RE = re.compile(r"^[^@\s]+@[^@\s]+\.[^@\s]+$")
DATE_RE = re.compile(r"^\d{4}-\d{2}-\d{2}$")
DATETIME_RE = re.compile(
    r"^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}(?:\.\d+)?(?:Z|[+-]\d{2}:\d{2})$"
)


class SchemaRegistry:
    """Offline registry of bundled JSON schemas indexed by $id."""

    def __init__(self, structure_dir: Path) -> None:
        self.by_id: dict[str, dict[str, Any]] = {}
        self.by_slug: dict[str, dict[str, Any]] = {}
        for path in sorted(structure_dir.glob("*.json")):
            schema = json.loads(path.read_text(encoding="utf-8"))
            schema_id = schema.get("$id")
            if isinstance(schema_id, str):
                self.by_id[schema_id] = schema
            # fedramp-<slug>-schema-2026-06-24.json -> <slug>
            m = re.match(r"^fedramp-(.+)-schema-\d{4}-\d{2}-\d{2}\.json$", path.name)
            if m:
                self.by_slug[m.group(1)] = schema

    def resolve_ref(self, ref: str, current_root: dict[str, Any]) -> tuple[dict[str, Any], dict[str, Any]]:
        if ref.startswith("#"):
            target_root = current_root
            fragment = ref[1:]
        elif "#" in ref:
            base, fragment = ref.split("#", 1)
            if base not in self.by_id:
                raise KeyError(f"unresolved external $ref: {ref}")
            target_root = self.by_id[base]
        else:
            if ref not in self.by_id:
                raise KeyError(f"unresolved external $ref: {ref}")
            return self.by_id[ref], self.by_id[ref]

        node: Any = target_root
        for part in fragment.lstrip("/").split("/"):
            if not part:
                continue
            key = part.replace("~1", "/").replace("~0", "~")
            node = node[key]
        return node, target_root


def _check_type(value: Any, expected: str) -> bool:
    if expected == "object":
        return isinstance(value, dict)
    if expected == "array":
        return isinstance(value, list)
    if expected == "string":
        return isinstance(value, str)
    if expected == "boolean":
        return isinstance(value, bool)
    if expected == "integer":
        return isinstance(value, int) and not isinstance(value, bool)
    if expected == "number":
        return isinstance(value, (int, float)) and not isinstance(value, bool)
    if expected == "null":
        return value is None
    return True


def _check_format(value: str, fmt: str) -> bool:
    if fmt == "uri":
        return bool(URI_RE.match(value))
    if fmt == "email":
        return bool(EMAIL_RE.match(value))
    if fmt == "date":
        if not DATE_RE.match(value):
            return False
        try:
            dt.date.fromisoformat(value)
            return True
        except ValueError:
            return False
    if fmt == "date-time":
        if not DATETIME_RE.match(value):
            return False
        try:
            dt.datetime.fromisoformat(value.replace("Z", "+00:00"))
            return True
        except ValueError:
            return False
    return True


def validate_instance(
    instance: Any,
    schema: dict[str, Any],
    registry: SchemaRegistry,
    root_schema: dict[str, Any] | None = None,
    pointer: str = "",
) -> list[str]:
    """Return a list of validation errors (empty means valid)."""
    root = root_schema if root_schema is not None else schema
    errors: list[str] = []
    loc = pointer or "/"

    if "$ref" in schema:
        ref_schema, ref_root = registry.resolve_ref(schema["$ref"], root)
        errors.extend(validate_instance(instance, ref_schema, registry, ref_root, pointer))

    expected_type = schema.get("type")
    if isinstance(expected_type, str):
        if not _check_type(instance, expected_type):
            errors.append(f"{loc}: expected type {expected_type}, got {type(instance).__name__}")
            return errors
    elif isinstance(expected_type, list):
        if not any(_check_type(instance, t) for t in expected_type):
            errors.append(f"{loc}: expected one of {expected_type}, got {type(instance).__name__}")
            return errors

    if "const" in schema and instance != schema["const"]:
        errors.append(f"{loc}: expected const {schema['const']!r}, got {instance!r}")

    if "enum" in schema and instance not in schema["enum"]:
        errors.append(f"{loc}: value {instance!r} not in enum {schema['enum']!r}")

    if isinstance(instance, str):
        if "pattern" in schema and not re.search(schema["pattern"], instance):
            errors.append(f"{loc}: string {instance!r} does not match pattern {schema['pattern']!r}")
        if "format" in schema and not _check_format(instance, schema["format"]):
            errors.append(f"{loc}: string {instance!r} fails format {schema['format']!r}")

    if isinstance(instance, dict):
        for req in schema.get("required", ()):
            if req not in instance:
                errors.append(f"{loc}: missing required property {req!r}")
        props = schema.get("properties", {})
        for key, prop_schema in props.items():
            if key in instance:
                child_ptr = f"{pointer}/{key}"
                errors.extend(
                    validate_instance(instance[key], prop_schema, registry, root, child_ptr)
                )

    if isinstance(instance, list):
        if "minItems" in schema and len(instance) < schema["minItems"]:
            errors.append(f"{loc}: array length {len(instance)} < minItems {schema['minItems']}")
        if "maxItems" in schema and len(instance) > schema["maxItems"]:
            errors.append(f"{loc}: array length {len(instance)} > maxItems {schema['maxItems']}")
        if "items" in schema and isinstance(schema["items"], dict):
            for idx, item in enumerate(instance):
                errors.extend(
                    validate_instance(item, schema["items"], registry, root, f"{pointer}/{idx}")
                )
        if "contains" in schema:
            matched = any(
                not validate_instance(item, schema["contains"], registry, root, f"{pointer}/{idx}")
                for idx, item in enumerate(instance)
            )
            if not matched:
                errors.append(f"{loc}: array does not satisfy 'contains'")

    if "if" in schema and "then" in schema:
        if not validate_instance(instance, schema["if"], registry, root, pointer):
            errors.extend(validate_instance(instance, schema["then"], registry, root, pointer))

    for sub in schema.get("allOf", ()):
        errors.extend(validate_instance(instance, sub, registry, root, pointer))

    return errors
