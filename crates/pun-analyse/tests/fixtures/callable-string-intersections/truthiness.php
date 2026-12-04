<?php declare(strict_types=1);

namespace CallableStringTruthy;

use function PHPStan\dumpType;

final class Probe
{
    /**
     * @param callable-string $a
     * @param callable-string|'' $b
     * @param non-empty-string&callable $c
     * @param lowercase-string&callable-string $d
     * @param callable $e
     * @param string&callable $f
     */
    public function run(string $a, string $b, string $c, string $d, callable $e, string $f): void
    {
        dumpType((bool) $a);
        dumpType((bool) $b);
        dumpType((bool) $c);
        dumpType((bool) $d);
        dumpType((bool) $e);
        dumpType((bool) $f);
        if ($a) { echo 'a'; }
        if ($b) { echo 'b'; }
        if ($c) { echo 'c'; }
        if ($e) { echo 'e'; }
        if ($f) { echo 'f'; }
        if (!$b) { dumpType($b); } else { dumpType($b); }
        if ($a) { dumpType($a); } else { dumpType($a); }
    }
}
