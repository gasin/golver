// Display short terminating decimals exactly. Keep the original fraction
// for repeating decimals and long expansions instead of rounding a tie.
function magnitude(value) {
  const unsigned = value.replace(/^-/, '');
  const [n, d = 1n] = unsigned.split('/').map(BigInt);
  let rest = n % d;
  let digits = '';
  while (rest && digits.length < 6) {
    rest *= 10n;
    digits += rest / d;
    rest %= d;
  }
  if (rest) return unsigned;
  return String(n / d) + (digits ? '.' + digits : '');
}

export function describeKo([u, k], defender, ruling, t) {
  const color = value => (defender === 'B') !== value.startsWith('-')
    ? t('黒', 'Black') : t('白', 'White');
  const count = magnitude(k);
  const threats = k === '0' ? '' :
    t(`${color(k)}がコウ材${count}個有利`,
      `${color(k)} ahead by ${count} ko threat${count === '1' ? '' : 's'}`);
  const kind = ruling ? t('万年コウ', 'Pass-loop ko') : t('コウ', 'Ko');
  if (u === '0') {
    if (!threats) return [t(`互角の${kind}`, `Even ${kind.toLowerCase()}`)];
    return [ruling ? `${kind} · ${threats}` : threats];
  }

  // A pass loop spends no threats on the lap, so its μk is an integer.
  // null means an ordinary ending was verified. undefined means no line.
  const steps = magnitude(u);
  const ordinary = ruling === null || k.includes('/');
  const approach = t(`${color(u)}有利な${steps}手ヨセコウ`, `${steps}-step approach ko favoring ${color(u)}`);
  const headline = ordinary ? approach :
    t(`${kind}・${approach}換算`, `${kind} · equivalent to a ${approach}`);
  return threats ? [headline, threats] : [headline];
}

// Resistance always credits the defender, even when the attacker is ahead.
export function describeRuling(ruling, defender, t) {
  if (ruling.kind === 'infinite') return t('攻め側は取り切れません', 'The attacker cannot capture the targets.');
  if (ruling.kind === 'zero') return ruling.escaped
    ? t('守り側は脱出できます', 'The defender can escape.')
    : t('守り側は脱出できません', 'The defender cannot escape.');
  const color = defender === 'B' ? t('黒', 'Black') : t('白', 'White');
  const sum = BigInt(ruling.attack) + BigInt(ruling.defense);
  const resistance = magnitude(`${sum}/2`);
  const bonus = magnitude(`${sum}/4`);
  return t(`耐久度${resistance}で${color}に＋${bonus}手`,
    `Resistance ${resistance} gives ${color} +${bonus} on U`);
}
