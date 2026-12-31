// Display short terminating decimals exactly. Keep the original fraction
// for repeating decimals and long expansions instead of rounding a tie.
function formatBalance(n, d = 1n) {
  if (n < 0n) return '−' + formatBalance(-n, d);
  let rest = n % d;
  let digits = '';
  while (rest && digits.length < 6) {
    rest *= 10n;
    digits += rest / d;
    rest %= d;
  }
  if (rest) {
    let a = n, b = d;
    while (b) [a, b] = [b, a % b];
    return `${n / a}/${d / a}`;
  }
  return String(n / d) + (digits ? '.' + digits : '');
}

function magnitude(value) {
  return formatBalance(...value.replace(/^-/, '').split('/').map(BigInt));
}

// A pass loop spends no threats on the lap, so its μk is an integer.
// null means an ordinary ending was verified. undefined means no line.
function ordinaryKo(k, ruling) {
  return ruling === null || k.includes('/');
}

export function describeKo([u, k], defender, ruling, t) {
  const color = value => (defender === 'B') !== value.startsWith('-')
    ? t('黒', 'Black') : t('白', 'White');
  const count = magnitude(k);
  const threats = k === '0' ? '' :
    t(`${color(k)} コウ材＋${count}個`,
      `${color(k)} +${count} ko threat${count === '1' ? '' : 's'}`);
  const kind = ruling ? t('万年コウ', 'Pass-loop ko') : t('コウ', 'Ko');
  if (u === '0') {
    if (!threats) return [t(`互角の${kind}`, `Even ${kind.toLowerCase()}`)];
    return [ruling ? t(`${kind}・${threats}`, `${kind} · ${threats}`) : threats];
  }

  const steps = magnitude(u);
  const side = color(u);
  const advantage = `${side}＋${steps}手`;
  const headline = ordinaryKo(k, ruling)
    ? t(`${advantage}ヨセコウ`, `${steps}-step approach ko for ${side}`)
    : t(`${kind}・${advantage}換算`, `${kind} · ${side} +${steps} step${steps === '1' ? '' : 's'} (equiv.)`);
  return threats ? [headline, threats] : [headline];
}

// Use the actual delays from one verified line. U = μp + ρ/2.
export function koDetails([u, k], ruling, t) {
  const [n, d = 1n] = u.split('/').map(BigInt);
  const effective = formatBalance(n, d);
  const threats = formatBalance(...k.split('/').map(BigInt));
  let pass = t('未確定', 'Unknown');
  let resistance = pass;
  if (ruling?.kind === 'finite') {
    const sum = BigInt(ruling.attack) + BigInt(ruling.defense);
    pass = formatBalance(4n * n - sum * d, 4n * d);
    resistance = formatBalance(sum, 2n);
  } else if (ordinaryKo(k, ruling) || ruling?.kind === 'zero') {
    pass = effective;
    resistance = '0';
  }
  return [
    [t('評価値 (U, μk)', 'Value (U, μk)'), `(${effective}, ${threats})`],
    [t('パス収支 μp', 'Pass balance μp'), pass],
    [t('万年耐久度 ρ', 'Pass-loop resistance ρ'), resistance],
    [t('補正後のパス収支 U', 'Effective pass balance U'), 'μp + ρ/2'],
    [t('コウ材収支 μk', 'Ko threat balance μk'), threats],
  ];
}
