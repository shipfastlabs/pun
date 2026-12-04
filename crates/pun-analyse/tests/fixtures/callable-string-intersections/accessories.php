<?php declare(strict_types=1);

namespace CallableStringTruthy4;

use function PHPStan\dumpType;

/**
 * @param non-empty-string&callable-string $a
 * @param non-falsy-string&callable-string $b
 * @param callable-string $c
 */
function probe(string $a, string $b, string $c): void
{
    dumpType($a);
    dumpType($b);
    dumpType($c);
}
