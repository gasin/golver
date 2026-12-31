"""Rank generated tsumego by consecutive unique optimal decisions for the first player."""
import argparse
from collections import Counter
from concurrent.futures import ProcessPoolExecutor
import json
from pathlib import Path
import subprocess
from tempfile import TemporaryDirectory

from ..exact_values import SPEC_VERSION, parse_value
from .generate_tsumego import build, points, positions, sgf


def check_solver(cli):
    version = subprocess.check_output([cli.resolve(), '--version'], text=True).strip()
    if not version.endswith(f'(tsumego-spec {SPEC_VERSION})'):
        raise ValueError(f'incompatible solver: {version}')


def scored_row(text):
    row = json.loads(text)
    if row.get('spec_version') != SPEC_VERSION:
        raise ValueError('missing or incompatible spec_version, rescore the input diagrams')
    parse_value(row['value'])
    for branch in row.get('refutations', {}).values():
        parse_value(branch['value'])
        for value in branch['replies'].values():
            parse_value(value)
    return row


def parse_line(text):
    header, *rows, end = text.splitlines()
    info = dict(x.split('=') for x in header.split())
    steps = []
    parse_value(info['value'])
    score = int(info['score'])
    for i, row in enumerate(rows):
        label, move, legal, *items = row.split()
        alternatives = {q: int(n) for q, n in (field.split('=') for field in items)}
        if (label != 'play' or move not in alternatives or len(alternatives) > int(legal)
                or i % 2 == 0 and len(alternatives) != 1
                or alternatives[move] != max(alternatives.values())
                or alternatives[move] != score - (i+1)//2):
            raise ValueError('invalid forced continuation')
        steps.append(dict(move=move, legal=int(legal), choices=alternatives))
    stop = [] if end == 'terminal' else end.split()[1:]
    if (score != (len(steps)+1)//2 or end != 'terminal' and
            (not end.startswith('choice ') or len(stop) < 2 or len(steps) % 2)):
        raise ValueError('inconsistent forced length')
    return dict(value=info['value'], score=score, steps=steps, stop=stop)


def passes(line):
    return sum(step['move'] == 'pass' for step in line['steps'])


def parse(text, refutations=False):
    if text.strip() == 'Unknown':
        return None
    main, *branches = text.strip().split('\nmistake ')
    result = parse_line(main)
    result['work'] = int(dict(w.split('=') for w in main.splitlines()[0].split())['work'])
    if not refutations:
        return result
    lines = {}
    for branch in branches:
        header, body = branch.split('\n', 1)
        move, value, score, *items = header.split()
        replies = dict(w.split('=') for w in items)
        for reply in replies.values():
            parse_value(reply)
        line = parse_line(f'{value} {score}\n{body}')
        if (move in lines or move == 'pass' or line['value'] == result['value']
                or line['score'] and (len(replies) != line['steps'][0]['legal']
                or replies.get(line['steps'][0]['move']) != line['value'])):
            raise ValueError('inconsistent refutation')
        lines[move] = dict(line, replies=replies)
    if result['steps']:
        first = result['steps'][0]
        if first['move'] in lines or len(lines) != first['legal'] - 1 - int(first['move'] != 'pass'):
            raise ValueError('missing or invalid wrong moves')
    ranked = [q for q in lines if lines[q]['score']]
    best = min(ranked, key=lambda q: (-lines[q]['score'], passes(lines[q]), q), default=None)
    depth = lines[best]['score'] if best else 0
    return dict(result, refutations=lines, trap=best, depth=depth, balance=min(result['score'], depth))


def empty_count(item):
    """Only initially empty intersections inside XQ."""
    return len(set(item['area']).difference(item['black'], item['white']))


def forced_replies(item):
    """Count successive unique opponent decisions from move two on the recorded line."""
    count = 0
    for reply in item['steps'][1::2]:
        if len(reply['choices']) != 1:
            break
        count += 1
    return count


def different_reply_mistakes(item):
    """Wrong placements that cannot be punished at the solution point."""
    answer = item['steps'][0]['move']
    if answer == 'pass':
        return []
    mistakes = []
    for move, branch in item['refutations'].items():
        # The engine lists every reply beating the original value, including
        # suboptimal punishments. A terminal mistake needs no reply.
        punishments = branch['steps'][0]['choices'] if branch['steps'] else branch['stop']
        if punishments and answer not in punishments:
            mistakes.append(move)
    return mistakes


def distinct_counters(item):
    """Group wrong moves by the unique reply that reverses life and death.

    Require at least two forced replies in the chosen refutation. Ignore
    lines padded by passes, both in the solution and in the refutation.
    """
    opposite = {'Alive': 'Dead', 'Dead': 'Alive'}.get(item['value'])
    if not opposite or passes(item):
        return {}
    groups = {}
    for move, branch in item['refutations'].items():
        if branch['value'] != opposite or branch['score'] < 2 or passes(branch):
            continue
        groups.setdefault(branch['steps'][0]['move'], []).append(move)
    return groups


def rank(item):
    if 'refutations' not in item:
        return (-item['score'], item['sgf'])
    branch = item['refutations'].get(item['trap'])
    return (-item['balance'], passes(item) + (passes(branch) if branch else 0),
            -item['depth'], -item['score'], item['sgf'])


def score_one(task):
    cli, item, budget, refutations = task
    with TemporaryDirectory() as tmp:
        path = Path(tmp)/'p.sgf'
        path.write_text(sgf(item))
        cmd = [cli, 'forced-line', '--sgf', path, '--budget', str(budget)]
        if refutations:
            cmd.append('--refutations')
        proc = subprocess.run(cmd, capture_output=True, text=True)
    if proc.returncode:
        if proc.stderr.strip() == 'ForcedLineError: continuation value changed':
            return 'disagreement', item
        raise RuntimeError(f'{sgf(item)}\n{proc.stderr}')
    result = parse(proc.stdout, refutations)
    if result is None:
        return 'unknown', item
    return 'scored', dict(item, **result, sgf=sgf(item), spec_version=SPEC_VERSION)


def neighbors(item, edit_black=False):
    """Change one interior stone without moving the target marker or wall."""
    area, black, white = (points(item[k]) for k in ('area', 'black', 'white'))
    target, = points([item['target']])
    available = area - white - {target} if edit_black else area - black
    for q in sorted(available):
        stones, inside = black, white & area
        if edit_black:
            stones = stones ^ {q}
        else:
            inside = inside ^ {q}
        changed = build(item, area, stones, inside, target=target, wall=white - area)
        if changed:
            yield changed


def candidates(args):
    if args.pool:
        for path in args.pool:
            for line in path.read_text().splitlines():
                item = json.loads(line)
                base = {key: item[key] for key in ('turn', 'black', 'white', 'target', 'area')}
                base.update({k: item[k] for k in ('family', 'kind') if k in item})
                if args.neighbors or args.black_neighbors:
                    yield from neighbors(base, args.black_neighbors)
                else:
                    yield base
    else:
        for item in positions(args.seed, args.count, varied=not args.simple, race=args.race):
            for turn in 'BW':
                yield dict(item, turn=turn)


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument('output', type=Path)
    p.add_argument('--cli', required=True, type=Path)
    p.add_argument('--pool', nargs='+', type=Path, help='rescore generated JSONL puzzles')
    p.add_argument('--refutations', action='store_true',
                   help='also score wrong moves and rank by the shorter forced run')
    edits = p.add_mutually_exclusive_group()
    edits.add_argument('--neighbors', action='store_true', help='toggle an interior white stone')
    edits.add_argument('--black-neighbors', action='store_true', help='toggle a black stone except the target')
    p.add_argument('--count', type=int, default=500, help='new shapes, each tried with both turns')
    p.add_argument('--seed', type=int, default=2026)
    p.add_argument('--min-empty', type=int, default=0, help='minimum empty points in XQ before play')
    p.add_argument('--max-empty', type=int, help='maximum empty points in XQ before play')
    p.add_argument('--require-different-reply', action='store_true',
                   help='require a wrong placement that needs a reply away from the solution point')
    p.add_argument('--min-counters', type=int, default=0,
                   help='require this many different forced refutations (with --refutations)')
    p.add_argument('--ko-only', action='store_true', help='keep only puzzles with a ko result')
    p.add_argument('--min-forced-replies', type=int, default=0,
                   help='require unique optimal replies from move 2 for this many opponent turns')
    shapes = p.add_mutually_exclusive_group()
    shapes.add_argument('--simple', action='store_true')
    shapes.add_argument('--race', action='store_true', help='generate opposing chains sharing liberties')
    p.add_argument('--workers', type=int, default=1)
    p.add_argument('--budget', type=int, default=100000)
    args = p.parse_args()
    if args.race and args.pool:
        p.error('--race creates new shapes and cannot be used with --pool')
    if (args.neighbors or args.black_neighbors) and not args.pool:
        p.error('one-stone edits require --pool')
    if args.min_forced_replies < 0:
        p.error('--min-forced-replies must be nonnegative')
    if args.ko_only and args.min_counters:
        p.error('--min-counters requires an unconditional life or death result')
    if args.require_different_reply and not args.refutations:
        p.error('--require-different-reply requires --refutations')
    if args.min_counters and not args.refutations:
        p.error('--min-counters requires --refutations')
    if min(args.min_empty, args.min_counters) < 0 or (args.max_empty is not None and args.max_empty < args.min_empty):
        p.error('invalid empty-point range or negative counter count')
    if min(args.budget, args.count, args.workers) < 1:
        p.error('expected positive count, workers and budget')
    check_solver(args.cli)
    args.output.mkdir(parents=True)
    seen, kept, counts = set(), [], Counter()
    def tasks():
        for problem in candidates(args):
            empty = empty_count(problem)
            if empty < args.min_empty or (args.max_empty is not None and empty > args.max_empty):
                continue
            key = sgf(problem)
            if key not in seen:
                seen.add(key)
                yield args.cli.resolve(), problem, args.budget, args.refutations
    with ProcessPoolExecutor(args.workers) as pool, (args.output/'unresolved.jsonl').open('x') as errors:
        for status, item in pool.map(score_one, tasks(), chunksize=4):
            if status == 'scored':
                counts[str(item['score'])] += 1
                if item['score']:
                    if args.ko_only and not item['value'].startswith('Ko('):
                        continue
                    if args.min_forced_replies and forced_replies(item) < args.min_forced_replies:
                        continue
                    if args.refutations:
                        item['counters'] = distinct_counters(item)
                        if len(item['counters']) < args.min_counters:
                            continue
                    if args.require_different_reply:
                        item['different_reply_mistakes'] = different_reply_mistakes(item)
                        if not item['different_reply_mistakes']:
                            continue
                    kept.append(item)
            else:
                counts[status] += 1
                print(json.dumps(dict(item, status=status)), file=errors)
    kept.sort(key=rank)
    with (args.output/'puzzles.jsonl').open('x') as f:
        for item in kept:
            print(json.dumps(item, separators=(',', ':')), file=f)
    meta = dict(spec_version=SPEC_VERSION, inputs=len(seen), kept=len(kept), counts=counts, budget=args.budget,
                seed=args.seed if not args.pool else None, simple=args.simple, neighbors=args.neighbors)
    if args.min_empty or args.max_empty is not None or args.min_counters:
        meta.update(min_empty=args.min_empty, max_empty=args.max_empty, min_counters=args.min_counters)
    if args.ko_only or args.min_forced_replies:
        meta.update(ko_only=args.ko_only, min_forced_replies=args.min_forced_replies)
    if args.race:
        meta['race'] = True
    if args.black_neighbors:
        meta['black_neighbors'] = True
    if args.require_different_reply:
        meta['require_different_reply'] = True
    if args.refutations:
        meta['balance_counts'] = Counter(str(item['balance']) for item in kept)
    (args.output/'run.json').write_text(json.dumps(meta, indent=2))
    print(meta)


if __name__ == '__main__':
    main()
