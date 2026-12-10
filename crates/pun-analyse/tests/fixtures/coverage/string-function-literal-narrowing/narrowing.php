<?php

declare(strict_types=1);

namespace StringFunctionLiteralNarrowing;

/**
 * @param array{scheme?: string, host: string, path?: string} $parts
 */
function origin(array $parts): ?string
{
    if (! in_array(strtolower($parts['scheme'] ?? ''), ['http', 'https'], true)) {
        return null;
    }

    return strtolower($parts['scheme']) . '://' . $parts['host'];
}

/**
 * @param array{scheme?: string, host: string} $p
 */
function types(string $s, array $p, int $i, ?string $n): void
{
    if (strtolower($s) === 'http') {
        \PHPStan\dumpType($s);
    }
    if ('HTTP' === mb_strtoupper($s)) {
        \PHPStan\dumpType($s);
    }
    if (substr($s, 0, 1) === '0') {
        \PHPStan\dumpType($s);
    }
    if (strtolower($p['scheme'] ?? '') === 'http') {
        \PHPStan\dumpType($p);
    }
    if (in_array(strtolower($s), ['http', 'https'], true)) {
        \PHPStan\dumpType($s);
    }
    if (in_array(strtolower($p['scheme'] ?? ''), ['http', 'https'], true)) {
        \PHPStan\dumpType($p);
    }
    if (in_array(ucfirst($s), ['A', '0'], true)) {
        \PHPStan\dumpType($s);
    }
    if (strtolower($s) === '') {
        \PHPStan\dumpType($s);
    }
    if (strtolower((string) $i) === '1') {
        \PHPStan\dumpType($i);
    }
    if (strtolower($n ?? 'x') === 'x') {
        \PHPStan\dumpType($n);
    }
}
