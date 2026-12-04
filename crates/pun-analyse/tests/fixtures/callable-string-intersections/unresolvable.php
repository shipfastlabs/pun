<?php declare(strict_types=1);

namespace CallableStringTruthy2;

use function PHPStan\dumpType;

final class Probe
{
    /**
     * @param lowercase-callable-string $a
     * @param non-empty-string&callable-string $b
     * @param callable-string|null $c
     * @param callable-string|false $d
     * @param uppercase-callable-string $u
     */
    public function run(string $a, string $b, ?string $c, string|false $d, string $u): void
    {
        dumpType($u);
        if ($u) { echo 'u'; }
        dumpType($a);
        if ($a) { echo 'a'; }
        if ($b) { echo 'b'; }
        if ($c) { echo 'c'; } else { dumpType($c); }
        if ($d) { echo 'd'; } else { dumpType($d); }
        if ($c !== null && $c) { echo 'c2'; }
        $e = $a ?: 'x';
        dumpType($e);
        if (!$b) { echo 'nb'; }
    }
}
