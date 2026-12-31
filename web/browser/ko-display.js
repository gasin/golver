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
  const threats = k === '0' ? t('コウ材は互角', 'Even in ko threats') :
    t(`${color(k)}がコウ材${count}個有利`,
      `${color(k)} ahead by ${count} ko threat${count === '1' ? '' : 's'}`);

  // A pass loop has no threat payments on the lap. Its μk is always
  // the integer prefix balance. A fractional μk thus rules out a pass loop.
  // null also means an ordinary ending was verified. undefined means no line.
  const ordinary = ruling === null || k.includes('/');
  const steps = magnitude(u);
  let headline;
  if (ordinary) {
    headline = u === '0' ? t('コウ（ヨセの差なし）', 'Ko · no approach advantage') :
      t(`${color(u)}有利な${steps}手ヨセコウ`, `${steps}-step approach ko favoring ${color(u)}`);
  } else {
    const kind = ruling ? t('万年コウ', 'Pass-loop ko') : t('コウ', 'Ko');
    headline = u === '0' ? t(`${kind}（U は互角）`, `${kind} · even on U`) :
      t(`${kind}・${color(u)}が${steps}手有利（U）`, `${kind} · ${color(u)} ahead by ${steps} on U`);
  }
  return [headline, threats];
}

// Only a verified finite ruling supplies the adjustment to subtract from U.
export function passBreakdown(u, {attack, defense}) {
  const [n, d = 1n] = u.split('/').map(BigInt);
  const sum = BigInt(attack) + BigInt(defense);
  const pass = 4n * n - sum * d;
  return {
    mean: (pass < 0n ? '−' : '') + magnitude(`${pass}/${4n * d}`),
    resistance: magnitude(`${sum}/2`),
    adjustment: magnitude(`${sum}/4`),
    effective: (n < 0n ? '−' : '') + magnitude(u),
  };
}
