<?php

namespace CallableStringZero;

use function PHPStan\dumpType;

/**
 * @param callable-string $c
 * @param non-falsy-string $nf
 * @param non-falsy-string&lowercase-string $lf
 * @param callable-string&lowercase-string $cl
 * @param callable-string&non-falsy-string $cnf
 * @param callable-string&non-empty-string $cne
 */
function unions(bool $flag, string $c, string $nf, string $lf, string $cl, string $cnf, string $cne): void
{
    dumpType($flag ? $c : '0');
    dumpType($flag ? '0' : $c);
    dumpType($flag ? $cl : '0');
    dumpType($flag ? $c : '');
    dumpType($flag ? $nf : '0');
    dumpType($flag ? $lf : '0');
    dumpType($flag ? $cnf : '0');
    dumpType($flag ? $cne : '0');
}

function narrowed(bool $flag, string $s): void
{
    if (is_callable($s)) {
        dumpType($flag ? $s : '0');
    }
}

function narrowedCallable(bool $flag, callable $callable): void
{
    if (is_string($callable)) {
        dumpType($flag ? $callable : '0');
    }
}

/** @param callable-string $c */
function assigned(bool $flag, string $c): string
{
    $x = '0';
    if ($flag) {
        $x = $c;
    }
    dumpType($x);

    return $x;
}
