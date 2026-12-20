"""Read Thomas Wolf's GoTools life-and-death setup records from the research ZIP."""

import gzip
import re
import zlib
from collections.abc import Iterable, Iterator
from dataclasses import dataclass
from pathlib import Path, PurePosixPath
from zipfile import BadZipFile, ZipFile


class FormatError(ValueError):
    pass


@dataclass(frozen=True)
class GoToolsProblem:
    problem_id: str
    source_group: str
    black: frozenset[str]
    white: frozenset[str]
    targets: tuple[str, ...]
    issue: str | None = None


GROUP = re.compile(r"(d[0-9]{4}p)\.gz", re.IGNORECASE | re.ASCII)
HEADER = re.compile(r"\$\s*([Pp][0-9]{7})\s*")
SETUP = re.compile(r"((?:[?A][A-S]{2})+)((?:\[[A-S]{2}\])*)")


def _problem(group: str, identifier: str, encoded: str) -> GoToolsProblem:
    match = SETUP.fullmatch(encoded)
    if match is None:
        raise FormatError(f"{group}/{identifier}: invalid stone or target encoding")
    stones, marked = match.groups()
    black: set[str] = set()
    white: set[str] = set()
    for i in range(0, len(stones), 3):
        point = stones[i + 1 : i + 3].lower()
        color = black if stones[i] == "A" else white
        color.add(point)
    targets = tuple(point.lower() for point in re.findall(r"\[([A-S]{2})\]", marked))
    if any(point not in black and point not in white for point in targets):
        raise FormatError(f"{group}/{identifier}: marked target has no stone")
    issue = "overlapping_stones" if black & white else None
    return GoToolsProblem(identifier, group, frozenset(black), frozenset(white), targets, issue)


def _records(lines: Iterable[str], group: str) -> Iterator[GoToolsProblem]:
    stream = iter(lines)
    seen: set[str] = set()
    for raw in stream:
        line = raw.rstrip("\r\n")
        if not line.startswith("$"):
            # The file preamble and the published variations are not position input.
            continue
        header = HEADER.fullmatch(line)
        if header is None:
            raise FormatError(f"{group}: invalid problem identifier")
        identifier = header[1].upper()
        if identifier[1:5] != group[1:5] or identifier in seen:
            raise FormatError(f"{group}/{identifier}: misplaced or repeated identifier")
        seen.add(identifier)
        parts = []
        for raw_setup in stream:
            part = raw_setup.rstrip("\r\n")
            if part.endswith("\\"):
                parts.append(part[:-1])
            else:
                parts.append(part)
                break
        else:
            raise FormatError(f"{group}/{identifier}: incomplete setup")
        yield _problem(group, identifier, "".join(parts))
    if not seen:
        raise FormatError(f"{group}: no problem records")


def iter_problems(archive: Path) -> Iterator[GoToolsProblem]:
    """Yield records by group name, then source order, without extracting any files."""
    try:
        with ZipFile(archive) as outer:
            groups = {}
            for member in outer.infolist():
                name = PurePosixPath(member.filename).name
                match = GROUP.fullmatch(name)
                if match and not member.is_dir():
                    group = match[1].lower()
                    if group in groups:
                        raise FormatError(f"{group}: duplicate source group in ZIP")
                    groups[group] = member
            if not groups:
                raise FormatError("ZIP contains no GoTools dNNNNp.gz groups")
            for group, member in sorted(groups.items()):
                with outer.open(member) as compressed, gzip.open(
                    compressed, mode="rt", encoding="ascii"
                ) as source:
                    yield from _records(source, group)
    except (BadZipFile, gzip.BadGzipFile, EOFError, zlib.error, UnicodeError) as exc:
        raise FormatError("Unreadable GoTools ZIP, gzip stream, or record text") from exc
