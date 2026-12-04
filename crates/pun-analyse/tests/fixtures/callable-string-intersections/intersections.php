<?php declare(strict_types=1);

namespace CallableStringTruthy3;

use function PHPStan\dumpType;

final class Probe
{
    /**
     * @param non-empty-string&callable $c
     * @param string&callable $f
     * @param callable&string $g
     * @param non-falsy-string&callable $h
     */
    public function run(string $c, string $f, string $g, string $h, callable $i): void
    {
        dumpType($c);
        dumpType($f);
        dumpType($g);
        dumpType($h);
        if (is_string($i)) { dumpType($i); dumpType((bool) $i); }
    }
}
