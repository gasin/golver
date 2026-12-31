"""Greedy stone and boundary reductions of generated puzzles with a forced main line."""
import argparse
import json
from concurrent.futures import ProcessPoolExecutor
from pathlib import Path

from .generate_forced import check_solver, score_one, scored_row
from .generate_tsumego import adjacent, chains, coord, coords, points


def deletions(item):
    """Keep the marked stone, turn and playing area fixed, including newly empty points."""
    setup = {k: item[k] for k in ('turn', 'area', 'black', 'white', 'target')}
    for color in ('black', 'white'):
        for q in sorted(set(setup[color]) - {setup['target']}):
            yield q, dict(setup, **{color: [s for s in setup[color] if s != q]})


def inward_walls(item):
    """Move the minimal enclosing white wall one intersection into the playing area."""
    area, black, white = (points(item[k]) for k in ('area', 'black', 'white'))
    wall = white - area
    if not black <= area or wall != adjacent(area):
        raise ValueError('expected all black stones inside a minimal white wall')
    for q in sorted(adjacent(wall) & (area - black - white)):
        smaller = area - {q}
        border = adjacent(smaller)
        inside = white & area
        if len(border) > len(wall) or len(list(chains(smaller))) != 1:
            continue
        if any(not adjacent(c) - smaller - border for c in chains(border)):
            continue
        if any(not adjacent(c) - black - inside - border for c in chains(black)):
            continue
        yield coord(q), dict(turn=item['turn'], target=item['target'], black=item['black'],
                             area=coords(smaller), white=coords(border | inside))


def wall_replacements(item):
    """Recolor one black stone touching a white chain with an outside liberty."""
    area, black, white = (points(item[k]) for k in ('area', 'black', 'white'))
    wall = set()
    for chain in chains(white):
        if adjacent(chain) - area - black - white:
            wall.update(chain)
    marker, = points([item['target']])
    target = next(c for c in chains(black) if marker in c)
    for q in sorted(black & area & adjacent(wall)):
        remaining = black - {q}
        if any(not (adjacent(c) - black - white) for c in chains(remaining)):
            continue
        mark = marker
        if q == marker:
            parts = list(chains(target - {q}))
            if len(parts) != 1:
                continue
            mark = min(parts[0])
        yield coord(q), dict(turn=item['turn'], target=coord(mark), black=coords(remaining),
                             white=coords(white | {q}), area=item['area'])

def same_opening(original, candidate):
    return bool(original['steps'] and candidate['steps']
                and original['value'] == candidate['value']
                and original['steps'][0]['move'] == candidate['steps'][0]['move'])


def has_replaceable_stone(item, score):
    """Reject only when a scored single replacement preserves the unique answer."""
    if not item['steps'] or item['steps'][0]['move'] == 'pass':
        raise ValueError('expected a unique initial board play')
    unknown = False
    for _, status, candidate in score(list(wall_replacements(item))):
        if status != 'scored':
            unknown = True
        elif same_opening(item, candidate):
            return True
    if unknown:
        raise ValueError('incomplete wall checks, increase the budget or check the input')
    return False


def after_first_key(item):
    """Collection deduplication only. Histories may still differ in the solver."""
    if not item['steps'] or item['steps'][0]['move'] == 'pass':
        raise ValueError('expected a unique initial board play')
    area, black, white = (points(item[k]) for k in ('area', 'black', 'white'))
    q, = points([item['steps'][0]['move']])
    marker, = points([item['target']])
    if q not in area - black - white:
        raise ValueError('invalid opening point')
    own, other = (black, white) if item['turn'] == 'B' else (white, black)
    own.add(q)
    captured = set()
    for chain in chains(other):
        if not adjacent(chain) - own:
            captured.update(chain)
    other.difference_update(captured)
    block = next(c for c in chains(own) if q in c)
    ban = set()
    if len(block) == len(captured) == 1 and captured <= area and adjacent(block) - other == captured:
        ban = captured
    target = next((c for c in chains(black) if marker in c), set())
    parts = (black, white, target, area, ban)
    direct = tuple(tuple(sorted(c)) for c in parts)
    reflected = tuple(tuple(sorted((y, x) for x, y in c)) for c in parts)
    return item['turn'], item['value'], min(direct, reflected)


def merge_after_first(items):
    """Keep the earliest representative in input order."""
    seen = set()
    for item in items:
        key = after_first_key(item)
        if key not in seen:
            seen.add(key)
            yield item


def signature(item):
    return item['value'], tuple(s['move'] for s in item['steps'])


def reduce_puzzle(item, score, *, trim_wall=False):
    """Recheck the whole puzzle after every deletion. Keep failures separate from unknowns."""
    original = signature(item)
    if not original[1] or original[1][0] == 'pass':
        raise ValueError('expected a unique initial board play')
    edits = inward_walls if trim_wall else deletions
    removed = []
    while True:
        report = {}
        choice = None
        for q, status, candidate in score(list(edits(item))):
            if status != 'scored':
                report[q] = status
            elif signature(candidate) != original:
                report[q] = 'changed'
            elif choice is None:
                choice = q, candidate
        if choice is None:
            if trim_wall:
                return dict(item, trimmed=removed, wall_checks=report)
            return dict(item, removed=removed, deletion_checks=report)
        q, item = choice
        removed.append(q)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('input', type=Path, help='selected rows from generate_forced.py in JSONL')
    parser.add_argument('output', type=Path)
    parser.add_argument('--cli', type=Path)
    parser.add_argument('--budget', type=int)
    parser.add_argument('--workers', type=int, default=1)
    modes = parser.add_mutually_exclusive_group()
    modes.add_argument('--merge-after-first', action='store_true',
                       help='keep one puzzle per position after the unique opening move')
    modes.add_argument('--exclude-replaceable', action='store_true',
                       help='exclude puzzles with a replaceable black stone next to the white wall')
    modes.add_argument('--trim-wall', action='store_true',
                       help='shrink the room by moving its white wall instead of deleting stones')
    args = parser.parse_args()
    if args.merge_after_first:
        with args.input.open() as src, args.output.open('x') as out:
            for item in merge_after_first(map(scored_row, src)):
                print(json.dumps(item), file=out)
        return
    if args.cli is None or args.budget is None:
        parser.error('--cli and --budget are required for rescoring')
    if min(args.budget, args.workers) <= 0:
        parser.error('budget and workers must be positive')

    check_solver(args.cli)
    with ProcessPoolExecutor(args.workers) as pool:
        def score(rows):
            tasks = [(args.cli.resolve(), r, args.budget, False) for _, r in rows]
            for (q, _), (status, result) in zip(rows, pool.map(score_one, tasks), strict=True):
                yield q, status, result

        with args.input.open() as src, args.output.open('x') as out:
            for r in map(scored_row, src):
                if args.exclude_replaceable:
                    if has_replaceable_stone(r, score):
                        continue
                    result = r
                else:
                    result = reduce_puzzle(r, score, trim_wall=args.trim_wall)
                print(json.dumps(result), file=out, flush=True)


if __name__ == '__main__':
    main()
