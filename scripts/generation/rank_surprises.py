"""Compare forced-line puzzles against KataGo's policy before search."""
import argparse
import json
from pathlib import Path
import subprocess

from .generate_forced import passes, scored_row
from .generate_tsumego import BOARD, SIZE, adjacent, chains, coords, points


def transform(q, symmetry):
    (x, y), = points([q])
    if symmetry & 1:
        x, y = y, x
    if symmetry & 2:
        x = SIZE - 1 - x
    if symmetry & 4:
        y = SIZE - 1 - y
    return x, y


def query(r, i, symmetry):
    def gtp(q):
        x, y = transform(q, symmetry)
        return 'ABCDEFGHJ'[x] + str(SIZE - y)

    stones = [[c, gtp(q)] for c, key in [('B', 'black'), ('W', 'white')] for q in r[key]]
    return dict(id=f'{i}.{symmetry}', initialStones=stones, initialPlayer=r['turn'],
                moves=[], rules='japanese', komi=0, boardXSize=SIZE, boardYSize=SIZE,
                maxVisits=1, includePolicy=True)


def compare(r, policies):
    correct = r['steps'][0]['move']
    legal = sorted(set(r['refutations']) | {correct})
    if 'pass' in legal or len(legal) + 1 != r['steps'][0]['legal']:
        raise ValueError('expected all non-pass moves from --refutations')
    means = dict.fromkeys(legal, 0.0)
    ranks = []
    for symmetry, policy in enumerate(policies):
        local = {}
        for q in legal:
            x, y = transform(q, symmetry)
            local[q] = policy[y * SIZE + x]
        total = sum(local.values())
        if total <= 0 or min(local.values()) < 0:
            raise ValueError('policy and local legal moves disagree')
        ranks.append(1 + sum(x > local[correct] for x in local.values()))
        for q, p in local.items():
            means[q] += p / total / len(policies)
    first = max(means, key=means.get)
    return dict(answer=correct, top=first, rank=1 + sum(p > means[correct] for p in means.values()),
                ranks=ranks, policy=means)


def evaluate(rows, command, views):
    requests = [query(r, i, s) for i, r in enumerate(rows) for s in range(views)]
    raw = subprocess.run(command, text=True, check=True, stdout=subprocess.PIPE,
                         input=''.join(json.dumps(q)+'\n' for q in requests))
    replies = {}
    for line in raw.stdout.splitlines():
        reply = json.loads(line)
        if 'warning' in reply:
            continue
        if 'policy' not in reply or reply['id'] in replies:
            raise ValueError(f'unexpected KataGo response: {reply}')
        replies[reply['id']] = reply['policy']
    if replies.keys() != {q['id'] for q in requests}:
        raise ValueError('incomplete KataGo batch')
    for i, r in enumerate(rows):
        result = compare(r, [replies[f'{i}.{s}'] for s in range(views)])
        yield dict(r, prior=result)


def shortlist(rows, *, third_move=False):
    """Filter forced lines before requesting a policy for each orientation."""
    for r in rows:
        if not r['score'] or passes(r):
            continue
        if not third_move and r['value'] not in ('Alive', 'Dead'):
            continue
        if 'refutations' not in r:
            raise ValueError('generate the pool with --refutations')
        if third_move:
            if r['score'] >= 3 and r['steps'][2]['move'] in r['refutations']:
                yield r
        elif any(b['score'] >= 2 for b in r['refutations'].values()):
            yield r


def qualifies(row, *, third_move=False):
    p = row['prior']
    branch = row['refutations'].get(p['top'])
    if min(p['ranks']) <= 1 or not branch or branch['value'] == row['value']:
        return False
    if third_move:
        # A plausible move that's premature now and uniquely required on move three.
        return row['steps'][2]['move'] == p['top'] and branch['value'] == (
            'Dead' if row['turn'] == 'B' else 'Alive')
    return branch['score'] >= 2


def close_mistakes(row):
    """A worse ko with one punishment and unique play through ply six."""
    if not row['value'].startswith('Ko(') or not row['score'] or passes(row):
        return []
    if len(row['steps']) < 3 or len(row['steps'][1]['choices']) != 1:
        return []
    return [move for move, b in row['refutations'].items()
            if b['value'].startswith('Ko(') and b['value'] != row['value']
            and len(b['steps']) >= 5
            and all(len(s['choices']) == 1 for s in b['steps'][:5])]


def reply_position(row, mistake=None):
    """Reconstruct the policy mask after the solution or a wrong first play.

    No resources have been exhausted. An immediate ko recapture is legal.
    Check the number of moves against the solver, including its pass.
    """
    black, white, area = (points(row[k]) for k in ('black', 'white', 'area'))
    if mistake is None:
        first, reply = row['steps'][:2]
        move = first['move']
    else:
        move = mistake
        reply = row['refutations'][mistake]['steps'][0]
    played, responding = (black, white) if row['turn'] == 'B' else (white, black)
    played.update(points([move]))
    for chain in list(chains(responding)):
        if not adjacent(chain) - played:
            responding.difference_update(chain)
    empty = BOARD - black - white
    legal = {q for q in area & empty if adjacent({q}) & empty}
    for stones, other, capture in [(played, responding, True), (responding, played, False)]:
        for chain in chains(stones):
            liberties = adjacent(chain) - other
            if (len(liberties) == 1) == capture:
                legal.update(liberties & area)
    moves = coords(legal)
    if reply['move'] not in moves or len(moves) + 1 != reply['legal']:
        raise ValueError('reply mask and solver disagree')
    return dict(black=coords(black), white=coords(white), turn='W' if row['turn'] == 'B' else 'B',
                steps=[reply], refutations={m: {} for m in moves if m != reply['move']})


def hidden_candidates(row):
    """A unique opening, a unique reply and a playable third move on the main line."""
    steps = row['steps']
    return (len(steps) >= 3 and all(len(s['choices']) == 1 and s['move'] != 'pass'
                                    for s in steps[:3]))


def hidden_replies(rows, cmd, views):
    """The policy misses the opening and both the defense and the punishment."""
    candidates = []
    positions = []
    for row in evaluate(rows, cmd, views):
        move = row['prior']['top']
        branch = row['refutations'].get(move)
        if (row['prior']['rank'] == 1 or not branch or branch['score'] < 2
                or any(s['move'] == 'pass' for s in branch['steps'][:3])):
            continue
        candidates.append((row, move))
        positions.extend([reply_position(row), reply_position(row, move)])
    if not candidates:
        return
    replies = iter(evaluate(positions, cmd, views))
    for row, move in candidates:
        best, punishment = next(replies)['prior'], next(replies)['prior']
        if best['rank'] > 1 and punishment['rank'] > 1:
            yield dict(row, reply_prior=best, policy_mistake=move, punishment_prior=punishment)


def close_ko(rows, cmd, views):
    candidates = []
    for r in evaluate(rows, cmd, views):
        policy = r['prior']['policy']
        top = sorted(policy, key=policy.get, reverse=True)[:2]
        traps = [m for m in top if m in close_mistakes(r)]
        if traps:
            candidates.append(dict(r, close_mistakes=traps))
    if candidates:
        replies = evaluate([reply_position(r) for r in candidates], cmd, views)
        for r, reply in zip(candidates, replies, strict=True):
            if reply['prior']['rank'] > 1:
                yield dict(r, reply_prior=reply['prior'])


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('puzzles', type=Path, help='generate_forced.py --refutations output JSONL')
    parser.add_argument('output', type=Path)
    parser.add_argument('--katago', type=Path, required=True)
    parser.add_argument('--model', type=Path, required=True)
    parser.add_argument('--config', type=Path, required=True)
    parser.add_argument('--views', type=int, choices=[1, 8], default=8)
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument('--hidden-replies', action='store_true',
                      help='require the policy to miss the first move and replies to both the solution and its favorite')
    mode.add_argument('--close-ko', action='store_true',
                      help='require a plausible worse ko and a non-obvious best reply')
    mode.add_argument('--third-move', action='store_true',
                        help='require the policy favorite to lose outright but be forced on move 3')
    args = parser.parse_args()
    cmd = [args.katago, 'analysis', '-config', args.config, '-model', args.model,
           '-override-config', 'numSearchThreadsPerAnalysisThread=1,nnRandomize=false,nnCacheSizePowerOfTwo=14']
    with args.puzzles.open() as f:
        source = map(scored_row, f)
        if args.hidden_replies:
            rows = [r for r in source if hidden_candidates(r)]
            if any('refutations' not in r for r in rows):
                parser.error('--hidden-replies requires puzzles generated with --refutations')
        elif args.close_ko:
            rows = [r for r in source if close_mistakes(r)]
        else:
            rows = list(shortlist(source, third_move=args.third_move))
    keep = []
    for start in range(0, len(rows), 64):
        if args.hidden_replies:
            keep.extend(hidden_replies(rows[start:start+64], cmd, args.views))
            continue
        if args.close_ko:
            keep.extend(close_ko(rows[start:start+64], cmd, args.views))
            continue
        for row in evaluate(rows[start:start+64], cmd, args.views):
            if qualifies(row, third_move=args.third_move):
                keep.append(row)
    keep.sort(key=lambda r: (-min(r['prior']['ranks']), -r['prior']['rank'],
                             r['prior']['policy'][r['prior']['answer']], r['sgf']))
    with args.output.open('x') as f:
        for row in keep:
            print(json.dumps(row), file=f)


if __name__ == '__main__':
    main()
