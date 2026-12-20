"""Greedy stone and boundary reductions of generated puzzles with a forced main line."""
import argparse
import json
from concurrent.futures import ProcessPoolExecutor
from pathlib import Path

from .generate_forced import score_one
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
    parser.add_argument('--cli', type=Path, required=True)
    parser.add_argument('--budget', type=int, required=True)
    parser.add_argument('--workers', type=int, default=1)
    parser.add_argument('--trim-wall', action='store_true',
                        help='shrink the room by moving its white wall instead of deleting stones')
    args = parser.parse_args()
    if min(args.budget, args.workers) <= 0:
        parser.error('budget and workers must be positive')

    with ProcessPoolExecutor(args.workers) as pool:
        def score(rows):
            tasks = [(args.cli.resolve(), r, args.budget, False) for _, r in rows]
            for (q, _), (status, result) in zip(rows, pool.map(score_one, tasks), strict=True):
                yield q, status, result

        with args.input.open() as src, args.output.open('x') as out:
            for r in map(json.loads, src):
                print(json.dumps(reduce_puzzle(r, score, trim_wall=args.trim_wall)), file=out, flush=True)


if __name__ == '__main__':
    main()
