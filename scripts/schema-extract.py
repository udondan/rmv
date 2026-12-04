#!/usr/bin/env python3
"""Reduces the HAFAS XSD and WADLs to the structure the drift test needs.

Usage: schema-extract.py <dir>

<dir> holds `rest.xsd` and one `<service>.wadl` per service. The result,
printed as JSON, keeps names, types, cardinality, enumeration values and the
options and defaults of parameters. It drops every documentation text.
"""

import json
import sys
import xml.etree.ElementTree as ET  # nosec B405 - parses local, trusted schema files
from pathlib import Path

XS = "{http://www.w3.org/2001/XMLSchema}"
WADL = "{http://wadl.dev.java.net/2009/02}"

# The services the client uses.
SERVICES = [
    "arrivalBoard",
    "departureBoard",
    "journeyDetail",
    "location.name",
    "location.nearbystops",
    "recon",
    "trip",
]


GROUPS = (f"{XS}sequence", f"{XS}choice", f"{XS}all")


def scale(occurs, factor):
    """A `maxOccurs` times the one of the enclosing groups."""
    if occurs == "unbounded" or factor == "unbounded":
        return "unbounded"
    return int(occurs) * factor


def local(name):
    """Drops a namespace prefix like `xs:`."""
    return name.split(":", 1)[-1] if name else name


class Schema:
    def __init__(self, root):
        self.types = {}
        self.enums = {}
        self.elements = {}
        self.groups = {
            g.get("name"): g
            for g in root.findall(f"{XS}attributeGroup")
            if g.get("name")
        }
        self.global_elements = {
            e.get("name"): e for e in root.findall(f"{XS}element") if e.get("name")
        }
        for simple in root.findall(f"{XS}simpleType"):
            self.simple(simple.get("name"), simple)
        for complex_type in root.findall(f"{XS}complexType"):
            self.complex(complex_type.get("name"), complex_type)
        for name, element in sorted(self.global_elements.items()):
            self.elements[name] = self.element_type(name, element)

    def simple(self, name, simple):
        restriction = simple.find(f"{XS}restriction")
        if restriction is None:
            return local(name)
        values = [e.get("value") for e in restriction.findall(f"{XS}enumeration")]
        if values:
            self.enums[name] = values
            return name
        return local(restriction.get("base"))

    def element_type(self, name, element):
        """The type name of an element, naming an anonymous type after it."""
        if element.get("type"):
            return local(element.get("type"))
        inline = element.find(f"{XS}complexType")
        if inline is not None:
            self.complex(name, inline)
            return name
        inline = element.find(f"{XS}simpleType")
        if inline is not None:
            return self.simple(name, inline)
        return "anyType"

    def complex(self, name, node):
        entry = {"base": None, "elements": {}, "attributes": {}}
        self.types[name] = entry
        content = node.find(f"{XS}complexContent")
        if content is None:
            content = node.find(f"{XS}simpleContent")
            if content is not None:
                entry["text"] = True
        if content is not None:
            derived = content.find(f"{XS}extension")
            if derived is None:
                derived = content.find(f"{XS}restriction")
            entry["base"] = local(derived.get("base"))
            node = derived
        self.particles(name, node, entry, 1, 1)
        self.attributes(name, node, entry)

    def particles(self, owner, node, entry, min_factor, max_factor):
        for child in node:
            if child.tag in GROUPS:
                self.group(owner, child, entry, min_factor, max_factor)
            elif child.tag == f"{XS}element":
                self.child_element(owner, child, entry, min_factor, max_factor)
            elif child.tag == f"{XS}any":
                entry["any"] = True

    def group(self, owner, child, entry, min_factor, max_factor):
        """A sequence, choice or all, whose occurrence scales its children."""
        # A choice makes each branch optional.
        lo = 0 if child.tag == f"{XS}choice" else int(child.get("minOccurs", "1"))
        hi = scale(child.get("maxOccurs", "1"), max_factor)
        self.particles(owner, child, entry, min_factor * lo, hi)

    def child_element(self, owner, child, entry, min_factor, max_factor):
        ref = child.get("ref")
        if ref:
            name = local(ref)
            target = self.global_elements.get(name)
            kind = "anyType" if target is None else self.element_type(name, target)
        else:
            name = child.get("name")
            kind = self.element_type(f"{owner}.{name}", child)
        entry["elements"][name] = {
            "type": kind,
            "min": int(child.get("minOccurs", "1")) * min_factor,
            "max": scale(child.get("maxOccurs", "1"), max_factor),
        }

    def attributes(self, owner, node, entry):
        for child in node:
            if child.tag == f"{XS}attribute":
                self.attribute(owner, child, entry)
            elif child.tag == f"{XS}attributeGroup":
                group = self.groups.get(local(child.get("ref")))
                if group is not None:
                    self.attributes(owner, group, entry)

    def attribute(self, owner, child, entry):
        name = child.get("name") or local(child.get("ref"))
        attribute = {
            "type": self.attribute_type(f"{owner}@{name}", child),
            "required": child.get("use") == "required",
        }
        if child.get("default") is not None:
            attribute["default"] = child.get("default")
        entry["attributes"][name] = attribute

    def attribute_type(self, name, child):
        if child.get("type"):
            return local(child.get("type"))
        inline = child.find(f"{XS}simpleType")
        return "string" if inline is None else self.simple(name, inline)


def service(path):
    root = ET.parse(path).getroot()  # nosec B314 - local, trusted schema file
    params = {}
    for param in root.iter(f"{WADL}param"):
        entry = {
            "type": local(param.get("type")),
            "required": param.get("required") == "true",
        }
        if param.get("default") is not None:
            entry["default"] = param.get("default")
        if param.get("repeating") == "true":
            entry["repeating"] = True
        options = [o.get("value") for o in param.findall(f"{WADL}option")]
        if options:
            entry["options"] = options
        params[param.get("name")] = entry
    responses = sorted(
        {
            local(r.get("element"))
            for r in root.iter(f"{WADL}representation")
            if r.get("element")
        }
    )
    return {"params": params, "responses": responses}


def main():
    directory = Path(sys.argv[1])
    root = ET.parse(directory / "rest.xsd").getroot()  # nosec B314 - local, trusted schema file
    schema = Schema(root)
    result = {
        "version": root.get("version"),
        "elements": schema.elements,
        "types": dict(sorted(schema.types.items())),
        "enums": dict(sorted(schema.enums.items())),
        "services": {name: service(directory / f"{name}.wadl") for name in SERVICES},
    }
    json.dump(result, sys.stdout, indent=1, sort_keys=False, ensure_ascii=False)
    sys.stdout.write("\n")


if __name__ == "__main__":
    main()
