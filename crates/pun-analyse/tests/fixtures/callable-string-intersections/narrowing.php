<?php declare(strict_types=1);

namespace CallableStringNarrowing;

use function PHPStan\dumpType;

/**
 * @param (non-empty-string&callable-string)|null $a
 * @param (non-falsy-string&callable-string)|null $b
 * @param non-empty-string $c
 * @param non-falsy-string $d
 */
function narrow(?string $a, ?string $b, string $c, string $d): void
{
    if (is_string($a)) {
        dumpType($a);
    }
    if (is_string($b)) {
        dumpType($b);
    }
    if (is_callable($c)) {
        dumpType($c);
    }
    if (is_callable($d)) {
        dumpType($d);
    }
}

/**
 * @param callable-string $plain
 * @param non-falsy-string&callable-string $falsy
 * @param non-empty-string&callable-string $empty
 * @param non-empty-string $nonEmpty
 * @param non-falsy-string $nonFalsy
 */
function unite(string $plain, string $falsy, string $empty, string $nonEmpty, string $nonFalsy, bool $flag): void
{
    dumpType($flag ? $plain : $falsy);
    dumpType($flag ? $falsy : $plain);
    dumpType($flag ? $plain : $empty);
    dumpType($flag ? $empty : $plain);
    dumpType($flag ? $empty : $falsy);
    dumpType($flag ? $falsy : $empty);
    dumpType($flag ? $plain : $nonEmpty);
    dumpType($flag ? $nonEmpty : $plain);
    dumpType($flag ? $plain : $nonFalsy);
    dumpType($flag ? $nonFalsy : $plain);
    dumpType($flag ? $empty : $nonEmpty);
    dumpType($flag ? $falsy : $nonFalsy);
}

/**
 * @param literal-string $l
 * @param literal-string&non-falsy-string $m
 * @param literal-string&lowercase-string $n
 * @param callable-string&literal-string $a
 * @param literal-string $b
 * @param callable-string&literal-string&non-empty-string $d
 * @param literal-string&non-empty-string $e
 */
function literal(bool $flag, string $l, string $m, string $n, string $a, string $b, string $d, string $e): void
{
    if (is_callable($l)) {
        dumpType($l);
    }
    if (is_callable($m)) {
        dumpType($m);
    }
    if (is_callable($n)) {
        dumpType($n);
    }
    dumpType($a);
    dumpType($flag ? $a : $m);
    dumpType($flag ? $m : $a);
    dumpType($flag ? $a : $b);
    dumpType($flag ? $d : $e);
    dumpType($flag ? $d : $m);
}
