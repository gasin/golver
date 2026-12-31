"""Read canonical CLI values shared by generation, training and benchmarks."""
from fractions import Fraction
import json
from pathlib import Path
import re

SPEC_VERSION = json.loads((Path(__file__).resolve().parents[1] /
                           "fixtures/benchmarks/spec-v3.json").read_text())["spec_version"]

_COMPONENT = r"-?\d+(?:/[1-9]\d*)?"
KO = re.compile(rf"Ko\(({_COMPONENT}),({_COMPONENT})\)")


def parse_value(value):
    if value in ("Alive", "Dead"):
        return value
    match = KO.fullmatch(value) if isinstance(value, str) else None
    if match:
        pair = tuple(map(Fraction, match.groups()))
        if tuple(map(str, pair)) == match.groups():
            return pair
    raise ValueError(f"invalid exact move value: {value!r}")
